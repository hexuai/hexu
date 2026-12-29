use crate::{
    connection::Connection,
    relay,
    turbopaseo::{
        TP_TRANSPORT_SHM, TP_TRANSPORT_UNIX, TP_TRANSPORT_WS, TpC2sOp, TpInboundMessage,
        TpInboundRef, TurbopaseoClientSession, wire_telemetry_record_decode,
        wire_telemetry_record_rx, wire_telemetry_record_tx, wire_telemetry_reset,
        wire_telemetry_set_transport, wire_telemetry_set_version,
    },
};
use futures_util::{SinkExt, StreamExt};
use std::time::Instant;
use tokio_tungstenite::tungstenite::{Error, Message, protocol::WebSocketConfig};

#[cfg(unix)]
const TP3_UNIX_FRAME_TEXT: u8 = 0x01;
#[cfg(unix)]
const TP3_UNIX_FRAME_BINARY: u8 = 0x02;
#[cfg(unix)]
const TP3_UNIX_FRAME_RAW_BIN: u8 = 0x03;
#[cfg(unix)]
const TP3_UNIX_FRAME_CLOSE: u8 = 0x04;
#[cfg(unix)]
const TP3_UNIX_MAX_FRAME_BYTES: usize = 32 * 1024 * 1024;

// Lock-free SPSC shared-memory ring layout (byte-identical to Tp3ShmRing in turbopaseo-node.ts)
#[cfg(unix)]
pub const TP3_SHM_MAGIC: u32 = 0x5450_3353; // "TP3S"
#[cfg(unix)]
pub const TP3_SHM_VERSION: u32 = 1;
#[cfg(unix)]
pub const TP3_SHM_HEADER_BYTES: usize = 128;
#[cfg(unix)]
pub const TP3_SHM_RING_BYTES: usize = 1024 * 1024; // 1 MiB power-of-2 ring per direction
#[cfg(unix)]
pub const TP3_SHM_TOTAL_BYTES: usize = TP3_SHM_HEADER_BYTES + 2 * TP3_SHM_RING_BYTES;

#[cfg(unix)]
struct ShmRegion {
    ptr: *mut u8,
    len: usize,
}

#[cfg(unix)]
unsafe impl Send for ShmRegion {}
#[cfg(unix)]
unsafe impl Sync for ShmRegion {}

#[cfg(unix)]
impl Drop for ShmRegion {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe {
                libc::munmap(self.ptr as *mut libc::c_void, self.len);
            }
        }
    }
}

#[cfg(unix)]
impl ShmRegion {
    fn open_or_create(path: &str, create: bool) -> Result<Self, String> {
        use std::os::unix::io::AsRawFd;
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(create)
            .truncate(false)
            .open(path)
            .map_err(|e| format!("SHM open failed ({path}): {e}"))?;
        if create {
            file.set_len(TP3_SHM_TOTAL_BYTES as u64)
                .map_err(|e| format!("SHM resize failed: {e}"))?;
        }
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                TP3_SHM_TOTAL_BYTES,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            return Err(format!("SHM mmap failed ({path})"));
        }
        let region = Self {
            ptr: ptr as *mut u8,
            len: TP3_SHM_TOTAL_BYTES,
        };
        if create {
            unsafe {
                std::ptr::write_bytes(region.ptr, 0, TP3_SHM_HEADER_BYTES);
                *(region.ptr as *mut u32) = TP3_SHM_MAGIC;
                *(region.ptr.add(4) as *mut u32) = TP3_SHM_VERSION;
                *(region.ptr.add(8) as *mut u32) = TP3_SHM_RING_BYTES as u32;
            }
        } else {
            let magic = unsafe { *(region.ptr as *const u32) };
            let ver = unsafe { *(region.ptr.add(4) as *const u32) };
            let ring_sz = unsafe { *(region.ptr.add(8) as *const u32) } as usize;
            if magic != TP3_SHM_MAGIC || ver != TP3_SHM_VERSION || ring_sz != TP3_SHM_RING_BYTES {
                return Err("Invalid TP3 SHM header".into());
            }
        }
        Ok(region)
    }

    fn from_raw_fd(fd: std::os::unix::io::RawFd) -> Result<Self, String> {
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                TP3_SHM_TOTAL_BYTES,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd,
                0,
            )
        };
        unsafe { libc::close(fd) };
        if ptr == libc::MAP_FAILED {
            return Err("SHM mmap on received fd failed".into());
        }
        let region = Self {
            ptr: ptr as *mut u8,
            len: TP3_SHM_TOTAL_BYTES,
        };
        let magic = unsafe { *(region.ptr as *const u32) };
        let ver = unsafe { *(region.ptr.add(4) as *const u32) };
        let ring_sz = unsafe { *(region.ptr.add(8) as *const u32) } as usize;
        if magic != TP3_SHM_MAGIC || ver != TP3_SHM_VERSION || ring_sz != TP3_SHM_RING_BYTES {
            return Err("Invalid TP3 memfd SHM header".into());
        }
        Ok(region)
    }

    #[inline(always)]
    fn atomic_u32(&self, byte_offset: usize) -> &std::sync::atomic::AtomicU32 {
        unsafe { &*(self.ptr.add(byte_offset) as *const std::sync::atomic::AtomicU32) }
    }

    #[inline(always)]
    fn s2c_data(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.ptr.add(TP3_SHM_HEADER_BYTES), TP3_SHM_RING_BYTES) }
    }

    #[inline(always)]
    fn c2s_data_mut(&self) -> &mut [u8] {
        unsafe {
            std::slice::from_raw_parts_mut(
                self.ptr.add(TP3_SHM_HEADER_BYTES + TP3_SHM_RING_BYTES),
                TP3_SHM_RING_BYTES,
            )
        }
    }

    #[cfg(test)]
    #[inline(always)]
    fn s2c_data_mut(&self) -> &mut [u8] {
        unsafe {
            std::slice::from_raw_parts_mut(self.ptr.add(TP3_SHM_HEADER_BYTES), TP3_SHM_RING_BYTES)
        }
    }

    #[cfg(test)]
    #[inline(always)]
    fn c2s_data(&self) -> &[u8] {
        unsafe {
            std::slice::from_raw_parts(
                self.ptr.add(TP3_SHM_HEADER_BYTES + TP3_SHM_RING_BYTES),
                TP3_SHM_RING_BYTES,
            )
        }
    }
}

