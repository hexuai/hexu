//! OS-level thread priority tuning so the UI thread stays responsive under extreme system load.

#[cfg(target_os = "linux")]
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

#[cfg(unix)]
unsafe extern "C" {
    fn setpriority(which: i32, who: u32, prio: i32) -> i32;
}

/// Requests higher scheduling priority for the UI thread (best-effort, never fails).
/// Call early in `main()` before worker/GPU threads spawn.
pub fn boost_ui_thread_priority() {
    #[cfg(unix)]
    {
        // PRIO_PROCESS = 0, who = 0 (current thread on Linux). Kernel clamps to RLIMIT_NICE.
        unsafe {
            let _ = setpriority(0, 0, -20);
        }
    }
    #[cfg(target_os = "linux")]
    {
        // Top best-effort I/O class (class 2, priority 0) so UI never stalls behind background I/O.
        const THIS_THREAD: libc::c_int = 1; // IOPRIO_WHO_PROCESS, id 0
        const IOPRIO_BE_TOP: libc::c_int = 2 << 13;
        unsafe {
            libc::syscall(libc::SYS_ioprio_set, THIS_THREAD, 0, IOPRIO_BE_TOP);
        }
    }
}

/// The threads that draw frames, and whether they are real-time.
#[cfg(target_os = "linux")]
static FRAME_THREADS: std::sync::Mutex<(bool, Vec<libc::pid_t>)> = std::sync::Mutex::new((true, Vec::new()));

/// The id of the calling thread. `libc::gettid` needs glibc 2.30, and releases are linked for 2.28.
#[cfg(target_os = "linux")]
fn thread_id() -> libc::pid_t {
    // SAFETY: takes no arguments and cannot fail.
    unsafe { libc::syscall(libc::SYS_gettid) as libc::pid_t }
}

/// Promotes the calling thread to Linux real-time round-robin (`SCHED_RR | SCHED_RESET_ON_FORK`)
/// so typing, navigation, and scrolling preempt normal CFS/EEVDF workloads in < 50 µs even under
/// extreme system load (500+). Call after `eframe`/GPU driver threads are created so only the UI
/// thread and the one that draws hold real-time priority. Falls back to `boost_ui_thread_priority` when unprivileged.
/// While [`set_frame_threads_realtime`] is off, the promotion waits until it is on.
pub fn promote_ui_thread_realtime() {
    boost_ui_thread_priority();
    #[cfg(target_os = "linux")]
    {
        let thread = thread_id();
        let mut threads = FRAME_THREADS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        threads.1.push(thread);
        set_realtime(thread, threads.0);
    }
}

