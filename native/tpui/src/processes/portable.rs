use super::{
    DiskUse, INTERVAL, Ids, Known, ProcessInfo, ProcessPriority, ProcessSnapshot, Stat,
    find_owners, parse_command,
};
use std::collections::HashMap;
use std::io;
use std::time::Instant;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

pub(super) struct Sampler {
    system: System,
    #[cfg(windows)]
    disks: sysinfo::Disks,
    sampled_at: Option<Instant>,
}

impl Sampler {
    pub(super) fn new() -> Self {
        Self {
            system: System::new(),
            #[cfg(windows)]
            disks: sysinfo::Disks::new(),
            sampled_at: None,
        }
    }

    pub(super) fn is_warm(&self) -> bool {
        self.sampled_at
            .is_some_and(|at| at.elapsed() < INTERVAL * 2)
    }

    pub(super) fn sample(&mut self) -> ProcessSnapshot {
        let warm = self.is_warm();
        let now = Instant::now();
        let elapsed = self
            .sampled_at
            .replace(now)
            .map(|at| now.duration_since(at));
        self.system.refresh_memory();
        self.system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing()
                .with_cpu()
                .with_memory()
                .with_disk_usage()
                .with_cmd(UpdateKind::OnlyIfNotSet)
                .with_environ(UpdateKind::OnlyIfNotSet)
                .with_cwd(UpdateKind::Always),
        );
        let entries = self.system.processes();
        let known = entries
            .values()
            .map(|process| {
                let pid = process.pid().as_u32();
                let parent = process.parent().filter(|parent| {
                    entries
                        .get(parent)
                        .is_some_and(|p| p.start_time() <= process.start_time())
                });
                let cmd = process.cmd().join(std::ffi::OsStr::new("\0"));
                let ids = Ids::from_entries(
                    process
                        .environ()
                        .iter()
                        .map(|entry| entry.as_encoded_bytes()),
                );
                let comm = process.name().to_string_lossy();
                let (name, args) = parse_command(cmd.as_encoded_bytes(), &comm);
                let stat = Stat {
                    parent: parent.map_or(0, sysinfo::Pid::as_u32),
                    ..Stat::default()
                };
                (
                    pid,
                    Known {
                        stat,
                        ids,
                        name,
                        args,
                        disk: None,
                    },
                )
            })
            .collect::<HashMap<_, _>>();
        let mut owners = find_owners(&known);
        let mut processes = Vec::new();
        #[cfg(windows)]
        let mut ports = listening_ports();
        for (pid, data) in known {
            let Some(owner) = owners.remove(&pid).flatten() else {
                continue;
            };
            let process = &entries[&sysinfo::Pid::from_u32(pid)];
            let Ok(started) = process_start(pid) else {
                continue;
            };
            if start_seconds(started) != process.start_time() {
                continue;
            }
            let disk = process.disk_usage();
            let seconds = elapsed
                .filter(|_| warm)
                .map(|elapsed| elapsed.as_secs_f64().max(0.001));
            processes.push(ProcessInfo {
                live_cwd: process
                    .cwd()
                    .map(|path| path.to_string_lossy().into_owned()),
                pid,
                parent: data.stat.parent,
                started,
                started_at: process.start_time() as i64,
                name: data.name,
                args: data.args,
                owner,
                cpu: if warm { process.cpu_usage() } else { 0.0 },
                memory: process.memory(),
                disk: seconds.map_or_else(DiskUse::default, |seconds| {
                    DiskUse {
                        read: disk.read_bytes,
                        written: disk.written_bytes,
                    }
                    .per_second(seconds)
                }),
                gpu: 0.0,
                vram: 0,
                #[cfg(windows)]
                listening_ports: ports.remove(&pid).unwrap_or_default(),
                #[cfg(not(windows))]
                listening_ports: Vec::new(),
                open_scratch_paths: Vec::new(),
            });
        }
        processes.sort_by_key(|process| process.pid);
        #[cfg(target_os = "macos")]
        let space = std::env::home_dir().as_deref().and_then(super::disk_space);
        #[cfg(windows)]
        let space = {
            self.disks.refresh(true);
            std::env::home_dir().and_then(|home| {
                self.disks
                    .list()
                    .iter()
                    .filter(|disk| home.starts_with(disk.mount_point()) && disk.total_space() > 0)
                    .max_by_key(|disk| disk.mount_point().components().count())
                    .map(|disk| super::DiskSpace {
                        total: disk.total_space(),
                        free: disk.available_space(),
                    })
            })
        };
        ProcessSnapshot {
            processes,
            cores: std::thread::available_parallelism().map_or(1, usize::from),
            total_memory: self.system.total_memory(),
            space,
            ..ProcessSnapshot::default()
        }
    }
}

