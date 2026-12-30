use super::*;
use std::fs::{File, OpenOptions};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn read(p: impl AsRef<Path>) -> Option<String> {
    fs::read_to_string(p).ok()
}
pub fn tag(p: impl AsRef<Path>) -> Option<String> {
    read(p).map(|t| t.trim().to_owned())
}
pub fn list(p: impl AsRef<Path>) -> Vec<PathBuf> {
    let mut paths: Vec<_> = fs::read_dir(p)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    paths.sort();
    paths
}
pub fn mode(_path: &Path, _mode: u32) -> io::Result<()> {
    #[cfg(unix)]
    fs::set_permissions(_path, fs::Permissions::from_mode(_mode))?;
    Ok(())
}
pub fn mkdir(p: &Path) -> io::Result<()> {
    let mut b = fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    b.mode(0o700);
    b.create(p)
}
pub fn sync_dir(_p: &Path) {
    #[cfg(unix)]
    let _ = File::open(_p).and_then(|f| f.sync_all());
}
pub fn sync_tree(p: &Path) -> Result {
    for e in fs::read_dir(p)? {
        let e = e?;
        let kind = e.file_type()?;
        if kind.is_dir() {
            sync_tree(&e.path())?
        } else if kind.is_file() {
            OpenOptions::new()
                .read(true)
                .write(cfg!(windows))
                .open(e.path())?
                .sync_all()?
        }
    }
    sync_dir(p);
    Ok(())
}
pub fn atomic(
    p: &Path,
    permissions: u32,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> Result {
    let parent = p.parent().unwrap_or(Path::new("."));
    mkdir(parent)?;
    let mut draft = tempfile::NamedTempFile::new_in(parent)?;
    write(draft.as_file_mut())?;
    mode(draft.path(), permissions)?;
    draft.as_file().sync_all()?;
    draft.persist(p).map_err(|e| e.error)?;
    sync_dir(parent);
    Ok(())
}
pub fn private(p: &Path, data: impl AsRef<[u8]>) -> Result {
    atomic(p, 0o600, |f| f.write_all(data.as_ref()))
}
pub fn save(p: &Path, data: &Json) -> Result {
    private(p, format!("{data:#}\n"))
}
#[cfg(unix)]
pub fn symlink(target: &Path, p: &Path) -> Result {
    let parent = p.parent().unwrap();
    mkdir(parent)?;
    let dir = tempfile::tempdir_in(parent)?;
    let tmp = dir.path().join("link");
    std::os::unix::fs::symlink(target, &tmp)?;
    fs::rename(tmp, p)?;
    sync_dir(parent);
    Ok(())
}
pub fn replace(staged: &Path, target: &Path, _running: bool) -> Result {
    mode(staged, 0o755)?;
    OpenOptions::new()
        .read(true)
        .write(cfg!(windows))
        .open(staged)?
        .sync_all()?;
    #[cfg(windows)]
    {
        let old = PathBuf::from(format!("{}.old", target.display()));
        if old.exists() {
            fs::remove_file(&old)?
        }
        if target.exists() {
            fs::rename(target, &old)?
        }
        if let Err(e) = fs::rename(staged, target) {
            if old.exists() && !target.exists() {
                fs::rename(old, target)?
            }
            return Err(e.into());
        }
        if !_running && old.exists() {
            fs::remove_file(old)?
        }
    }
    #[cfg(unix)]
    fs::rename(staged, target)?;
    sync_dir(target.parent().unwrap());
    Ok(())
}
pub fn alive(pid: u32) -> bool {
    if pid == 0 || pid > i32::MAX as u32 {
        return false;
    }
    #[cfg(unix)]
    unsafe {
        libc::kill(pid as i32, 0) == 0
            || io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::{Foundation::*, System::Threading::*};
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return GetLastError() == ERROR_ACCESS_DENIED;
        }
        let mut code = 0;
        let running = GetExitCodeProcess(h, &mut code) != 0 && code == 259;
        CloseHandle(h);
        running
    }
}
fn age(p: &Path) -> Duration {
    fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|m| m.elapsed().ok())
        .unwrap_or_default()
}
fn check_owner(path: &Path, label: &Path) -> Result {
    let raw = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    let pid = raw
        .lines()
        .next()
        .and_then(|s| s.trim().parse().ok())
        .filter(|p| alive(*p));
    if pid.is_some() || raw.trim().is_empty() && age(path) < Duration::from_secs(2) {
        let owner = pid.map_or("another process".into(), |p| format!("PID {p}"));
        return Err(error(
            "locked",
            format!("another tp ({owner}) is changing {}", label.display()),
        )
        .hint("try again when it is done"));
    }
    Ok(())
}
pub struct Lock {
    path: PathBuf,
    token: String,
}
impl Lock {
    pub fn acquire(path: &Path, label: &Path) -> Result<Self> {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let token = format!(
            "{}\n{}-{}\n",
            process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        );
        let parent = path.parent().unwrap();
        mkdir(parent)?;
        let guard = PathBuf::from(format!("{}.recover", path.display()));
        for _ in 0..3 {
            let mut opts = OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            opts.mode(0o600);
            match opts.open(path) {
                Ok(mut f) => {
                    if let Err(e) = f.write_all(token.as_bytes()).and_then(|_| f.sync_all()) {
                        let _ = fs::remove_file(path);
                        return Err(e.into());
                    }
                    sync_dir(parent);
                    return Ok(Self {
                        path: path.into(),
                        token,
                    });
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e.into()),
            }
            check_owner(path, label)?;
            if let Err(e) = fs::create_dir(&guard) {
                if e.kind() != io::ErrorKind::AlreadyExists {
                    return Err(e.into());
                }
                if age(&guard) >= Duration::from_secs(10) {
                    let _ = fs::remove_dir(&guard);
                    continue;
                }
                return Err(error(
                    "locked",
                    format!("another tp is recovering the lock for {}", label.display()),
                )
                .hint("try again in a moment"));
            }
            let res = check_owner(path, label).and_then(|_| match fs::remove_file(path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
                _ => Ok(()),
            });
            let _ = fs::remove_dir(&guard);
            res?;
        }
        Err(error(
            "locked",
            format!("another tp is changing {}", label.display()),
        )
        .hint("try again when it is done"))
    }
}
impl Drop for Lock {
    fn drop(&mut self) {
        if read(&self.path).as_ref() == Some(&self.token) {
            let _ = fs::remove_file(&self.path);
            sync_dir(self.path.parent().unwrap())
        }
    }
}