#[cfg(unix)]
fn shm_ring_write(
    ring: &mut [u8],
    head_atom: &std::sync::atomic::AtomicU32,
    tail_atom: &std::sync::atomic::AtomicU32,
    kind: u8,
    payload: &[u8],
) -> bool {
    use std::sync::atomic::Ordering;
    let total = 5 + payload.len();
    if total >= TP3_SHM_RING_BYTES {
        return false;
    }
    let head = head_atom.load(Ordering::Relaxed);
    let tail = tail_atom.load(Ordering::Acquire);
    let used = head.wrapping_sub(tail) as usize;
    if TP3_SHM_RING_BYTES - used <= total {
        return false;
    }
    let mask = TP3_SHM_RING_BYTES - 1;
    let mut hdr = [0u8; 5];
    hdr[0] = kind;
    hdr[1..5].copy_from_slice(&(payload.len() as u32).to_le_bytes());

    let mut pos = (head as usize) & mask;
    let first = (TP3_SHM_RING_BYTES - pos).min(5);
    ring[pos..pos + first].copy_from_slice(&hdr[..first]);
    if first < 5 {
        ring[..5 - first].copy_from_slice(&hdr[first..]);
    }
    pos = (pos + 5) & mask;

    let p_first = (TP3_SHM_RING_BYTES - pos).min(payload.len());
    ring[pos..pos + p_first].copy_from_slice(&payload[..p_first]);
    if p_first < payload.len() {
        ring[..payload.len() - p_first].copy_from_slice(&payload[p_first..]);
    }
    head_atom.store(head.wrapping_add(total as u32), Ordering::Release);
    true
}

#[cfg(unix)]
fn shm_ring_read(
    ring: &[u8],
    head_atom: &std::sync::atomic::AtomicU32,
    tail_atom: &std::sync::atomic::AtomicU32,
) -> Option<Result<(u8, Vec<u8>), &'static str>> {
    use std::sync::atomic::Ordering;
    let tail = tail_atom.load(Ordering::Relaxed);
    let head = head_atom.load(Ordering::Acquire);
    let avail = head.wrapping_sub(tail) as usize;
    if avail < 5 {
        return None;
    }
    let mask = TP3_SHM_RING_BYTES - 1;
    let mut hdr = [0u8; 5];
    let pos = (tail as usize) & mask;
    let first = (TP3_SHM_RING_BYTES - pos).min(5);
    hdr[..first].copy_from_slice(&ring[pos..pos + first]);
    if first < 5 {
        hdr[first..].copy_from_slice(&ring[..5 - first]);
    }
    let kind = hdr[0];
    let len = u32::from_le_bytes([hdr[1], hdr[2], hdr[3], hdr[4]]) as usize;
    if len >= TP3_SHM_RING_BYTES {
        return Some(Err("SHM frame exceeds ring capacity"));
    }
    if avail < 5 + len {
        return None;
    }
    let p_pos = (pos + 5) & mask;
    let mut payload = vec![0u8; len];
    let p_first = (TP3_SHM_RING_BYTES - p_pos).min(len);
    payload[..p_first].copy_from_slice(&ring[p_pos..p_pos + p_first]);
    if p_first < len {
        payload[p_first..].copy_from_slice(&ring[..len - p_first]);
    }
    tail_atom.store(tail.wrapping_add((5 + len) as u32), Ordering::Release);
    Some(Ok((kind, payload)))
}

#[cfg(target_os = "linux")]
struct IoUringPoll {
    ring_fd: i32,
    sq_ptr: *mut u8,
    sq_sz: usize,
    cq_ptr: *mut u8,
    cq_sz: usize,
    sqes: *mut [u8; 64],
    sqes_sz: usize,
    sq_tail_off: usize,
    sq_mask: u32,
    sq_array_off: usize,
    cq_head_off: usize,
    cq_tail_off: usize,
    cq_mask: u32,
    cqes_off: usize,
}

#[cfg(target_os = "linux")]
unsafe impl Send for IoUringPoll {}

#[cfg(target_os = "linux")]
impl Drop for IoUringPoll {
    fn drop(&mut self) {
        unsafe {
            libc::munmap(self.sqes as *mut libc::c_void, self.sqes_sz);
            if self.cq_ptr != self.sq_ptr {
                libc::munmap(self.cq_ptr as *mut libc::c_void, self.cq_sz);
            }
            libc::munmap(self.sq_ptr as *mut libc::c_void, self.sq_sz);
            libc::close(self.ring_fd);
        }
    }
}