fn check_start(actual: u64, expected: u64) -> io::Result<()> {
    if actual == expected {
        Ok(())
    } else {
        Err(io::Error::new(io::ErrorKind::NotFound, "it already ended"))
    }
}

#[cfg(target_os = "macos")]
fn process_start(pid: u32) -> io::Result<u64> {
    let pid = i32::try_from(pid)
        .ok()
        .filter(|pid| *pid > 0)
        .ok_or_else(|| io::Error::other("invalid process ID"))?;
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::uninit();
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
    // SAFETY: info points to a buffer suitable for PROC_PIDTBSDINFO.
    let info = unsafe {
        if libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        ) != size
        {
            return Err(io::Error::last_os_error());
        }
        info.assume_init()
    };
    Ok(info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec)
}

#[cfg(target_os = "macos")]
fn start_seconds(started: u64) -> u64 {
    started / 1_000_000
}

#[cfg(target_os = "macos")]
pub(super) fn terminate(pid: u32, started: u64) -> io::Result<()> {
    check_start(process_start(pid)?, started)?;
    // SAFETY: process_start verified a positive pid, and kill takes only scalar arguments.
    if unsafe { libc::kill(pid as libc::pid_t, libc::SIGTERM) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(target_os = "macos")]
pub(super) fn set_priority(priority: ProcessPriority, pid: u32, started: u64) -> io::Result<()> {
    check_start(process_start(pid)?, started)?;
    let (which, value) = match priority {
        ProcessPriority::CpuNice(nice) => (libc::PRIO_PROCESS, nice),
        ProcessPriority::Background(enabled) => (
            libc::PRIO_DARWIN_PROCESS,
            if enabled { libc::PRIO_DARWIN_BG } else { 0 },
        ),
    };
    // SAFETY: process_start verified a positive pid, and setpriority takes only scalar arguments.
    if unsafe { libc::setpriority(which, pid, value) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_INSUFFICIENT_BUFFER, FILETIME, HANDLE, NO_ERROR},
    System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_ACCESS_RIGHTS, PROCESS_QUERY_LIMITED_INFORMATION,
        PROCESS_SET_INFORMATION, PROCESS_TERMINATE, SetPriorityClass, TerminateProcess,
    },
};

#[cfg(windows)]
struct ProcessHandle(HANDLE);

#[cfg(windows)]
impl ProcessHandle {
    fn open(pid: u32, access: PROCESS_ACCESS_RIGHTS) -> io::Result<Self> {
        // SAFETY: OpenProcess takes only scalar arguments.
        let handle = unsafe { OpenProcess(access | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if handle.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(handle))
        }
    }

