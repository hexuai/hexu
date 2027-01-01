//! Local process operations. No API accepts a caller-selected PID or signal.
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    env, process, thread,
    time::Duration,
};
use sysinfo::{Pid, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System, UpdateKind};

#[cfg(target_os = "linux")]
mod linux;
mod platform;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Member {
    pid: u32,
    parent: u32,
    born: String,
    name: String,
}
#[derive(Serialize, Deserialize, Debug)]
struct Tree {
    members: Vec<Member>,
    group: Option<String>,
    image: bool,
    #[serde(default)]
    stopped: bool,
}
#[derive(Clone)]
struct Row {
    member: Member,
    tags: Vec<String>,
    owned: bool,
    stopped: bool,
    image: bool,
}
type Table = HashMap<u32, Row>;

fn protected(name: &str) -> bool {
    let name = name.rsplit(['/', '\\']).next().unwrap_or("").to_ascii_lowercase();
    let name = name.trim_end_matches(".exe");
    name.starts_with("paseo-")
        || name.starts_with("hexu-paseo")
        || name.ends_with(".plugin")
        || matches!(
            name,
            "" | "hexu-server"
                | "hexu-ui"
                | "hexu-agent-freeze"
                | "systemd"
                | "launchd"
                | "init"
                | "paseo"
                | "hexud"
                | "smolvm"
                | "services"
                | "wininit"
                | "csrss"
        )
}

fn snapshot() -> Result<Table> {
    let mut sys = System::new();
    let always = UpdateKind::Always;
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing()
            .without_tasks()
            .with_user(always)
            .with_exe(always)
            .with_cmd(always)
            .with_environ(always),
    );
    let uid = sys
        .process(Pid::from_u32(process::id()))
        .and_then(|p| p.user_id())
        .context("Cannot verify plugin owner")?;
    let mut rows = Table::new();
    for (id, p) in sys.processes() {
        let pid = id.as_u32();
        if matches!(p.status(), ProcessStatus::Zombie | ProcessStatus::Dead) {
            continue;
        }
        let mut image = false;
        let mut tags = vec![];
        for e in p.environ() {
            let Some((key, value)) = e.to_str().and_then(|v| v.split_once('=')) else {
                continue;
            };
            match key.to_ascii_uppercase().as_str() {
                "HEXU_AGENT_ID" | "PASEO_AGENT_ID" => tags.push(value.to_owned()),
                "HEXU_FREEZE_ISOLATED" => image = value == "1",
                _ => (),
            }
        }
        let name = p
            .exe()
            .and_then(|v| v.file_name())
            .unwrap_or(p.name())
            .to_string_lossy()
            .into_owned();
        let owned = p.user_id() == Some(uid)
            && p.effective_user_id().is_none_or(|v| v == uid)
            && !protected(&name)
            && !protected(&p.name().to_string_lossy())
            && !p.cmd().iter().take(2).any(|s| protected(&s.to_string_lossy()));
        rows.insert(
            pid,
            Row {
                member: Member {
                    pid,
                    parent: p.parent().map(|x| x.as_u32()).unwrap_or(0),
                    born: if owned {
                        platform::born(pid).unwrap_or_default()
                    } else {
                        String::new()
                    },
                    name,
                },
                tags,
                owned,
                image,
                stopped: p.status() == ProcessStatus::Stop,
            },
        );
    }
    let mut pid = process::id();
    while let Some(row) = rows.get_mut(&pid) {
        row.owned = false;
        if pid <= 1 || pid == row.member.parent {
            break;
        }
        pid = row.member.parent;
    }
    Ok(rows)
}