#[cfg(target_os = "linux")]
impl IoUringPoll {
    fn new() -> Option<Self> {
        const IORING_FEAT_SINGLE_MMAP: u32 = 1;
        const IORING_OFF_SQ_RING: libc::off_t = 0;
        const IORING_OFF_CQ_RING: libc::off_t = 0x0800_0000;
        const IORING_OFF_SQES: libc::off_t = 0x1000_0000;

        let mut params = [0u8; 120];
        let ring_fd = unsafe {
            libc::syscall(libc::SYS_io_uring_setup, 8u32 as libc::c_uint, params.as_mut_ptr()) as i32
        };
        if ring_fd < 0 {
            return None;
        }
        let u32_at = |off: usize| -> u32 {
            u32::from_ne_bytes([params[off], params[off + 1], params[off + 2], params[off + 3]])
        };
        let sq_entries = u32_at(0) as usize;
        let cq_entries = u32_at(4) as usize;
        let features = u32_at(24);
        let sq_tail_off = u32_at(44) as usize;
        let sq_mask_off = u32_at(48) as usize;
        let sq_array_off = u32_at(64) as usize;
        let cq_head_off = u32_at(80) as usize;
        let cq_tail_off = u32_at(84) as usize;
        let cq_mask_off = u32_at(88) as usize;
        let cqes_off = u32_at(100) as usize;

        let mut sq_sz = sq_array_off + sq_entries * 4;
        let mut cq_sz = cqes_off + cq_entries * 16;
        if (features & IORING_FEAT_SINGLE_MMAP) != 0 {
            sq_sz = sq_sz.max(cq_sz);
            cq_sz = sq_sz;
        }
        let sq_ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                sq_sz,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED | libc::MAP_POPULATE,
                ring_fd,
                IORING_OFF_SQ_RING,
            )
        };
        if sq_ptr == libc::MAP_FAILED {
            unsafe { libc::close(ring_fd) };
            return None;
        }
        let cq_ptr = if (features & IORING_FEAT_SINGLE_MMAP) != 0 {
            sq_ptr
        } else {
            let p = unsafe {
                libc::mmap(
                    std::ptr::null_mut(),
                    cq_sz,
                    libc::PROT_READ | libc::PROT_WRITE,
                    libc::MAP_SHARED | libc::MAP_POPULATE,
                    ring_fd,
                    IORING_OFF_CQ_RING,
                )
            };
            if p == libc::MAP_FAILED {
                unsafe {
                    libc::munmap(sq_ptr, sq_sz);
                    libc::close(ring_fd);
                }
                return None;
            }
            p
        };
        let sqes_sz = sq_entries * 64;
        let sqes = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                sqes_sz,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED | libc::MAP_POPULATE,
                ring_fd,
                IORING_OFF_SQES,
            )
        };
        if sqes == libc::MAP_FAILED {
            unsafe {
                if cq_ptr != sq_ptr {
                    libc::munmap(cq_ptr, cq_sz);
                }
                libc::munmap(sq_ptr, sq_sz);
                libc::close(ring_fd);
            }
            return None;
        }
        let sq_mask = unsafe { *(sq_ptr.cast::<u8>().add(sq_mask_off) as *const u32) };
        let cq_mask = unsafe { *(cq_ptr.cast::<u8>().add(cq_mask_off) as *const u32) };
        Some(Self {
            ring_fd,
            sq_ptr: sq_ptr.cast(),
            sq_sz,
            cq_ptr: cq_ptr.cast(),
            cq_sz,
            sqes: sqes.cast(),
            sqes_sz,
            sq_tail_off,
            sq_mask,
            sq_array_off,
            cq_head_off,
            cq_tail_off,
            cq_mask,
            cqes_off,
        })
    }

    /// Block via `IORING_OP_POLL_ADD` until `fd` becomes readable (single `io_uring_enter` syscall).
    fn poll_readable(&mut self, fd: i32) -> bool {
        use std::sync::atomic::{AtomicU32, Ordering};
        const IORING_OP_POLL_ADD: u8 = 6;
        const IORING_ENTER_GETEVENTS: u32 = 1;
        unsafe {
            let sq_tail_atom = &*(self.sq_ptr.add(self.sq_tail_off) as *const AtomicU32);
            let tail = sq_tail_atom.load(Ordering::Relaxed);
            let idx = (tail & self.sq_mask) as usize;
            let sqe = &mut *self.sqes.add(idx);
            sqe.fill(0);
            sqe[0] = IORING_OP_POLL_ADD;
            sqe[4..8].copy_from_slice(&fd.to_ne_bytes());
            sqe[28..32].copy_from_slice(&(libc::POLLIN as u32).to_ne_bytes());
            sqe[32..40].copy_from_slice(&1u64.to_ne_bytes());
            *(self.sq_ptr.add(self.sq_array_off) as *mut u32).add(idx) = idx as u32;
            sq_tail_atom.store(tail.wrapping_add(1), Ordering::Release);

            let ret = libc::syscall(
                libc::SYS_io_uring_enter,
                self.ring_fd,
                1u32,
                1u32,
                IORING_ENTER_GETEVENTS,
                std::ptr::null::<libc::c_void>(),
                0usize,
            );
            if ret < 0 {
                return false;
            }
            let cq_head_atom = &*(self.cq_ptr.add(self.cq_head_off) as *const AtomicU32);
            let cq_tail_atom = &*(self.cq_ptr.add(self.cq_tail_off) as *const AtomicU32);
            let mut head = cq_head_atom.load(Ordering::Relaxed);
            let ctail = cq_tail_atom.load(Ordering::Acquire);
            let mut ok = false;
            while head != ctail {
                let cqe_ptr = self.cq_ptr.add(self.cqes_off + ((head & self.cq_mask) as usize) * 16);
                let res = *(cqe_ptr.add(8) as *const i32);
                if res > 0 {
                    ok = true;
                }
                head = head.wrapping_add(1);
            }
            cq_head_atom.store(head, Ordering::Release);
            ok
        }
    }
}