fn wait(mut child: process::Child, seconds: u64) -> io::Result<process::ExitStatus> {
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if start.elapsed() >= Duration::from_secs(seconds) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::ErrorKind::TimedOut.into());
        }
        thread::sleep(Duration::from_millis(10));
    }
}

pub fn background(command: &mut Command, seconds: u64) -> io::Result<process::Output> {
    use std::io::Seek;
    let mut log = tempfile::tempfile()?;
    let child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log.try_clone()?)
        .spawn()?;
    let status = wait(child, seconds)?;
    let mut stderr = vec![];
    if !status.success() {
        log.rewind()?;
        log.take(65536).read_to_end(&mut stderr)?;
    }
    Ok(process::Output {
        status,
        stdout: vec![],
        stderr,
    })
}

pub fn run(command: &mut Command, seconds: u64) -> io::Result<process::Output> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let drain = |mut pipe: Box<dyn Read + Send>| {
        thread::spawn(move || {
            let mut data = vec![];
            let _ = pipe.read_to_end(&mut data);
            data
        })
    };
    let out = drain(Box::new(child.stdout.take().unwrap()));
    let err = drain(Box::new(child.stderr.take().unwrap()));
    let status = wait(child, seconds)?;
    Ok(process::Output {
        status,
        stdout: out.join().unwrap_or_default(),
        stderr: err.join().unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aborted_write() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("file");
        private(&p, "original").unwrap();
        assert!(
            atomic(&p, 0o600, |f| {
                f.write_all(b"half")?;
                Err(io::Error::other("fault"))
            })
            .is_err()
        );
        assert_eq!(read(p).unwrap(), "original");
        assert_eq!(list(tmp.path()).len(), 1);
    }
    #[test]
    fn stale_and_stolen() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("lock");
        private(&p, "").unwrap();
        assert!(Lock::acquire(&p, &p).is_err());
        private(&p, "999999999\n").unwrap();
        let l = Lock::acquire(&p, &p).unwrap();
        assert!(Lock::acquire(&p, &p).is_err());
        private(&p, "different token").unwrap();
        drop(l);
        assert!(p.exists());
    }

    #[test]
    fn stale_recovery_guard_does_not_displace_a_live_owner() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lock");
        let guard = dir.path().join("lock.recover");
        fs::create_dir(&guard).unwrap();
        private(&path, "999999998\n").unwrap();
        assert!(matches!(
            Lock::acquire(&path, &path),
            Err(Error { kind: "locked", .. })
        ));
        assert_eq!(read(&path).unwrap(), "999999998\n");
        fs::remove_dir(&guard).unwrap();
        let owner = Lock::acquire(&path, &path).unwrap();
        let competitor = path.clone();
        assert!(
            thread::spawn(move || Lock::acquire(&competitor, &competitor).is_err())
                .join()
                .unwrap()
        );
        assert_eq!(read(&path).unwrap(), owner.token);
        drop(owner);
        assert!(!path.exists())
    }
    #[test]
    fn publish_failure_cleans_up_the_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("file");
        fs::create_dir(&target).unwrap();
        assert!(private(&target, "bytes").is_err());
        assert!(target.is_dir());
        assert_eq!(list(dir.path()), [target])
    }
}
