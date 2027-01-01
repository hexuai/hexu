use super::*;
use std::io;

#[cfg(target_os = "linux")]
pub fn boot() -> Result<String> {
    Ok(std::fs::read_to_string("/proc/sys/kernel/random/boot_id")?
        .trim()
        .into())
}
#[cfg(target_os = "macos")]
pub fn boot() -> Result<String> {
    Ok(String::from_utf8(
        process::Command::new("/usr/sbin/sysctl")
            .args(["-n", "kern.bootsessionuuid"])
            .output()?
            .stdout,
    )?
    .trim()
    .into())
}
#[cfg(windows)]
pub fn boot() -> Result<String> {
    // A creation timestamp is unique across boots even when the PID repeats.
    Ok("FILETIME".into())
}
#[cfg(target_os = "linux")]
pub fn born(pid: u32) -> Result<String> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat"))?;
    let mut fields = stat
        .rsplit_once(')')
        .context("Invalid stat")?
        .1
        .split_whitespace();
    ensure!(fields.next() != Some("Z"), "Exited process");
    Ok(fields.nth(18).context("Missing start time")?.to_owned())
}
#[cfg(target_os = "macos")]
pub fn born(pid: u32) -> Result<String> {
    use libc::*;
    let mut info: proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of_val(&info) as i32;
    let read = unsafe { proc_pidinfo(pid as i32, PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    ensure!(read == size, "Cannot read process start time");
    Ok(format!("{}:{}", info.pbi_start_tvsec, info.pbi_start_tvusec))
}

#[cfg(unix)]
pub fn act(m: &Member, action: Action) -> Result<()> {
    let signal = match action {
        Action::Stop(trim) => {
            let _ = trim;
            libc::SIGSTOP
        }
        Action::Continue => libc::SIGCONT,
        Action::Terminate => libc::SIGTERM,
    };
    #[cfg(target_os = "linux")]
    let handle = {
        use std::os::fd::{FromRawFd, OwnedFd};
        let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, m.pid, 0) };
        if fd < 0 {
            return Err(io::Error::last_os_error().into());
        }
        unsafe { OwnedFd::from_raw_fd(fd as i32) }
    };
    ensure!(born(m.pid)? == m.born, "Reused PID");
    #[cfg(target_os = "linux")]
    let rc = {
        use std::os::fd::AsRawFd;
        unsafe {
            libc::syscall(
                libc::SYS_pidfd_send_signal,
                handle.as_raw_fd(),
                signal,
                std::ptr::null::<libc::siginfo_t>(),
                0,
            )
        }
    };
    #[cfg(target_os = "macos")]
    let rc = unsafe { libc::kill(m.pid as i32, signal) };
    if rc != 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}

#[cfg(windows)]
pub use win::{act, born};
#[cfg(windows)]
mod win {
    use super::*;
    use windows_sys::Win32::{
        Foundation::{CloseHandle, FILETIME, HANDLE},
        System::{ProcessStatus::EmptyWorkingSet, Threading::*},
    };
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtSuspendProcess(process: HANDLE) -> i32;
        fn NtResumeProcess(process: HANDLE) -> i32;
    }
    struct Handle(HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
    impl Handle {
        fn open(pid: u32, rights: u32) -> Result<Self> {
            let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | rights, 0, pid) };
            if h.is_null() {
                return Err(io::Error::last_os_error().into());
            }
            Ok(Self(h))
        }
        fn time(&self) -> Result<String> {
            let mut t = [FILETIME::default(); 4];
            let p = t.as_mut_ptr();
            ensure!(
                unsafe { GetProcessTimes(self.0, p, p.add(1), p.add(2), p.add(3)) } != 0,
                "GetProcessTimes failed"
            );
            Ok(format!("{}:{}", t[0].dwHighDateTime, t[0].dwLowDateTime))
        }
    }
    pub fn born(pid: u32) -> Result<String> {
        Handle::open(pid, 0)?.time()
    }
    pub fn act(m: &Member, action: Action) -> Result<()> {
        let rights = match action {
            Action::Terminate => PROCESS_TERMINATE,
            Action::Stop(true) => PROCESS_SUSPEND_RESUME | PROCESS_SET_QUOTA,
            _ => PROCESS_SUSPEND_RESUME,
        };
        let h = Handle::open(m.pid, rights)?;
        ensure!(h.time()? == m.born, "Reused PID");
        unsafe {
            match action {
                Action::Stop(trim) => {
                    ensure!(NtSuspendProcess(h.0) >= 0, "Cannot suspend process");
                    if trim && EmptyWorkingSet(h.0) == 0 {
                        NtResumeProcess(h.0);
                        bail!("Cannot trim working set")
                    }
                }
                Action::Continue => ensure!(NtResumeProcess(h.0) >= 0, "Cannot resume process"),
                Action::Terminate => ensure!(TerminateProcess(h.0, 0) != 0, "Cannot terminate process"),
            }
        }
        Ok(())
    }
}