#[cfg(unix)]
struct ShmRingTransport {
    region: ShmRegion,
    doorbell: Option<tokio::net::UnixStream>,
    rx_event_fd: Option<i32>,
    tx_event_fd: Option<i32>,
}

#[cfg(unix)]
impl Drop for ShmRingTransport {
    fn drop(&mut self) {
        if let Some(fd) = self.rx_event_fd.take() {
            unsafe { libc::close(fd) };
        }
        if let Some(fd) = self.tx_event_fd.take() {
            unsafe { libc::close(fd) };
        }
    }
}

#[cfg(unix)]
impl ShmRingTransport {
    async fn connect(path: &str) -> Result<Self, String> {
        let region = ShmRegion::open_or_create(path, false)?;
        let bell_path = format!("{path}.bell");
        let doorbell = tokio::net::UnixStream::connect(&bell_path).await.ok();
        Ok(Self {
            region,
            doorbell,
            rx_event_fd: None,
            tx_event_fd: None,
        })
    }

    fn from_fds(shm_fd: i32, rx_event_fd: Option<i32>, tx_event_fd: Option<i32>) -> Result<Self, String> {
        let region = ShmRegion::from_raw_fd(shm_fd)?;
        if let Some(fd) = rx_event_fd {
            unsafe {
                let fl = libc::fcntl(fd, libc::F_GETFL, 0);
                if fl >= 0 {
                    libc::fcntl(fd, libc::F_SETFL, fl | libc::O_NONBLOCK);
                }
            }
        }
        Ok(Self {
            region,
            doorbell: None,
            rx_event_fd,
            tx_event_fd,
        })
    }

    async fn send_frame(&mut self, frame: Message) -> Result<usize, Error> {
        use std::sync::atomic::Ordering;
        let (kind, bytes): (u8, &[u8]) = match &frame {
            Message::Text(t) => (TP3_UNIX_FRAME_TEXT, t.as_bytes()),
            Message::Binary(b) => (TP3_UNIX_FRAME_BINARY, b),
            Message::Close(_) => {
                self.region.atomic_u32(76).store(1, Ordering::Release);
                if let Some(fd) = self.tx_event_fd {
                    let one = 1u64;
                    unsafe { libc::write(fd, (&one as *const u64).cast(), 8) };
                }
                return Ok(0);
            }
            _ => return Ok(0),
        };
        loop {
            if self.region.atomic_u32(76).load(Ordering::Acquire) != 0 {
                return Err(wire_error("SHM peer closed"));
            }
            if shm_ring_write(
                self.region.c2s_data_mut(),
                self.region.atomic_u32(64),
                self.region.atomic_u32(68),
                kind,
                bytes,
            ) {
                if self.region.atomic_u32(72).swap(0, Ordering::AcqRel) != 0 {
                    if let Some(fd) = self.tx_event_fd {
                        let one = 1u64;
                        unsafe { libc::write(fd, (&one as *const u64).cast(), 8) };
                    } else if let Some(bell) = self.doorbell.as_mut() {
                        let _ = bell.try_write(&[1u8]);
                    }
                }
                return Ok(5 + bytes.len());
            }
            tokio::time::sleep(std::time::Duration::from_micros(50)).await;
        }
    }

    async fn next_frame(&mut self) -> Option<Result<Message, Error>> {
        use std::sync::atomic::Ordering;
        let mut spins = 0u32;
        loop {
            if let Some(res) = shm_ring_read(
                self.region.s2c_data(),
                self.region.atomic_u32(12),
                self.region.atomic_u32(16),
            ) {
                return match res {
                    Ok((TP3_UNIX_FRAME_TEXT, payload)) => match String::from_utf8(payload) {
                        Ok(s) => Some(Ok(Message::Text(s.into()))),
                        Err(_) => Some(Err(wire_error("Invalid UTF-8 in SHM text frame"))),
                    },
                    Ok((TP3_UNIX_FRAME_BINARY | TP3_UNIX_FRAME_RAW_BIN, payload)) => {
                        Some(Ok(Message::Binary(payload.into())))
                    }
                    Ok((TP3_UNIX_FRAME_CLOSE, _)) => Some(Ok(Message::Close(None))),
                    Ok(_) => Some(Err(wire_error("Unknown SHM frame kind"))),
                    Err(e) => Some(Err(wire_error(e))),
                };
            }
            if self.region.atomic_u32(76).load(Ordering::Acquire) != 0 {
                return None;
            }
            if spins < 16 {
                spins += 1;
                tokio::task::yield_now().await;
            } else if let Some(rx_fd) = self.rx_event_fd {
                self.region.atomic_u32(20).store(1, Ordering::Release);
                if self.region.atomic_u32(12).load(Ordering::Acquire)
                    != self.region.atomic_u32(16).load(Ordering::Relaxed)
                {
                    self.region.atomic_u32(20).store(0, Ordering::Relaxed);
                    continue;
                }
                // Zero-poll Linux io_uring (with portable poll() fallback) via spawn_blocking
                let _ = tokio::task::spawn_blocking(move || {
                    #[cfg(target_os = "linux")]
                    if let Some(mut uring) = IoUringPoll::new() {
                        let _ = uring.poll_readable(rx_fd);
                        let mut val = 0u64;
                        unsafe { while libc::read(rx_fd, (&mut val as *mut u64).cast(), 8) > 0 {} }
                        return;
                    }
                    let mut pfd = libc::pollfd {
                        fd: rx_fd,
                        events: libc::POLLIN,
                        revents: 0,
                    };
                    unsafe {
                        let _ = libc::poll(&mut pfd, 1, 50);
                        let mut val = 0u64;
                        while libc::read(rx_fd, (&mut val as *mut u64).cast(), 8) > 0 {}
                    }
                })
                .await;
                self.region.atomic_u32(20).store(0, Ordering::Relaxed);
                spins = 0;
            } else if let Some(bell) = self.doorbell.as_mut() {
                self.region.atomic_u32(20).store(1, Ordering::Release);
                // Re-check after arming doorbell to prevent lost wakeup
                if self.region.atomic_u32(12).load(Ordering::Acquire)
                    != self.region.atomic_u32(16).load(Ordering::Relaxed)
                {
                    self.region.atomic_u32(20).store(0, Ordering::Relaxed);
                    continue;
                }
                if bell.readable().await.is_ok() {
                    let mut drain = [0u8; 64];
                    let _ = bell.try_read(&mut drain);
                }
                self.region.atomic_u32(20).store(0, Ordering::Relaxed);
                spins = 0;
            } else {
                tokio::time::sleep(std::time::Duration::from_micros(100)).await;
            }
        }
    }
}

