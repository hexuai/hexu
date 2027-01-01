use super::*;
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Instant,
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

// A child can use stdio for IPC with its parent. Require both ends of
// each anonymous pipe in the image, including ends held above fd 2.
fn check_files(tree: &[Member]) -> Result<()> {
    let mut pipes = HashMap::new();
    for m in tree {
        let proc = PathBuf::from(format!("/proc/{}", m.pid));
        let mut stdio = [false; 3];
        for entry in fs::read_dir(proc.join("fd"))? {
            let entry = entry?;
            let fd: usize = entry.file_name().to_string_lossy().parse()?;
            let file = match fs::read_link(entry.path()) {
                // A short-lived file can close between readdir and readlink.
                Err(e) if fd > 2 && e.kind() == std::io::ErrorKind::NotFound => continue,
                result => result?,
            };
            if file.as_os_str().as_encoded_bytes().starts_with(b"pipe:[") {
                let info = fs::read_to_string(proc.join("fdinfo").join(entry.file_name()))?;
                let flags = info
                    .lines()
                    .find_map(|l| l.strip_prefix("flags:"))
                    .context("Missing fd flags")?;
                let mode = i32::from_str_radix(flags.trim(), 8)? & libc::O_ACCMODE;
                let ends = pipes.entry(file).or_insert((false, false));
                ends.0 |= mode == libc::O_RDONLY;
                ends.1 |= mode == libc::O_WRONLY;
            } else if fd < 3 {
                ensure!(
                    file == Path::new("/dev/null") || file.is_file(),
                    "External stdio needs a durable session"
                );
            }
            if fd < 3 {
                stdio[fd] = true;
            }
        }
        ensure!(
            stdio.iter().all(|open| *open),
            "Missing standard descriptor"
        );
    }
    ensure!(
        pipes.values().all(|&(read, write)| read && write),
        "External pipe needs a durable session"
    );
    Ok(())
}

#[test]
fn pipe_needs_both_ends_in_the_tree() {
    fn fixture(program: &str) -> Command {
        let mut cmd = Command::new(program);
        // Keep inherited runner pipes out of the fixture. Only mark fds for
        // closure at exec so the child can still report a failed exec.
        unsafe {
            cmd.pre_exec(|| {
                let flags = libc::CLOSE_RANGE_CLOEXEC;
                if libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, flags) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        cmd
    }
    let mut writer = fixture("/bin/sleep")
        .arg("10")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut reader = fixture("/bin/cat")
        .stdin(writer.stdout.take().unwrap())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let tree = [writer.id(), reader.id()].map(|pid| Member {
        pid,
        parent: process::id(),
        born: platform::born(pid).unwrap(),
        name: String::new(),
    });
    let internal = check_files(&tree);
    let external = check_files(&tree[1..]);
    let _ = writer.kill();
    writer.wait().unwrap();
    reader.wait().unwrap();
    internal.unwrap();
    assert!(external.unwrap_err().to_string().contains("External pipe"));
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
    ensure!(
        ns != fs::read_link("/proc/self/ns/pid")?,
        "Shared PID namespace"
    );
    for m in tree {
        ensure!(
            fs::read_link(format!("/proc/{}/ns/pid", m.pid))? == ns
                && platform::born(m.pid)? == m.born,
            "Process changed"
        );
    }
    check_files(tree)?;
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

fn restore_finished(log: &Path) -> Result<bool> {
    let mut file = match fs::File::open(log) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.into()),
    };
    // Large trees produce verbose logs. The completion line precedes final stats.
    let offset = file.metadata()?.len().saturating_sub(8192);
    file.seek(SeekFrom::Start(offset))?;
    let mut tail = Vec::new();
    file.read_to_end(&mut tail)?;
    Ok(String::from_utf8_lossy(&tail).contains("Restore finished successfully"))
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
    let log = Path::new(path).join("restore.log");
    match fs::remove_file(&log) {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
    }
    let mut child = cmd
        .args([
            "--kill-child",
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
    // Foreground CRIU keeps PID 1 alive. Wait for the whole restore, leaving
    // time for cleanup before the caller's 120 second command deadline.
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        ensure!(
            child.try_wait()?.is_none(),
            "CRIU restore failed. Inspect restore.log"
        );
        match restore_finished(&log) {
            Ok(true) => return Ok(()),
            Ok(false) if Instant::now() < deadline => thread::sleep(Duration::from_millis(100)),
            result => {
                child.kill()?;
                child.wait()?;
                result?;
                bail!("CRIU restore timed out. Inspect restore.log")
            }
        }
    }
}