/// Turns real-time scheduling of the promoted threads on or off. Without vsync they hardly ever
/// wait, and a real-time thread that does not wait starves every normal thread on its core.
pub fn set_frame_threads_realtime(on: bool) {
    #[cfg(target_os = "linux")]
    {
        let mut threads = FRAME_THREADS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        threads.0 = on;
        for thread in &threads.1 {
            set_realtime(*thread, on);
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = on;
}

#[cfg(target_os = "linux")]
fn set_realtime(thread: libc::pid_t, on: bool) {
    // Priority 5 sits well below kernel audio/compositor RT threads while strictly preempting
    // every SCHED_OTHER / SCHED_BATCH / SCHED_IDLE task. `SCHED_RESET_ON_FORK` ensures
    // spawned child processes never inherit real-time scheduling, and only a privileged thread
    // may clear it.
    let (policy, sched_priority) = if on { (libc::SCHED_RR, 5) } else { (libc::SCHED_OTHER, 0) };
    let param = libc::sched_param { sched_priority };
    // SAFETY: valid policy/param for a thread of this process; failures are ignored.
    unsafe {
        let _ = libc::sched_setscheduler(thread, policy | libc::SCHED_RESET_ON_FORK, &param);
    }
}

/// Resets a worker thread out of real-time scheduling (if inherited) and lowers its CPU priority
/// so background work never preempts UI typing, clicks, or scrolling.
pub fn lower_worker_thread_priority() {
    #[cfg(unix)]
    {
        #[cfg(target_os = "linux")]
        reset_to_sched_other();
        unsafe {
            let _ = setpriority(0, 0, 10);
        }
    }
}

/// Resets an interactive I/O thread (WebSocket client, conversation cache) out of real-time
/// scheduling, so that it never preempts the UI thread, but keeps normal or slightly elevated CFS
/// and I/O priority, so that `nice 0` workloads do not starve it during system thrashing.
pub fn boost_io_thread_priority() {
    #[cfg(target_os = "linux")]
    reset_to_sched_other();
    #[cfg(unix)]
    unsafe {
        // Best-effort negative nice; silently clamps when unprivileged and never drops below 0.
        if setpriority(0, 0, -5) != 0 {
            let _ = setpriority(0, 0, 0);
        }
    }
    #[cfg(target_os = "linux")]
    {
        // Best-effort I/O class priority 1: just below UI (prio 0), ahead of default (prio 4).
        const THIS_THREAD: libc::c_int = 1; // IOPRIO_WHO_PROCESS, id 0
        const IOPRIO_BE_HIGH: libc::c_int = (2 << 13) | 1;
        unsafe {
            libc::syscall(libc::SYS_ioprio_set, THIS_THREAD, 0, IOPRIO_BE_HIGH);
        }
    }
}

/// Lets a thread that reads/writes many files run only when nothing else needs the CPU or the disk.
pub fn make_thread_idle() {
    #[cfg(target_os = "linux")]
    reset_to_sched_other();
    #[cfg(unix)]
    unsafe {
        let _ = setpriority(0, 0, 19);
    }
    #[cfg(target_os = "linux")]
    {
        const THIS_THREAD: libc::c_int = 1; // IOPRIO_WHO_PROCESS, with id 0
        const IDLE: libc::c_int = 3 << 13; // IOPRIO_CLASS_IDLE
        // SAFETY: the call takes no pointers. It is best-effort.
        unsafe {
            libc::syscall(libc::SYS_ioprio_set, THIS_THREAD, 0, IDLE);
        }
    }
}

/// Resets the calling thread to `SCHED_OTHER`. Preserves `SCHED_RESET_ON_FORK` when already set,
/// because Linux returns `EPERM` when clearing `SCHED_RESET_ON_FORK` without `CAP_SYS_NICE`.
#[cfg(target_os = "linux")]
fn reset_to_sched_other() {
    let param = libc::sched_param { sched_priority: 0 };
    unsafe {
        if libc::sched_setscheduler(0, libc::SCHED_OTHER, &param) != 0 {
            let _ = libc::sched_setscheduler(
                0,
                libc::SCHED_OTHER | libc::SCHED_RESET_ON_FORK,
                &param,
            );
        }
    }
}

/// The part of the physical memory that [`keep_in_memory`] may take.
#[cfg(target_os = "linux")]
const LOCKED_SHARE: u64 = 16;
#[cfg(target_os = "linux")]
static LOCKED: AtomicBool = AtomicBool::new(false);

/// Keeps what this process has touched, and what it will touch, out of swap. Otherwise the first
/// frame of a tab that was not on screen for a while waits for a page fault per 4 KiB of its history.
///
/// Tells whether it did. It needs an unlimited `RLIMIT_MEMLOCK`, as allocations fail at a limit.
pub fn keep_in_memory() -> bool {
    #[cfg(target_os = "linux")]
    {
        let mut limit = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
        // SAFETY: the calls read and write only `limit`.
        let unlimited = unsafe {
            libc::getrlimit(libc::RLIMIT_MEMLOCK, &raw mut limit) == 0
                && limit.rlim_max == libc::RLIM_INFINITY
                && {
                    limit.rlim_cur = libc::RLIM_INFINITY;
                    libc::setrlimit(libc::RLIMIT_MEMLOCK, &raw const limit) == 0
                }
        };
        // SAFETY: the call takes no pointers. Memory that was never touched stays unused.
        let locked = unlimited
            && unsafe { libc::mlockall(libc::MCL_CURRENT | libc::MCL_FUTURE | libc::MCL_ONFAULT) } == 0;
        LOCKED.store(locked, Relaxed);
        locked
    }
    #[cfg(not(target_os = "linux"))]
    false
}

/// Lets the system swap this process again.
#[cfg(target_os = "linux")]
pub fn release_memory() {
    if LOCKED.swap(false, Relaxed) {
        // SAFETY: the call takes no arguments.
        unsafe { libc::munlockall() };
    }
}

/// Gives up [`keep_in_memory`] once the process has grown past its part of the physical memory. Reads
/// `/proc`, so call it from a worker.
pub fn release_memory_if_large() {
    #[cfg(target_os = "linux")]
    if LOCKED.load(Relaxed) {
        // SAFETY: the calls take no pointers.
        let (pages, size) = unsafe { (libc::sysconf(libc::_SC_PHYS_PAGES), libc::sysconf(libc::_SC_PAGESIZE)) };
        let physical = u64::try_from(pages).unwrap_or(0) * u64::try_from(size).unwrap_or(0);
        if let Some(usage) = process_usage().filter(|usage| usage.memory > physical / LOCKED_SHARE) {
            log::warn!("{} MB in use, no longer kept out of swap", usage.memory >> 20);
            release_memory();
        }
    }
}

/// CPU time the whole process has used, in seconds.
pub fn cpu_time() -> Option<f64> {
    #[cfg(target_os = "linux")]
    {
        let mut time = std::mem::MaybeUninit::<libc::timespec>::uninit();
        // SAFETY: the call fills `time` when it returns 0.
        let time = unsafe {
            if libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, time.as_mut_ptr()) != 0 {
                return None;
            }
            time.assume_init()
        };
        Some(time.tv_sec as f64 + time.tv_nsec as f64 * 1e-9)
    }
    #[cfg(not(target_os = "linux"))]
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProcessUsage {
    /// Resident memory in bytes.
    pub memory: u64,
    pub threads: u64,
}

/// What this process holds, where the system has `/proc`.
pub fn process_usage() -> Option<ProcessUsage> {
    parse_usage(&std::fs::read_to_string("/proc/self/status").ok()?)
}

fn parse_usage(status: &str) -> Option<ProcessUsage> {
    let field = |name: &str| {
        let value = status.lines().find_map(|line| line.strip_prefix(name))?;
        value.split_ascii_whitespace().next()?.parse::<u64>().ok()
    };
    Some(ProcessUsage {
        memory: field("VmRSS:")? * 1024,
        threads: field("Threads:")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_is_read_from_the_status_file() {
        let status = "Name:\ttpui\nVmRSS:\t  145408 kB\nThreads:\t14\n";
        let usage = ProcessUsage {
            memory: 145_408 * 1024,
            threads: 14,
        };
        assert_eq!(parse_usage(status), Some(usage));
        assert_eq!(parse_usage("Name:\ttpui\n"), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn kept_memory_is_not_paged_out() {
        const PAGE: usize = 4096;
        const PAGES: usize = 256;
        // SAFETY: a new mapping, which only this test uses and takes down.
        unsafe {
            let (access, kind) = (libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS);
            let at = libc::mmap(std::ptr::null_mut(), PAGES * PAGE, access, kind, -1, 0);
            assert_ne!(at, libc::MAP_FAILED);
            std::ptr::write_bytes(at.cast::<u8>(), 7, PAGES * PAGE);
            // Without the right to lock memory there is nothing to see.
            if keep_in_memory() {
                libc::madvise(at, PAGES * PAGE, libc::MADV_PAGEOUT);
                let mut resident = [0u8; PAGES];
                assert_eq!(libc::mincore(at, PAGES * PAGE, resident.as_mut_ptr()), 0);
                assert!(resident.iter().all(|page| page & 1 == 1));
                release_memory();
            }
            libc::munmap(at, PAGES * PAGE);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_thread_that_draws_leaves_realtime_from_another_thread() {
        let thread = thread_id();
        set_realtime(thread, true);
        if unsafe { libc::sched_getscheduler(0) } & !libc::SCHED_RESET_ON_FORK != libc::SCHED_RR {
            eprintln!("did not run: real-time scheduling is not allowed here");
            return;
        }
        std::thread::spawn(move || set_realtime(thread, false)).join().expect("the other thread finished");
        assert_eq!(unsafe { libc::sched_getscheduler(0) } & !libc::SCHED_RESET_ON_FORK, libc::SCHED_OTHER);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn worker_demotion_resets_realtime_policy_to_sched_other() {
        let handle = std::thread::spawn(|| {
            promote_ui_thread_realtime();
            lower_worker_thread_priority();
            let policy = unsafe { libc::sched_getscheduler(0) } & !libc::SCHED_RESET_ON_FORK;
            assert_eq!(policy, libc::SCHED_OTHER);
        });
        handle.join().expect("worker thread finished");
    }
}