#[cfg(unix)]
fn recv_scm_rights_fds(sock_fd: i32) -> Option<Vec<i32>> {
    let mut tag = 0u8;
    let mut iov = libc::iovec {
        iov_base: (&mut tag as *mut u8).cast(),
        iov_len: 1,
    };
    let mut cbuf = [0u8; 64];
    let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
    msg.msg_iov = &mut iov;
    msg.msg_iovlen = 1;
    msg.msg_control = cbuf.as_mut_ptr().cast();
    msg.msg_controllen = cbuf.len() as _;

    #[cfg(any(target_os = "linux", target_os = "android"))]
    let flags = libc::MSG_CMSG_CLOEXEC;
    // Apple systems have no such flag: each descriptor is marked below.
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    let flags = 0;
    let n = unsafe { libc::recvmsg(sock_fd, &mut msg, flags) };
    if n <= 0 {
        return None;
    }
    let mut out = Vec::new();
    unsafe {
        let mut cmsg = libc::CMSG_FIRSTHDR(&msg);
        while !cmsg.is_null() {
            if (*cmsg).cmsg_level == libc::SOL_SOCKET && (*cmsg).cmsg_type == libc::SCM_RIGHTS {
                let data_len = (*cmsg).cmsg_len as usize - libc::CMSG_LEN(0) as usize;
                let count = (data_len / std::mem::size_of::<i32>()).min(4);
                let ptr = libc::CMSG_DATA(cmsg) as *const i32;
                for i in 0..count {
                    let fd = std::ptr::read_unaligned(ptr.add(i));
                    #[cfg(not(any(target_os = "linux", target_os = "android")))]
                    libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
                    out.push(fd);
                }
                break;
            }
            cmsg = libc::CMSG_NXTHDR(&msg, cmsg);
        }
    }
    if out.is_empty() { None } else { Some(out) }
}