    fn started(&self) -> io::Result<u64> {
        let zero = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut created, mut exit, mut kernel, mut user) = (zero, zero, zero, zero);
        // SAFETY: The process handle is open and the four output pointers are valid.
        if unsafe { GetProcessTimes(self.0, &mut created, &mut exit, &mut kernel, &mut user) } == 0
        {
            Err(io::Error::last_os_error())
        } else {
            Ok((u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
        }
    }
}

#[cfg(windows)]
impl Drop for ProcessHandle {
    fn drop(&mut self) {
        // SAFETY: This owns the handle returned by OpenProcess.
        unsafe { CloseHandle(self.0) };
    }
}

#[cfg(windows)]
fn process_start(pid: u32) -> io::Result<u64> {
    ProcessHandle::open(pid, 0)?.started()
}

#[cfg(windows)]
fn start_seconds(started: u64) -> u64 {
    const WINDOWS_TO_UNIX_SECONDS: u64 = 11_644_473_600;
    (started / 10_000_000).saturating_sub(WINDOWS_TO_UNIX_SECONDS)
}

#[cfg(windows)]
pub(super) fn terminate(pid: u32, started: u64) -> io::Result<()> {
    let process = ProcessHandle::open(pid, PROCESS_TERMINATE)?;
    check_start(process.started()?, started)?;
    // SAFETY: The handle is open with PROCESS_TERMINATE and was checked above.
    if unsafe { TerminateProcess(process.0, 1) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(windows)]
pub(super) fn set_priority(priority: ProcessPriority, pid: u32, started: u64) -> io::Result<()> {
    let process = ProcessHandle::open(pid, PROCESS_SET_INFORMATION)?;
    check_start(process.started()?, started)?;
    match priority {
        ProcessPriority::CpuClass(class) => {
            // SAFETY: The handle is open with PROCESS_SET_INFORMATION and was checked above.
            if unsafe { SetPriorityClass(process.0, class) } == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        }
        ProcessPriority::WindowsIo(hint) => set_windows_io_priority(&process, hint),
    }
}

#[cfg(windows)]
fn set_windows_io_priority(process: &ProcessHandle, hint: i32) -> io::Result<()> {
    use windows_sys::{
        Wdk::{
            Foundation::{IoPriorityLow, IoPriorityNormal, IoPriorityVeryLow},
            System::Threading::{PROCESSINFOCLASS, ProcessIoPriority},
        },
        Win32::Foundation::{NTSTATUS, RtlNtStatusToDosError},
    };

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtSetInformationProcess(
            process: HANDLE,
            class: PROCESSINFOCLASS,
            value: *const std::ffi::c_void,
            length: u32,
        ) -> NTSTATUS;
    }

    if ![IoPriorityNormal, IoPriorityLow, IoPriorityVeryLow].contains(&hint) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid I/O priority",
        ));
    }
    // SAFETY: ProcessIoPriority reads a single IO_PRIORITY_HINT from the supplied buffer.
    let status = unsafe {
        NtSetInformationProcess(
            process.0,
            ProcessIoPriority,
            std::ptr::from_ref(&hint).cast(),
            size_of::<i32>() as u32,
        )
    };
    if status < 0 {
        // SAFETY: The function translates the NTSTATUS returned above.
        Err(io::Error::from_raw_os_error(
            unsafe { RtlNtStatusToDosError(status) } as i32,
        ))
    } else {
        Ok(())
    }
}

#[cfg(windows)]
fn listening_ports() -> HashMap<u32, Vec<u16>> {
    use windows_sys::Win32::{
        NetworkManagement::IpHelper::{MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID},
        Networking::WinSock::{AF_INET, AF_INET6},
    };

    let mut ports = HashMap::<u32, Vec<u16>>::new();
    // SAFETY: Each address family is paired with its Win32 row type.
    for row in unsafe { tcp_listener_rows::<MIB_TCPROW_OWNER_PID>(AF_INET) } {
        ports
            .entry(row.dwOwningPid)
            .or_default()
            .push(u16::from_be(row.dwLocalPort as u16));
    }
    // SAFETY: Each address family is paired with its Win32 row type.
    for row in unsafe { tcp_listener_rows::<MIB_TCP6ROW_OWNER_PID>(AF_INET6) } {
        ports
            .entry(row.dwOwningPid)
            .or_default()
            .push(u16::from_be(row.dwLocalPort as u16));
    }
    for list in ports.values_mut() {
        list.sort_unstable();
        list.dedup();
    }
    ports
}

#[cfg(windows)]
unsafe fn tcp_listener_rows<Row: Copy>(family: u16) -> Vec<Row> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, TCP_TABLE_OWNER_PID_LISTENER,
    };

    let mut bytes = 0;
    let mut buffer = Vec::<u32>::new();
    for _ in 0..3 {
        let table = if buffer.is_empty() {
            std::ptr::null_mut()
        } else {
            buffer.as_mut_ptr().cast()
        };
        // SAFETY: A null buffer requests the size. Otherwise the initialized buffer has
        // at least `bytes` writable bytes.
        let result = unsafe {
            GetExtendedTcpTable(
                table,
                &mut bytes,
                0,
                u32::from(family),
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            )
        };
        if result == ERROR_INSUFFICIENT_BUFFER {
            buffer.resize((bytes as usize).div_ceil(size_of::<u32>()), 0);
            continue;
        }
        if result != NO_ERROR || buffer.is_empty() {
            break;
        }
        let count = buffer[0] as usize;
        let capacity = (buffer.len() - 1) * size_of::<u32>() / size_of::<Row>();
        if count <= capacity {
            // SAFETY: Both Win32 row types contain only integers/byte arrays and follow the
            // count without padding. The capacity check bounds the reads.
            let rows = unsafe { std::slice::from_raw_parts(buffer.as_ptr().add(1).cast(), count) };
            return rows.to_vec();
        }
        break;
    }
    Vec::new()
}
