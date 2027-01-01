use super::*;
use std::{
    fs,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

fn group(pid: u32) -> Option<PathBuf> {
    let text = fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
    let path = text.lines().find_map(|s| s.strip_prefix("0::/"))?;
    if path.is_empty() || path.contains("..") {
        return None;
    }
    let dir = Path::new("/sys/fs/cgroup").join(path);
    fs::OpenOptions::new()
        .write(true)
        .open(dir.join("cgroup.freeze"))
        .ok()?;
    Some(dir)
}
pub fn delegated() -> bool {
    group(process::id()).is_some()
}
pub fn frozen_group(tree: &[Member]) -> Option<String> {
    let dir = private_group(tree)?;
    fs::read_to_string(dir.join("cgroup.events"))
        .ok()?
        .lines()
        .any(|l| l == "frozen 1")
        .then(|| dir.to_string_lossy().into_owned())
}
pub fn private_group(tree: &[Member]) -> Option<PathBuf> {
    let dir = group(tree[0].pid)?;
    if fs::read_dir(&dir)
        .ok()?
        .any(|e| e.map_or(true, |v| v.path().is_dir()))
    {
        return None;
    }
    let pids: HashSet<u32> = fs::read_to_string(dir.join("cgroup.procs"))
        .ok()?
        .lines()
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    (tree.iter().map(|m| m.pid).collect::<HashSet<_>>() == pids).then_some(dir)
}
fn set(dir: &Path, frozen: bool) -> Result<()> {
    fs::write(dir.join("cgroup.freeze"), if frozen { "1" } else { "0" })?;
    let flag = if frozen { "frozen 1" } else { "frozen 0" };
    for _ in 0..100 {
        if fs::read_to_string(dir.join("cgroup.events"))?
            .lines()
            .any(|s| s == flag)
        {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(10));
    }
    bail!("Freezer did not acknowledge {flag}")
}
pub fn freeze(tree: &[Member]) -> Result<Option<String>> {
    let Some(dir) = private_group(tree) else {
        return Ok(None);
    };
    ensure!(
        fs::read_to_string(dir.join("cgroup.freeze"))?.trim() == "0",
        "Already frozen"
    );
    if let Err(e) = set(&dir, true).and_then(|_| {
        ensure!(
            private_group(tree).as_ref() == Some(&dir),
            "Cgroup membership changed"
        );
        Ok(())
    }) {
        set(&dir, false)?;
        return Err(e);
    }
    Ok(Some(dir.to_string_lossy().into_owned()))
}
pub fn thaw(path: &str, tree: &[Member]) -> Result<()> {
    let dir = private_group(tree).context("Cgroup no longer exclusive")?;
    ensure!(dir == Path::new(path), "Cgroup changed");
    set(&dir, false)
}

pub fn dump(tree: &[Member], dir: &str) -> Result<()> {
    let pid = tree[0].pid;
    let status = fs::read_to_string(format!("/proc/{pid}/status"))?;
    let ids: Vec<_> = status
        .lines()
        .find_map(|v| v.strip_prefix("NSpid:"))
        .context("No PID namespace")?
        .split_whitespace()
        .collect();
    ensure!(
        ids.len() > 1 && ids.last().unwrap().parse::<u32>()? > 1,
        "Launch in a private PID namespace"
    );
    let ns = fs::read_link(format!("/proc/{pid}/ns/pid"))?;
    ensure!(ns != fs::read_link("/proc/self/ns/pid")?, "Shared PID namespace");
    for m in tree {
        ensure!(
            fs::read_link(format!("/proc/{}/ns/pid", m.pid))? == ns && platform::born(m.pid)? == m.born,
            "Process changed"
        );
        for fd in 0..3 {
            let file = fs::read_link(format!("/proc/{}/fd/{fd}", m.pid))?;
            ensure!(
                file == Path::new("/dev/null") || file.is_file(),
                "External stdio needs a durable session"
            );
        }
    }
    let status = Command::new("nsenter")
        .args([
            "-t",
            &pid.to_string(),
            "--preserve-credentials",
            "-U",
            "-m",
            "-p",
            "criu",
            "dump",
            "--no-default-config",
            "--unprivileged",
            "--shell-job",
            "--tcp-close",
            "--ghost-limit",
            "16M",
            "-o",
            "dump.log",
            "-D",
            dir,
            "-t",
            ids.last().unwrap(),
        ])
        .status()?;
    if !status.success() {
        let log = fs::read_to_string(Path::new(dir).join("dump.log")).unwrap_or_default();
        let reason = log
            .lines()
            .rev()
            .find(|s| s.contains("Error") && !s.contains("Dumping FAILED"))
            .and_then(|s| s.split_once("Error ("))
            .and_then(|(_, s)| s.split_once("):"))
            .map(|(source, _)| source)
            .unwrap_or("namespace or descriptor check");
        bail!("CRIU dump failed at {reason}. Check ptrace and external descriptors.")
    }
    ensure!(
        tree.iter()
            .all(|m| platform::born(m.pid).ok().as_ref() != Some(&m.born)),
        "Processes still present"
    );
    Ok(())
}

// Keep namespace PID 1 alive until the last dump helper exits. Its environment
// must not carry the agent tag or it would be mistaken for the agent root.
pub fn namespace(args: &[String]) -> Result<()> {
    ensure!(unsafe { libc::geteuid() } != 0, "Run as a regular user");
    let mut cmd = Command::new("unshare");
    cmd.args(["-Urpf", "--mount-proc"])
        .env_remove("HEXU_AGENT_ID")
        .env_remove("PASEO_AGENT_ID");
    if args[1] == "launch" {
        let id = env::var("HEXU_AGENT_ID").or_else(|_| env::var("PASEO_AGENT_ID"))?;
        ensure!(args.len() > 2, "Pass the agent executable");
        cmd.args([
            "/bin/sh",
            "-c",
            r#"id=$1; shift; sleep 0.01
out=$(readlink /proc/$$/fd/1) || exit 1
err=$(readlink /proc/$$/fd/2) || exit 1
[ "$out" = /dev/null ] || [ -f "$out" ] || exit 1
[ "$err" = /dev/null ] || [ -f "$err" ] || exit 1
HEXU_AGENT_ID="$id" PASEO_AGENT_ID="$id" HEXU_FREEZE_ISOLATED=1 setsid "$@" </dev/null >>"$out" 2>>"$err" &
wait $!
rc=$?
sleep 1
exit $rc"#,
            "launch",
            &id,
        ])
        .args(&args[2..]);
        return Err(cmd.exec().into());
    }
    let path = args.get(2).context("Missing image path")?;
    let mut child = cmd
        .args([
            "criu",
            "restore",
            "--no-default-config",
            "--unprivileged",
            "--shell-job",
            "--tcp-close",
            "-D",
            path,
            "-v3",
            "-o",
            "restore.log",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()?;
    for _ in 0..150 {
        ensure!(
            child.try_wait()?.is_none(),
            "CRIU restore failed. Inspect restore.log"
        );
        if fs::read_to_string(Path::new(path).join("restore.log"))
            .unwrap_or_default()
            .contains("Restore finished successfully")
        {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(20));
    }
    // Foreground CRIU keeps the namespace alive. The caller checks the restored tree.
    Ok(())
}