#[cfg(unix)]
fn auto_discover_local_unix_socket(input: &str) -> Option<String> {
    if std::env::var("TPUI_PREFER_UNIX_TP3").ok().as_deref() == Some("0") {
        return None;
    }
    let trimmed = input.trim();
    let is_local_ws = trimmed.starts_with("ws://127.0.0.1:")
        || trimmed.starts_with("ws://localhost:")
        || trimmed.starts_with("ws://[::1]:");
    if !is_local_ws {
        return None;
    }
    if let Ok(explicit) = std::env::var("PASEO_TP3_UNIX_SOCKET") {
        let p = explicit.trim();
        if !p.is_empty() && std::path::Path::new(p).exists() {
            return Some(p.to_owned());
        }
    }
    let home = std::env::var("PASEO_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| std::env::var("HOME").ok().map(|h| format!("{h}/.paseo")))?;
    let sock = format!("{home}/tp3.sock");
    std::path::Path::new(&sock).exists().then_some(sock)
}

#[cfg(unix)]
struct UnixTransport {
    stream: tokio::net::UnixStream,
    rx_buf: Vec<u8>,
}

#[cfg(unix)]
impl UnixTransport {
    async fn connect(path: &str) -> Result<Self, String> {
        let stream = tokio::net::UnixStream::connect(path)
            .await
            .map_err(|e| format!("Unix TP3 connect failed ({path}): {e}"))?;
        Ok(Self {
            stream,
            rx_buf: Vec::with_capacity(8192),
        })
    }

    async fn write_all(&mut self, mut bytes: &[u8]) -> Result<(), Error> {
        while !bytes.is_empty() {
            self.stream.writable().await.map_err(Error::Io)?;
            match self.stream.try_write(bytes) {
                Ok(0) => {
                    return Err(Error::Io(std::io::Error::new(
                        std::io::ErrorKind::WriteZero,
                        "Unix TP3 write zero",
                    )));
                }
                Ok(n) => bytes = &bytes[n..],
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
                Err(e) => return Err(Error::Io(e)),
            }
        }
        Ok(())
    }

    async fn send_frame(&mut self, frame: Message) -> Result<usize, Error> {
        match frame {
            Message::Text(text) => {
                let b = text.as_bytes();
                let mut hdr = [0u8; 5];
                hdr[0] = TP3_UNIX_FRAME_TEXT;
                hdr[1..5].copy_from_slice(&(b.len() as u32).to_le_bytes());
                self.write_all(&hdr).await?;
                self.write_all(b).await?;
                Ok(5 + b.len())
            }
            Message::Binary(bytes) => {
                let mut hdr = [0u8; 5];
                hdr[0] = TP3_UNIX_FRAME_BINARY;
                hdr[1..5].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
                self.write_all(&hdr).await?;
                self.write_all(&bytes).await?;
                Ok(5 + bytes.len())
            }
            Message::Close(_) => {
                let hdr = [TP3_UNIX_FRAME_CLOSE, 0, 0, 0, 0];
                let _ = self.write_all(&hdr).await;
                Ok(0)
            }
            _ => Ok(0),
        }
    }

    async fn next_frame(&mut self) -> Option<Result<Message, Error>> {
        loop {
            if self.rx_buf.len() >= 5 {
                let kind = self.rx_buf[0];
                let len = u32::from_le_bytes([
                    self.rx_buf[1],
                    self.rx_buf[2],
                    self.rx_buf[3],
                    self.rx_buf[4],
                ]) as usize;
                if len > TP3_UNIX_MAX_FRAME_BYTES {
                    return Some(Err(wire_error("Unix TP3 frame exceeds limit")));
                }
                if self.rx_buf.len() >= 5 + len {
                    let payload = self.rx_buf[5..5 + len].to_vec();
                    self.rx_buf.drain(..5 + len);
                    return match kind {
                        TP3_UNIX_FRAME_TEXT => match String::from_utf8(payload) {
                            Ok(s) => Some(Ok(Message::Text(s.into()))),
                            Err(_) => Some(Err(wire_error("Invalid UTF-8 in Unix TP3 text frame"))),
                        },
                        TP3_UNIX_FRAME_BINARY | TP3_UNIX_FRAME_RAW_BIN => {
                            Some(Ok(Message::Binary(payload.into())))
                        }
                        TP3_UNIX_FRAME_CLOSE => Some(Ok(Message::Close(None))),
                        _ => Some(Err(wire_error("Unknown Unix TP3 frame kind"))),
                    };
                }
            }
            if let Err(e) = self.stream.readable().await {
                return Some(Err(Error::Io(e)));
            }
            let mut tmp = [0u8; 8192];
            match self.stream.try_read(&mut tmp) {
                Ok(0) => return None,
                Ok(n) => self.rx_buf.extend_from_slice(&tmp[..n]),
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
                Err(e) => return Some(Err(Error::Io(e))),
            }
        }
    }
}

enum Transport {
    Ws(relay::Socket),
    #[cfg(unix)]
    Unix(UnixTransport),
    #[cfg(unix)]
    Shm(ShmRingTransport),
}

pub struct DaemonSocket {
    transport: Transport,
    channel: Option<relay::Channel>,
    tp: Option<TurbopaseoClientSession>,
}

impl DaemonSocket {
    pub async fn connect(
        input: &str,
        password: Option<&str>,
    ) -> Result<(Self, Option<String>), String> {
        #[cfg(unix)]
        if let Some(shm_path) = input.strip_prefix("tp3+shm://") {
            let shm = ShmRingTransport::connect(shm_path).await?;
            let password = password.filter(|pw| !pw.is_empty()).map(str::to_owned);
            wire_telemetry_reset();
            wire_telemetry_set_transport(TP_TRANSPORT_SHM);
            return Ok((
                Self {
                    transport: Transport::Shm(shm),
                    channel: None,
                    tp: None,
                },
                password,
            ));
        }

        #[cfg(unix)]
        if let Some(sock_path) = input
            .strip_prefix("tp3+unix://")
            .or_else(|| input.strip_prefix("unix://"))
        {
            let unix = UnixTransport::connect(sock_path).await?;
            let password = password.filter(|pw| !pw.is_empty()).map(str::to_owned);
            wire_telemetry_reset();
            wire_telemetry_set_transport(TP_TRANSPORT_UNIX);
            return Ok((
                Self {
                    transport: Transport::Unix(unix),
                    channel: None,
                    tp: None,
                },
                password,
            ));
        }

        #[cfg(unix)]
        if let Some(sock_path) = auto_discover_local_unix_socket(input)
            && let Ok(unix) = UnixTransport::connect(&sock_path).await
        {
            let password = password.filter(|pw| !pw.is_empty()).map(str::to_owned);
            wire_telemetry_reset();
            wire_telemetry_set_transport(TP_TRANSPORT_UNIX);
            return Ok((
                Self {
                    transport: Transport::Unix(unix),
                    channel: None,
                    tp: None,
                },
                password,
            ));
        }

        let connection = Connection::parse(input)?;
        let max = if connection.relay.is_some() {
            relay::MAX_MESSAGE
        } else {
            128 * 1024 * 1024
        };
        let config = WebSocketConfig::default()
            .max_message_size(Some(max))
            .max_frame_size(Some(max));
        let mut socket = connection.open_socket(Some(config), true).await?;
        let (channel, link_password) = match connection.relay {
            Some(relay) => (
                Some(relay::Channel::open(&mut socket, &relay.key).await?),
                relay.password,
            ),
            None => (None, None),
        };
        let password = password
            .filter(|pw| !pw.is_empty())
            .map(str::to_owned)
            .or(link_password);
        wire_telemetry_reset();
        wire_telemetry_set_transport(TP_TRANSPORT_WS);
        Ok((
            Self {
                transport: Transport::Ws(socket),
                channel,
                tp: None,
            },
            password,
        ))
    }

    pub fn is_unix_tp3(&self) -> bool {
        #[cfg(unix)]
        {
            matches!(self.transport, Transport::Unix(_))
        }
        #[cfg(not(unix))]
        {
            false
        }
    }

    /// Upgrade an active local Unix TP3 socket into an anonymous `memfd` + `eventfd` SHM ring
    /// passed over `SCM_RIGHTS` by the daemon (`server_info.tp3Shm.fdPass == true`).
    pub async fn upgrade_to_shm_fd(&mut self) -> bool {
        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            let Transport::Unix(unix) = &mut self.transport else {
                return false;
            };
            let wait = tokio::time::timeout(
                std::time::Duration::from_millis(500),
                unix.stream.readable(),
            )
            .await;
            if wait.is_err() {
                return false;
            }
            let Some(fds) = recv_scm_rights_fds(unix.stream.as_raw_fd()) else {
                return false;
            };
            let shm_fd = fds[0];
            let rx_bell = fds.get(1).copied();
            let tx_bell = fds.get(2).copied();
            match ShmRingTransport::from_fds(shm_fd, rx_bell, tx_bell) {
                Ok(shm) => {
                    self.transport = Transport::Shm(shm);
                    wire_telemetry_set_transport(TP_TRANSPORT_SHM);
                    true
                }
                Err(err) => {
                    log::debug!("TP3 memfd SHM upgrade failed: {err}");
                    if let Some(fd) = rx_bell {
                        unsafe { libc::close(fd) };
                    }
                    if let Some(fd) = tx_bell {
                        unsafe { libc::close(fd) };
                    }
                    false
                }
            }
        }
        #[cfg(not(unix))]
        {
            false
        }
    }

    /// Upgrade an active local Unix TP3 socket into a lock-free SPSC shared-memory ring
    /// announced by the daemon in `server_info.tp3Shm.path`. Falls back to Unix on failure.
    pub async fn upgrade_to_shm(&mut self, shm_path: &str) -> bool {
        #[cfg(unix)]
        {
            if !matches!(self.transport, Transport::Unix(_)) {
                return false;
            }
            match ShmRingTransport::connect(shm_path).await {
                Ok(shm) => {
                    self.transport = Transport::Shm(shm);
                    wire_telemetry_set_transport(TP_TRANSPORT_SHM);
                    true
                }
                Err(err) => {
                    log::debug!("TP3 SHM upgrade unavailable ({shm_path}): {err}");
                    false
                }
            }
        }
        #[cfg(not(unix))]
        {
            let _ = shm_path;
            false
        }
    }

    pub fn enable_turbopaseo(&mut self, version: u8) {
        if version > 0 && self.tp.is_none() {
            let session = TurbopaseoClientSession::with_version(version);
            let actual = session.version();
            self.tp = Some(session);
            wire_telemetry_set_version(actual);
        }
    }

    pub fn is_turbopaseo(&self) -> bool {
        self.tp.is_some()
    }

    pub fn tp_mut(&mut self) -> Option<&mut TurbopaseoClientSession> {
        self.tp.as_mut()
    }

    #[allow(dead_code)]
    pub fn decode_tp_frame(
        &mut self,
        frame: &[u8],
        out: &mut Vec<TpInboundMessage>,
    ) -> Result<(), &'static str> {
        let Some(tp) = self.tp.as_mut() else {
            return Err("turbopaseo not enabled");
        };
        let before = out.len();
        let t0 = Instant::now();
        let res = tp.decode_frame(frame, out);
        if res.is_ok() {
            let count = out.len().saturating_sub(before);
            wire_telemetry_record_decode(count, t0.elapsed().as_nanos() as u64);
        }
        res
    }

    /// Zero-copy streaming decode visitor for inbound TP1/TP3 frames.
    pub fn decode_tp_frame_ref(
        &mut self,
        frame: &[u8],
        mut on_msg: impl FnMut(TpInboundRef<'_>),
    ) -> Result<(), &'static str> {
        let Some(tp) = self.tp.as_mut() else {
            return Err("turbopaseo not enabled");
        };
        let mut count = 0usize;
        let t0 = Instant::now();
        let res = tp.decode_frame_ref(frame, |msg| {
            count += 1;
            on_msg(msg);
        });
        if res.is_ok() {
            wire_telemetry_record_decode(count, t0.elapsed().as_nanos() as u64);
        }
        res
    }

    pub async fn send_json(&mut self, text: String) -> Result<(), Error> {
        if let Some(tp) = self.tp.as_mut()
            && let Some(bytes) = tp.encode_json_request(&text)
        {
            return self.send(Message::Binary(bytes.into())).await;
        }
        self.send(Message::Text(text.into())).await
    }

    pub async fn send_json_batch(&mut self, messages: &[String]) -> Result<(), Error> {
        if messages.is_empty() {
            return Ok(());
        }
        if let Some(tp) = self.tp.as_mut()
            && let Some(bytes) = tp.encode_json_batch(messages)
        {
            return self.send(Message::Binary(bytes.into())).await;
        }
        for msg in messages {
            self.send(Message::Text(msg.clone().into())).await?;
        }
        Ok(())
    }

    /// Send typed outbound C2S operations directly as one TP1/TP3 binary frame without
    /// intermediate JSON serialization, falling back to legacy JSON text frames when non-TP.
    pub async fn send_ops_batch(&mut self, ops: &[TpC2sOp]) -> Result<(), Error> {
        if ops.is_empty() {
            return Ok(());
        }
        if let Some(tp) = self.tp.as_mut()
            && let Some(bytes) = tp.encode_ops_batch(ops)
        {
            return self.send(Message::Binary(bytes.into())).await;
        }
        for op in ops {
            self.send(Message::Text(op.to_legacy_json().into())).await?;
        }
        Ok(())
    }

    pub async fn send(&mut self, frame: Message) -> Result<(), Error> {
        let frame = match (&mut self.channel, frame) {
            (Some(channel), Message::Text(text)) => {
                channel.send(text.to_string()).map_err(wire_error)?
            }
            (Some(channel), Message::Binary(bytes)) => {
                channel.send_binary(&bytes).map_err(wire_error)?
            }
            (_, frame) => frame,
        };
        let wire_len = match &frame {
            Message::Text(t) => t.len(),
            Message::Binary(b) => b.len(),
            _ => 0,
        };
        if wire_len > 0 {
            wire_telemetry_record_tx(wire_len);
        }
        match &mut self.transport {
            Transport::Ws(socket) => socket.send(frame).await,
            #[cfg(unix)]
            Transport::Unix(unix) => {
                unix.send_frame(frame).await?;
                Ok(())
            }
            #[cfg(unix)]
            Transport::Shm(shm) => {
                shm.send_frame(frame).await?;
                Ok(())
            }
        }
    }

    pub async fn next(&mut self) -> Option<Result<Message, Error>> {
        loop {
            let next_res = match &mut self.transport {
                Transport::Ws(socket) => socket.next().await?,
                #[cfg(unix)]
                Transport::Unix(unix) => unix.next_frame().await?,
                #[cfg(unix)]
                Transport::Shm(shm) => shm.next_frame().await?,
            };
            let frame = match next_res {
                Ok(frame) => frame,
                Err(error) => return Some(Err(error)),
            };
            let wire_len = match &frame {
                Message::Text(t) => t.len(),
                Message::Binary(b) => b.len(),
                _ => 0,
            };
            if wire_len > 0 {
                wire_telemetry_record_rx(wire_len);
            }
            let Some(channel) = &mut self.channel else {
                return Some(Ok(frame));
            };
            match channel.receive(frame) {
                Ok(Some(frame)) => return Some(Ok(frame)),
                Ok(None) => continue,
                Err(reason) => return Some(Err(wire_error(reason))),
            }
        }
    }

    pub async fn close(&mut self) -> Result<(), Error> {
        match &mut self.transport {
            Transport::Ws(socket) => socket.close(None).await,
            #[cfg(unix)]
            Transport::Unix(unix) => {
                let _ = unix.send_frame(Message::Close(None)).await;
                Ok(())
            }
            #[cfg(unix)]
            Transport::Shm(shm) => {
                let _ = shm.send_frame(Message::Close(None)).await;
                Ok(())
            }
        }
    }
}