fn discover(rows: &Table, agent: &str) -> Result<Vec<Member>> {
    let tagged: HashSet<_> = rows
        .iter()
        .filter(|(_, r)| r.tags.iter().any(|v| v == agent))
        .map(|(&pid, _)| pid)
        .collect();
    let roots: Vec<_> = tagged
        .iter()
        .filter(|pid| !tagged.contains(&rows[pid].member.parent))
        .collect();
    ensure!(
        roots.len() == 1,
        "Expected one tagged agent root, found {}",
        roots.len()
    );
    let mut queue = vec![*roots[0]];
    let mut members = vec![];
    let mut i = 0;
    while i < queue.len() {
        let pid = queue[i];
        let row = &rows[&pid];
        ensure!(
            pid > 1 && row.owned && !row.member.born.is_empty() && row.tags.iter().all(|s| s == agent),
            "Protected, foreign or unverifiable process {pid} ({})",
            row.member.name
        );
        ensure!(
            i < 512 && !queue[..i].contains(&pid),
            "Ambiguous or oversized process tree"
        );
        members.push(row.member.clone());
        queue.extend(
            rows.iter()
                .filter(|(_, r)| r.member.parent == pid)
                .map(|(&pid, _)| pid),
        );
        i += 1;
    }
    Ok(members)
}

fn same(expected: &[Member], actual: &[Member]) -> bool {
    expected.len() == actual.len() && expected.iter().all(|v| actual.contains(v))
}