fn wire_error(reason: &'static str) -> Error {
    Error::Io(std::io::Error::other(reason))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn shm_spsc_ring_roundtrips_and_wraps_cleanly() {
        let path = format!("/tmp/tp3-shm-unit-{}.shm", std::process::id());
        let _ = std::fs::remove_file(&path);
        let srv = ShmRegion::open_or_create(&path, true).unwrap();
        let cli = ShmRegion::open_or_create(&path, false).unwrap();

        // Write and read >1.5 MiB across the 1 MiB circular ring to verify wrap-around
        let chunk = vec![0xABu8; 4096];
        for i in 0..400u32 {
            assert!(shm_ring_write(
                srv.s2c_data_mut(),
                srv.atomic_u32(12),
                srv.atomic_u32(16),
                TP3_UNIX_FRAME_BINARY,
                &chunk,
            ));
            let (kind, got) = shm_ring_read(
                cli.s2c_data(),
                cli.atomic_u32(12),
                cli.atomic_u32(16),
            )
            .unwrap()
            .unwrap();
            assert_eq!(kind, TP3_UNIX_FRAME_BINARY);
            assert_eq!(got.len(), chunk.len(), "iter {i}");
            assert_eq!(got[0], 0xAB);
            assert_eq!(got[4095], 0xAB);
        }

        // Also test C2S direction
        assert!(shm_ring_write(
            cli.c2s_data_mut(),
            cli.atomic_u32(64),
            cli.atomic_u32(68),
            TP3_UNIX_FRAME_TEXT,
            b"{\"type\":\"hello\"}",
        ));
        let (kind, got) = shm_ring_read(
            srv.c2s_data(),
            srv.atomic_u32(64),
            srv.atomic_u32(68),
        )
        .unwrap()
        .unwrap();
        assert_eq!(kind, TP3_UNIX_FRAME_TEXT);
        assert_eq!(got, b"{\"type\":\"hello\"}");

        drop(cli);
        drop(srv);
        let _ = std::fs::remove_file(&path);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn io_uring_eventfd_poll_wakes_immediately() {
        let Some(mut uring) = IoUringPoll::new() else {
            return; // Kernel/sandbox disallows io_uring_setup
        };
        let efd = unsafe { libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC) };
        assert!(efd >= 0);
        let one = 1u64;
        let written = unsafe { libc::write(efd, (&one as *const u64).cast(), 8) };
        assert_eq!(written, 8);
        assert!(uring.poll_readable(efd));
        let mut val = 0u64;
        let read_n = unsafe { libc::read(efd, (&mut val as *mut u64).cast(), 8) };
        assert_eq!(read_n, 8);
        assert_eq!(val, 1);
        unsafe { libc::close(efd) };
    }
}