#[derive(Clone, Copy)]
enum Action {
    Stop(bool),
    Continue,
    Terminate,
}
fn stop(agent: &str, expected: &Tree, trim: bool) -> Result<Tree> {
    let mut held: Vec<Member> = vec![];
    let result = (|| {
        for pass in 0..16 {
            let rows = snapshot()?;
            let members = discover(&rows, agent)?;
            ensure!(
                if pass == 0 {
                    same(&expected.members, &members)
                } else {
                    held.iter().all(|m| members.contains(m))
                },
                "Tree changed before suspend"
            );
            let mut added = false;
            for m in &members {
                if held.contains(m) {
                    continue;
                }
                ensure!(!rows[&m.pid].stopped, "Process already stopped");
                platform::act(m, Action::Stop(trim))?;
                held.push(m.clone());
                added = true;
            }
            if !added && members.iter().all(|m| cfg!(windows) || rows[&m.pid].stopped) {
                let tree = Tree {
                    members,
                    group: None,
                    image: expected.image,
                    stopped: true,
                };
                #[cfg(target_os = "linux")]
                if let Some(group) = linux::freeze(&tree.members)? {
                    for m in held.iter().rev() {
                        if let Err(e) = platform::act(m, Action::Continue) {
                            linux::thaw(&group, &tree.members)?;
                            return Err(e);
                        }
                    }
                    return Ok(Tree {
                        group: Some(group),
                        ..tree
                    });
                }
                return Ok(tree);
            }
            thread::sleep(Duration::from_millis(15));
        }
        bail!("Process tree did not quiesce")
    })();
    if result.is_err() {
        for m in held.iter().rev() {
            let _ = platform::act(m, Action::Continue);
        }
    }
    result
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().collect();
    let op = args.get(1).context("Missing operation")?.as_str();
    #[cfg(target_os = "linux")]
    if op == "launch" || op == "restore" {
        return linux::namespace(&args);
    }
    #[cfg(unix)]
    ensure!(unsafe { libc::geteuid() } != 0, "Run as a regular user");
    let rows = snapshot()?;
    if op == "inspect" {
        let id = args.get(2).context("Missing agent")?;
        let tree = discover(&rows, id)?;
        println!("{}", serde_json::to_string(&tree)?);
        return Ok(());
    }
    if op == "cpu" {
        let mut members = discover(&rows, args.get(2).context("Missing agent")?)?;
        // Siblings can arrive in a different hash table order on each scan.
        members.sort_unstable_by_key(|m| m.pid);
        let mut sys = System::new();
        let ids: Vec<_> = members.iter().map(|m| Pid::from_u32(m.pid)).collect();
        sys.refresh_processes_specifics(
            ProcessesToUpdate::Some(&ids),
            true,
            ProcessRefreshKind::nothing().with_cpu().without_tasks(),
        );
        let times = ids
            .iter()
            .map(|pid| sys.process(*pid).map(|p| p.accumulated_cpu_time()))
            .collect::<Option<Vec<_>>>()
            .context("Missing CPU sample")?;
        println!("{}", serde_json::to_string(&times)?);
        return Ok(());
    }
    if op == "scan" {
        let mut found = HashMap::new();
        for tag in rows.values().flat_map(|row| &row.tags) {
            if !found.contains_key(tag)
                && let Ok(members) = discover(&rows, tag)
            {
                let image = rows[&members[0].pid].image;
                #[cfg(target_os = "linux")]
                let group = linux::frozen_group(&members);
                #[cfg(not(target_os = "linux"))]
                let group = None;
                let stopped = group.is_some() || members.iter().all(|m| rows[&m.pid].stopped);
                found.insert(
                    tag,
                    Tree {
                        members,
                        group,
                        image,
                        stopped,
                    },
                );
            }
        }
        #[cfg(not(target_os = "linux"))]
        let group = false;
        #[cfg(target_os = "linux")]
        let group = linux::delegated() || found.values().any(|t| linux::private_group(&t.members).is_some());
        println!(
            "{}",
            serde_json::json!({"trees":found,"group":group,"boot":platform::boot()?})
        );
        return Ok(());
    }
    let agent = args.get(2).context("Missing agent")?;
    let tree: Tree = serde_json::from_str(args.get(3).context("Missing identity")?)?;
    let members = discover(&rows, agent)?;
    ensure!(same(&tree.members, &members), "Stale or changed process tree");
    match op {
        "freeze" => println!(
            "{}",
            serde_json::to_string(&stop(agent, &tree, args.get(4).is_some_and(|s| s == "trim"))?)?
        ),
        "resume" => {
            #[cfg(target_os = "linux")]
            if let Some(group) = tree.group {
                return linux::thaw(&group, &members);
            }
            ensure!(
                members.iter().all(|m| cfg!(windows) || rows[&m.pid].stopped),
                "Tree is no longer suspended"
            );
            for (i, m) in members.iter().rev().enumerate() {
                if let Err(e) = platform::act(m, Action::Continue) {
                    for v in members.iter().rev().take(i) {
                        let _ = platform::act(v, Action::Stop(false));
                    }
                    return Err(e);
                }
            }
        }
        "terminate" => {
            for m in members.iter().rev() {
                platform::act(m, Action::Terminate)?;
            }
            for _ in 0..100 {
                if members
                    .iter()
                    .all(|m| platform::born(m.pid).ok().as_ref() != Some(&m.born))
                {
                    return Ok(());
                }
                thread::sleep(Duration::from_millis(30));
            }
            let remaining = snapshot()?;
            ensure!(
                members.iter().all(|m| !remaining.contains_key(&m.pid)),
                "Tree still running"
            );
        }
        #[cfg(target_os = "linux")]
        "dump" => linux::dump(&members, args.get(4).context("Missing checkpoint")?)?,
        _ => bail!("Unknown operation"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn table() -> Table {
        [(42, 1, "a"), (43, 42, "a"), (44, 43, "a"), (45, 1, "b")]
            .into_iter()
            .map(|(pid, parent, tag)| {
                (
                    pid,
                    Row {
                        member: Member {
                            pid,
                            parent,
                            born: pid.to_string(),
                            name: "fixture".into(),
                        },
                        owned: true,
                        stopped: false,
                        tags: vec![tag.into()],
                        image: false,
                    },
                )
            })
            .collect()
    }
    #[test]
    fn rejects_infrastructure_and_other_owners() {
        for name in [
            "hexu-server",
            "HEXU-UI.exe",
            "hexu-paseo-worker",
            "hexu-paseo-daemon",
            "paseo-agent",
            "hexu-paseo-terminal-worker",
            "/usr/bin/systemd",
            "launchd",
            "hexu-agent-freeze",
        ] {
            assert!(protected(name));
        }
        let mut t = table();
        t.get_mut(&44).unwrap().owned = false;
        assert!(discover(&t, "a").is_err());
        t.get_mut(&44).unwrap().owned = true;
        t.get_mut(&44).unwrap().tags.push("b".into());
        assert!(discover(&t, "a").is_err());
    }
    #[test]
    fn rejects_pid_reuse_and_multiple_roots() {
        let mut t = table();
        let tree = discover(&t, "a").unwrap();
        assert_eq!(tree.iter().map(|m| m.pid).collect::<Vec<_>>(), vec![42, 43, 44]);
        t.get_mut(&43).unwrap().member.born = "new".into();
        assert!(!same(&tree, &discover(&t, "a").unwrap()));
        t.get_mut(&45).unwrap().tags = vec!["a".into()];
        assert!(discover(&t, "a").is_err());
    }
}
