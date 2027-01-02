//! Pure-Rust native Linux dark installer GUI using direct Wayland and X11 wire protocols.
//!
//! Zero dynamic GUI/windowing library dependencies:
//! - Wayland: `wayland-client` pure-Rust Unix socket backend + `xdg_shell` + `xdg_decoration` + `wl_shm`
//! - X11: `x11rb` pure-Rust `RustConnection` + `PutImage` + `_NET_WM_*` + `CLIPBOARD` selection
//! - Rendering: `tiny-skia` + `ab_glyph` with embedded OFL fonts (`gui_renderer.rs`)
//! - Automatic seamless fallback to `run_headless` when no display is available or connection fails.

use super::{
    Args, InstallConfig, InstallOutcome, ProgressEvent,
    fs_ops::env_non_empty,
    gui_renderer::{ControlId, CursorKind, GuiState, LOGICAL_W, Renderer, View, render_app_icon_argb},
    launch_ui, run_install_with_options,
};
use std::{
    io::Write,
    os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Instant,
};
use tiny_skia::Pixmap;

pub fn has_display_env() -> bool {
    env_non_empty("WAYLAND_DISPLAY").is_some() || env_non_empty("DISPLAY").is_some()
}

pub fn run_gui(args: &Args) -> i32 {
    if !has_display_env() {
        return super::run_headless(args);
    }
    if env_non_empty("WAYLAND_DISPLAY").is_some()
        && let Ok(code) = wayland::run(args)
    {
        return code;
    }
    if env_non_empty("DISPLAY").is_some()
        && let Ok(code) = x11::run(args)
    {
        return code;
    }
    super::run_headless(args)
}

/// Live X11 window open/paint/close smoke test for CI under `Xvfb`.
pub fn x11_smoke_test() -> Result<(), String> {
    x11::smoke_test()
}

#[derive(Clone, Copy, Debug)]
enum KeyAction {
    Tab { shift: bool },
    Enter,
    Space,
    Escape,
    Backspace,
    Delete,
    Left,
    Right,
    Home,
    End,
    ClearLine,
    Copy,
    Char(char),
}

struct SharedWorkerState {
    events: Vec<ProgressEvent>,
    finished: Option<Result<InstallOutcome, (String, Option<String>, bool)>>,
}

struct WakeupPipe {
    read_fd: OwnedFd,
    write_fd: Arc<OwnedFd>,
}

impl WakeupPipe {
    fn new() -> Result<Self, String> {
        let mut fds = [0i32; 2];
        let rc = unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_NONBLOCK | libc::O_CLOEXEC) };
        if rc != 0 {
            return Err("pipe2 failed".into());
        }
        unsafe {
            Ok(Self {
                read_fd: OwnedFd::from_raw_fd(fds[0]),
                write_fd: Arc::new(OwnedFd::from_raw_fd(fds[1])),
            })
        }
    }

    fn read_raw(&self) -> RawFd {
        self.read_fd.as_raw_fd()
    }

    fn waker(&self) -> Arc<OwnedFd> {
        Arc::clone(&self.write_fd)
    }

    fn drain(&self) {
        let mut buf = [0u8; 64];
        loop {
            let n = unsafe {
                libc::read(
                    self.read_fd.as_raw_fd(),
                    buf.as_mut_ptr().cast(),
                    buf.len(),
                )
            };
            if n <= 0 {
                break;
            }
        }
    }
}

fn wake_fd(fd: &OwnedFd) {
    let byte = [1u8; 1];
    let _ = unsafe { libc::write(fd.as_raw_fd(), byte.as_ptr().cast(), 1) };
}

fn copy_via_external_tool(text: &str) -> bool {
    let candidates: &[(&str, &[&str])] = if env_non_empty("WAYLAND_DISPLAY").is_some() {
        &[
            ("wl-copy", &[]),
            ("xclip", &["-selection", "clipboard"]),
            ("xsel", &["--clipboard", "--input"]),
        ]
    } else {
        &[
            ("xclip", &["-selection", "clipboard"]),
            ("xsel", &["--clipboard", "--input"]),
            ("wl-copy", &[]),
        ]
    };
    for &(prog, args) in candidates {
        let Ok(mut child) = Command::new(prog)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            continue;
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        if child.wait().is_ok_and(|s| s.success()) {
            return true;
        }
    }
    false
}

fn env_scale_override() -> Option<f32> {
    for name in ["GDK_SCALE", "QT_SCALE_FACTOR"] {
        if let Some(val) = env_non_empty(name)
            && let Ok(parsed) = val.trim().parse::<f32>()
            && parsed.is_finite()
            && parsed >= 1.0
        {
            return Some(parsed.clamp(1.0, 3.0));
        }
    }
    None
}

struct GuiController {
    state: GuiState,
    renderer: Renderer,
    cancelled: Arc<AtomicBool>,
    worker_shared: Arc<Mutex<SharedWorkerState>>,
    wakeup: WakeupPipe,
    should_close: bool,
    dirty: bool,
    pending_clipboard: Option<String>,
}

impl GuiController {
    fn new(args: &Args) -> Result<Self, String> {
        Ok(Self {
            state: GuiState::new(args.clone()),
            renderer: Renderer::new(),
            cancelled: Arc::new(AtomicBool::new(false)),
            worker_shared: Arc::new(Mutex::new(SharedWorkerState {
                events: Vec::new(),
                finished: None,
            })),
            wakeup: WakeupPipe::new()?,
            should_close: false,
            dirty: true,
            pending_clipboard: None,
        })
    }

    fn set_csd_bar(&mut self, enabled: bool) {
        if self.state.csd_bar != enabled {
            self.state.csd_bar = enabled;
            self.state.rebuild_layout();
            self.dirty = true;
        }
    }

    fn start_install(&mut self) {
        if self.state.editing_dir {
            self.state.commit_dir_edit();
        }
        self.state.view = View::Installing;
        self.state.launch_error = None;
        self.state.log_copied = false;
        self.state.log_lines.clear();
        self.state.headline = "Checking latest releases".into();
        self.state.transfer_text.clear();
        self.state.target_progress = 0.03;
        self.state.display_progress = 0.01;
        self.state.steps = [
            super::StepStatus::Pending,
            super::StepStatus::Pending,
            super::StepStatus::Pending,
            super::StepStatus::Pending,
        ];
        self.state.anim_started = Instant::now();
        self.state.cancelling = false;
        self.cancelled = Arc::new(AtomicBool::new(false));
        self.worker_shared = Arc::new(Mutex::new(SharedWorkerState {
            events: Vec::new(),
            finished: None,
        }));
        self.state.focused = Some(ControlId::Cancel);
        self.state.rebuild_layout();
        self.dirty = true;

        let mut args = self.state.args.clone();
        args.dir = Some(self.state.install_dir.clone());
        let config = InstallConfig::from_args(&args);
        let options = self.state.options;
        let cancel = Arc::clone(&self.cancelled);
        let shared = Arc::clone(&self.worker_shared);
        let waker = self.wakeup.waker();

        thread::spawn(move || {
            let shared_ev = Arc::clone(&shared);
            let waker_ev = Arc::clone(&waker);
            let outcome = run_install_with_options(&config, options, &cancel, |event| {
                if let Ok(mut guard) = shared_ev.lock() {
                    guard.events.push(event);
                }
                wake_fd(&waker_ev);
            });
            let result = match outcome {
                Ok(ok) => Ok(ok),
                Err(err) => Err((err.message, err.hint, err.kind == "cancelled")),
            };
            if let Ok(mut guard) = shared.lock() {
                guard.finished = Some(result);
            }
            wake_fd(&waker);
        });
    }

    fn drain_worker(&mut self) {
        self.wakeup.drain();
        let (events, finished) = if let Ok(mut guard) = self.worker_shared.lock() {
            (std::mem::take(&mut guard.events), guard.finished.take())
        } else {
            return;
        };

        if !events.is_empty() {
            for ev in events {
                self.state.apply_progress_event(ev);
            }
            self.dirty = true;
        }

        if let Some(result) = finished {
            match result {
                Ok(outcome) => {
                    self.state.display_progress = 1.0;
                    self.state.target_progress = 1.0;
                    self.state.exit_code = 0;
                    self.state.view = View::Done(outcome);
                    self.state.focused = self.state.default_focus();
                }
                Err((_, _, true)) => {
                    self.state.cancelling = false;
                    self.state.view = View::Welcome;
                    self.state.focused = Some(ControlId::Install);
                }
                Err((message, hint, false)) => {
                    self.state.exit_code = 1;
                    self.state.view = View::Error { message, hint };
                    self.state.focused = Some(ControlId::Retry);
                }
            }
            self.state.rebuild_layout();
            self.dirty = true;
        }
    }

    fn tick(&mut self) {
        if self.state.tick_animation() {
            self.dirty = true;
        }
    }

    fn handle_pointer_move(&mut self, lx: f32, ly: f32) -> CursorKind {
        let hit = self.state.hit_test(lx, ly);
        let new_hover = hit.map(|(id, _)| id);
        if new_hover != self.state.hovered {
            self.state.hovered = new_hover;
            self.dirty = true;
        }
        hit.map_or(CursorKind::Arrow, |(_, cursor)| cursor)
    }

    fn handle_pointer_leave(&mut self) {
        if self.state.hovered.is_some() || self.state.pressed.is_some() {
            self.state.hovered = None;
            self.state.pressed = None;
            self.dirty = true;
        }
    }

    /// Returns `true` if the click started a CSD titlebar drag.
    fn handle_pointer_down(&mut self, lx: f32, ly: f32) -> bool {
        let hit = self.state.hit_test(lx, ly).map(|(id, _)| id);
        if hit.is_none()
            && self
                .state
                .csd_drag_rect()
                .is_some_and(|r| r.contains(lx, ly))
        {
            return true;
        }
        if self.state.editing_dir && hit != Some(ControlId::PathField) && hit != Some(ControlId::EditDir)
        {
            self.state.commit_dir_edit();
        }
        self.state.pressed = hit;
        if let Some(id) = hit
            && id != ControlId::CsdClose
        {
            self.state.focused = Some(id);
        }
        self.dirty = true;
        false
    }

    fn handle_pointer_up(&mut self, lx: f32, ly: f32) {
        let hit = self.state.hit_test(lx, ly).map(|(id, _)| id);
        let pressed = self.state.pressed.take();
        self.dirty = true;
        if let (Some(a), Some(b)) = (pressed, hit)
            && a == b
        {
            self.activate(a);
        }
    }

    fn handle_key(&mut self, key: KeyAction) {
        if self.state.editing_dir {
            match key {
                KeyAction::Enter => {
                    self.state.commit_dir_edit();
                    self.dirty = true;
                }
                KeyAction::Escape => {
                    self.state.cancel_dir_edit();
                    self.dirty = true;
                }
                KeyAction::Tab { shift } => {
                    self.state.commit_dir_edit();
                    self.state.cycle_focus(shift);
                    self.dirty = true;
                }
                KeyAction::Backspace => {
                    self.state.backspace_char();
                    self.dirty = true;
                }
                KeyAction::Delete => {
                    self.state.delete_char();
                    self.dirty = true;
                }
                KeyAction::Left => {
                    self.state.move_cursor_left();
                    self.dirty = true;
                }
                KeyAction::Right => {
                    self.state.move_cursor_right();
                    self.dirty = true;
                }
                KeyAction::Home => {
                    self.state.dir_cursor = 0;
                    self.dirty = true;
                }
                KeyAction::End => {
                    self.state.dir_cursor = self.state.dir_draft.len();
                    self.dirty = true;
                }
                KeyAction::ClearLine => {
                    self.state.clear_dir_draft();
                    self.dirty = true;
                }
                KeyAction::Space => {
                    self.state.insert_char(' ');
                    self.dirty = true;
                }
                KeyAction::Char(ch) => {
                    self.state.insert_char(ch);
                    self.dirty = true;
                }
                KeyAction::Copy => {
                    let text = self.state.dir_draft.clone();
                    self.set_clipboard(text);
                }
            }
            return;
        }

        match key {
            KeyAction::Tab { shift } => {
                self.state.cycle_focus(shift);
                self.dirty = true;
            }
            KeyAction::Enter | KeyAction::Space => {
                if let Some(id) = self.state.focused.or_else(|| self.state.default_focus()) {
                    self.activate(id);
                }
            }
            KeyAction::Escape => match self.state.view {
                View::Welcome | View::Done(_) | View::Error { .. } => {
                    self.should_close = true;
                }
                View::Installing => self.activate(ControlId::Cancel),
            },
            KeyAction::Copy => {
                if matches!(self.state.view, View::Done(_) | View::Error { .. }) {
                    self.activate(ControlId::CopyLog);
                }
            }
            _ => {}
        }
    }

    fn activate(&mut self, id: ControlId) {
        match id {
            ControlId::CsdClose | ControlId::Close => {
                if matches!(self.state.view, View::Installing) {
                    self.cancelled.store(true, Ordering::Relaxed);
                }
                self.should_close = true;
            }
            ControlId::ToggleUi | ControlId::ToggleDaemon | ControlId::ToggleIntegration => {
                self.state.toggle_component(id);
                self.dirty = true;
            }
            ControlId::PathField => {
                if matches!(self.state.view, View::Welcome) && !self.state.editing_dir {
                    self.state.begin_dir_edit();
                    self.dirty = true;
                }
            }
            ControlId::EditDir => {
                if matches!(self.state.view, View::Error { .. }) {
                    self.state.view = View::Welcome;
                    self.state.hovered = None;
                    self.state.begin_dir_edit();
                    self.dirty = true;
                } else if self.state.editing_dir {
                    self.state.commit_dir_edit();
                    self.dirty = true;
                } else {
                    self.state.begin_dir_edit();
                    self.dirty = true;
                }
            }
            ControlId::Install | ControlId::Retry => self.start_install(),
            ControlId::Cancel => {
                if matches!(self.state.view, View::Installing) {
                    self.cancelled.store(true, Ordering::Relaxed);
                    self.state.cancelling = true;
                    self.state.headline = "Cancelling installation".into();
                    self.state.rebuild_layout();
                    self.dirty = true;
                } else {
                    self.should_close = true;
                }
            }
            ControlId::Launch => {
                let View::Done(outcome) = &self.state.view else {
                    return;
                };
                let Some(ui_exe) = &outcome.ui_exe else {
                    return;
                };
                match launch_ui(ui_exe, &outcome.prefix) {
                    Ok(()) => self.should_close = true,
                    Err(err) => {
                        self.state.launch_error =
                            Some(format!("{err}. Select Launch hexu to try again."));
                        self.state.log_copied = false;
                        self.state.rebuild_layout();
                        self.dirty = true;
                    }
                }
            }
            ControlId::CopyLog => {
                let full = self.state.diagnostic_log();
                if !full.is_empty() {
                    self.set_clipboard(full);
                    self.state.log_copied = true;
                    self.state.rebuild_layout();
                    self.dirty = true;
                }
            }
        }
    }

    fn set_clipboard(&mut self, text: String) {
        let _ = copy_via_external_tool(&text);
        self.pending_clipboard = Some(text);
    }

    fn request_close(&mut self) {
        if matches!(self.state.view, View::Installing) {
            self.cancelled.store(true, Ordering::Relaxed);
        }
        self.should_close = true;
    }

    fn render(&self, scale: f32) -> Pixmap {
        self.renderer.render(&self.state, scale)
    }

    fn poll_timeout_ms(&self) -> i32 {
        if matches!(self.state.view, View::Installing) {
            16
        } else {
            250
        }
    }
}

fn poll_two_fds(fd0: RawFd, fd1: RawFd, timeout_ms: i32) {
    let mut pfds = [
        libc::pollfd {
            fd: fd0,
            events: libc::POLLIN,
            revents: 0,
        },
        libc::pollfd {
            fd: fd1,
            events: libc::POLLIN,
            revents: 0,
        },
    ];
    let _ = unsafe { libc::poll(pfds.as_mut_ptr(), 2, timeout_ms) };
}

mod wayland {
    use super::*;
    use std::ffi::CString;
    use std::os::fd::AsFd;
    use wayland_client::{
        Connection, Dispatch, QueueHandle, WEnum,
        protocol::{
            wl_buffer, wl_compositor, wl_keyboard, wl_output, wl_pointer, wl_registry, wl_seat,
            wl_shm, wl_shm_pool, wl_surface,
        },
    };
    use wayland_protocols::xdg::{
        decoration::zv1::client::{
            zxdg_decoration_manager_v1, zxdg_toplevel_decoration_v1,
        },
        shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base},
    };

    const BTN_LEFT: u32 = 0x110;

    struct ShmBuffer {
        _pool: wl_shm_pool::WlShmPool,
        buffer: wl_buffer::WlBuffer,
        ptr: *mut u8,
        len: usize,
        width: u32,
        height: u32,
        busy: bool,
    }

    impl ShmBuffer {
        fn new(
            shm: &wl_shm::WlShm,
            qh: &QueueHandle<WlApp>,
            width: u32,
            height: u32,
            slot: usize,
        ) -> Result<Self, String> {
            let stride = width
                .checked_mul(4)
                .ok_or_else(|| "shm stride overflow".to_owned())?;
            let len = (stride as usize)
                .checked_mul(height as usize)
                .ok_or_else(|| "shm size overflow".to_owned())?;
            let fd = create_shm_fd(len)?;
            let ptr = unsafe {
                libc::mmap(
                    std::ptr::null_mut(),
                    len,
                    libc::PROT_READ | libc::PROT_WRITE,
                    libc::MAP_SHARED,
                    fd.as_raw_fd(),
                    0,
                )
            };
            if ptr == libc::MAP_FAILED {
                return Err("mmap failed for wl_shm buffer".into());
            }
            let pool = shm.create_pool(fd.as_fd(), len as i32, qh, ());
            let buffer = pool.create_buffer(
                0,
                width as i32,
                height as i32,
                stride as i32,
                wl_shm::Format::Argb8888,
                qh,
                slot,
            );
            Ok(Self {
                _pool: pool,
                buffer,
                ptr: ptr.cast(),
                len,
                width,
                height,
                busy: false,
            })
        }

        fn write_pixmap(&mut self, pixmap: &Pixmap) {
            let src = pixmap.data();
            let dst = unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) };
            for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
                // tiny-skia premultiplied RGBA -> Wayland little-endian ARGB8888 (BGRA bytes).
                d[0] = s[2];
                d[1] = s[1];
                d[2] = s[0];
                d[3] = s[3];
            }
        }
    }

    impl Drop for ShmBuffer {
        fn drop(&mut self) {
            unsafe {
                libc::munmap(self.ptr.cast(), self.len);
            }
        }
    }

    fn create_shm_fd(size: usize) -> Result<OwnedFd, String> {
        let name = CString::new("hexu-installer-shm").unwrap();
        let fd = unsafe {
            libc::syscall(
                libc::SYS_memfd_create,
                name.as_ptr(),
                libc::MFD_CLOEXEC as libc::c_uint,
            ) as i32
        };
        let owned = if fd >= 0 {
            unsafe { OwnedFd::from_raw_fd(fd) }
        } else {
            // Fallback for kernels without memfd_create.
            let dir = env_non_empty("XDG_RUNTIME_DIR").unwrap_or_else(|| "/tmp".into());
            let file = tempfile::tempfile_in(dir)
                .or_else(|_| tempfile::tempfile())
                .map_err(|e| format!("failed to allocate shm backing file: {e}"))?;
            OwnedFd::from(file)
        };
        let rc = unsafe { libc::ftruncate(owned.as_raw_fd(), size as libc::off_t) };
        if rc != 0 {
            return Err("ftruncate failed for wl_shm".into());
        }
        Ok(owned)
    }

    struct WlApp {
        ctrl: GuiController,
        compositor: Option<wl_compositor::WlCompositor>,
        shm: Option<wl_shm::WlShm>,
        wm_base: Option<xdg_wm_base::XdgWmBase>,
        deco_mgr: Option<zxdg_decoration_manager_v1::ZxdgDecorationManagerV1>,
        seat: Option<wl_seat::WlSeat>,
        pointer: Option<wl_pointer::WlPointer>,
        keyboard: Option<wl_keyboard::WlKeyboard>,
        surface: Option<wl_surface::WlSurface>,
        xdg_surface: Option<xdg_surface::XdgSurface>,
        toplevel: Option<xdg_toplevel::XdgToplevel>,
        _decoration: Option<zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1>,
        buffers: [Option<ShmBuffer>; 2],
        configured: bool,
        scale: i32,
        pointer_pos: (f32, f32),
        mod_shift: bool,
        mod_ctrl: bool,
    }

    impl WlApp {
        fn paint(&mut self, qh: &QueueHandle<Self>) {
            if !self.configured {
                return;
            }
            let (Some(surface), Some(shm)) = (self.surface.as_ref(), self.shm.as_ref()) else {
                return;
            };
            let scale_f = self.scale.max(1) as f32;
            let pixmap = self.ctrl.render(scale_f);
            let w = pixmap.width();
            let h = pixmap.height();

            let slot_idx = self
                .buffers
                .iter()
                .position(|b| b.as_ref().is_none_or(|buf| !buf.busy))
                .unwrap_or(0);

            let needs_alloc = self.buffers[slot_idx]
                .as_ref()
                .is_none_or(|b| b.width != w || b.height != h);
            if needs_alloc {
                match ShmBuffer::new(shm, qh, w, h, slot_idx) {
                    Ok(buf) => self.buffers[slot_idx] = Some(buf),
                    Err(_) => return,
                }
            }
            let Some(buf) = self.buffers[slot_idx].as_mut() else {
                return;
            };
            buf.write_pixmap(&pixmap);
            buf.busy = true;

            surface.set_buffer_scale(self.scale.max(1));
            surface.attach(Some(&buf.buffer), 0, 0);
            surface.damage_buffer(0, 0, w as i32, h as i32);
            surface.commit();
            self.ctrl.dirty = false;
        }
    }

    impl Dispatch<wl_registry::WlRegistry, ()> for WlApp {
        fn event(
            state: &mut Self,
            registry: &wl_registry::WlRegistry,
            event: wl_registry::Event,
            _: &(),
            _: &Connection,
            qh: &QueueHandle<Self>,
        ) {
            if let wl_registry::Event::Global {
                name,
                interface,
                version,
            } = event
            {
                match interface.as_str() {
                    "wl_compositor" => {
                        state.compositor =
                            Some(registry.bind(name, version.min(4), qh, ()));
                    }
                    "wl_shm" => {
                        state.shm = Some(registry.bind(name, 1, qh, ()));
                    }
                    "xdg_wm_base" => {
                        state.wm_base = Some(registry.bind(name, version.min(2), qh, ()));
                    }
                    "zxdg_decoration_manager_v1" => {
                        state.deco_mgr = Some(registry.bind(name, 1, qh, ()));
                    }
                    "wl_seat" => {
                        if state.seat.is_none() {
                            state.seat = Some(registry.bind(name, version.min(5), qh, ()));
                        }
                    }
                    "wl_output" => {
                        let _output: wl_output::WlOutput =
                            registry.bind(name, version.min(3), qh, ());
                    }
                    _ => {}
                }
            }
        }
    }

    impl Dispatch<wl_compositor::WlCompositor, ()> for WlApp {
        fn event(
            _: &mut Self,
            _: &wl_compositor::WlCompositor,
            _: wl_compositor::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    impl Dispatch<wl_shm::WlShm, ()> for WlApp {
        fn event(
            _: &mut Self,
            _: &wl_shm::WlShm,
            _: wl_shm::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    impl Dispatch<wl_shm_pool::WlShmPool, ()> for WlApp {
        fn event(
            _: &mut Self,
            _: &wl_shm_pool::WlShmPool,
            _: wl_shm_pool::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    impl Dispatch<wl_buffer::WlBuffer, usize> for WlApp {
        fn event(
            state: &mut Self,
            _: &wl_buffer::WlBuffer,
            event: wl_buffer::Event,
            slot: &usize,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if matches!(event, wl_buffer::Event::Release)
                && let Some(Some(buf)) = state.buffers.get_mut(*slot)
            {
                buf.busy = false;
            }
        }
    }

    impl Dispatch<wl_surface::WlSurface, ()> for WlApp {
        fn event(
            _: &mut Self,
            _: &wl_surface::WlSurface,
            _: wl_surface::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    impl Dispatch<wl_output::WlOutput, ()> for WlApp {
        fn event(
            state: &mut Self,
            _: &wl_output::WlOutput,
            event: wl_output::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if let wl_output::Event::Scale { factor } = event
                && env_scale_override().is_none()
            {
                let next = factor.clamp(1, 3);
                if next > state.scale {
                    state.scale = next;
                    state.ctrl.dirty = true;
                }
            }
        }
    }

    impl Dispatch<xdg_wm_base::XdgWmBase, ()> for WlApp {
        fn event(
            _: &mut Self,
            wm_base: &xdg_wm_base::XdgWmBase,
            event: xdg_wm_base::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if let xdg_wm_base::Event::Ping { serial } = event {
                wm_base.pong(serial);
            }
        }
    }

    impl Dispatch<xdg_surface::XdgSurface, ()> for WlApp {
        fn event(
            state: &mut Self,
            xdg_surface: &xdg_surface::XdgSurface,
            event: xdg_surface::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if let xdg_surface::Event::Configure { serial } = event {
                xdg_surface.ack_configure(serial);
                state.configured = true;
                state.ctrl.dirty = true;
            }
        }
    }

    impl Dispatch<xdg_toplevel::XdgToplevel, ()> for WlApp {
        fn event(
            state: &mut Self,
            _: &xdg_toplevel::XdgToplevel,
            event: xdg_toplevel::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if matches!(event, xdg_toplevel::Event::Close) {
                state.ctrl.request_close();
            }
        }
    }

    impl Dispatch<zxdg_decoration_manager_v1::ZxdgDecorationManagerV1, ()> for WlApp {
        fn event(
            _: &mut Self,
            _: &zxdg_decoration_manager_v1::ZxdgDecorationManagerV1,
            _: zxdg_decoration_manager_v1::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    impl Dispatch<zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1, ()> for WlApp {
        fn event(
            state: &mut Self,
            _: &zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1,
            event: zxdg_toplevel_decoration_v1::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if let zxdg_toplevel_decoration_v1::Event::Configure { mode } = event {
                let is_ssd = matches!(
                    mode,
                    WEnum::Value(zxdg_toplevel_decoration_v1::Mode::ServerSide)
                );
                state.ctrl.set_csd_bar(!is_ssd);
                if let Some(toplevel) = state.toplevel.as_ref() {
                    let w = LOGICAL_W as i32;
                    let h = state.ctrl.state.logical_height() as i32;
                    toplevel.set_min_size(w, h);
                    toplevel.set_max_size(w, h);
                }
            }
        }
    }

    impl Dispatch<wl_seat::WlSeat, ()> for WlApp {
        fn event(
            state: &mut Self,
            seat: &wl_seat::WlSeat,
            event: wl_seat::Event,
            _: &(),
            _: &Connection,
            qh: &QueueHandle<Self>,
        ) {
            if let wl_seat::Event::Capabilities {
                capabilities: WEnum::Value(caps),
            } = event
            {
                if caps.contains(wl_seat::Capability::Pointer) && state.pointer.is_none() {
                    state.pointer = Some(seat.get_pointer(qh, ()));
                }
                if caps.contains(wl_seat::Capability::Keyboard) && state.keyboard.is_none() {
                    state.keyboard = Some(seat.get_keyboard(qh, ()));
                }
            }
        }
    }

    impl Dispatch<wl_pointer::WlPointer, ()> for WlApp {
        fn event(
            state: &mut Self,
            _: &wl_pointer::WlPointer,
            event: wl_pointer::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            match event {
                wl_pointer::Event::Enter {
                    surface_x,
                    surface_y,
                    ..
                }
                | wl_pointer::Event::Motion {
                    surface_x,
                    surface_y,
                    ..
                } => {
                    state.pointer_pos = (surface_x as f32, surface_y as f32);
                    let _ = state
                        .ctrl
                        .handle_pointer_move(state.pointer_pos.0, state.pointer_pos.1);
                }
                wl_pointer::Event::Leave { .. } => {
                    state.ctrl.handle_pointer_leave();
                }
                wl_pointer::Event::Button {
                    serial,
                    button,
                    state: WEnum::Value(btn_state),
                    ..
                } if button == BTN_LEFT => {
                    let (x, y) = state.pointer_pos;
                    match btn_state {
                        wl_pointer::ButtonState::Pressed => {
                            if state.ctrl.handle_pointer_down(x, y)
                                && let (Some(toplevel), Some(seat)) =
                                    (state.toplevel.as_ref(), state.seat.as_ref())
                            {
                                toplevel._move(seat, serial);
                            }
                        }
                        wl_pointer::ButtonState::Released => {
                            state.ctrl.handle_pointer_up(x, y);
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }

    impl Dispatch<wl_keyboard::WlKeyboard, ()> for WlApp {
        fn event(
            state: &mut Self,
            _: &wl_keyboard::WlKeyboard,
            event: wl_keyboard::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            match event {
                wl_keyboard::Event::Modifiers { mods_depressed, .. } => {
                    state.mod_shift = (mods_depressed & 0x01) != 0;
                    state.mod_ctrl = (mods_depressed & 0x04) != 0;
                }
                wl_keyboard::Event::Key {
                    key,
                    state: WEnum::Value(wl_keyboard::KeyState::Pressed),
                    ..
                } => {
                    if let Some(action) = evdev_to_action(key, state.mod_shift, state.mod_ctrl) {
                        state.ctrl.handle_key(action);
                    }
                }
                _ => {}
            }
        }
    }

    fn evdev_to_action(code: u32, shift: bool, ctrl: bool) -> Option<KeyAction> {
        if ctrl {
            return match code {
                22 => Some(KeyAction::ClearLine), // Ctrl+U
                46 => Some(KeyAction::Copy),      // Ctrl+C
                _ => None,
            };
        }
        match code {
            1 => Some(KeyAction::Escape),
            14 => Some(KeyAction::Backspace),
            15 => Some(KeyAction::Tab { shift }),
            28 | 96 => Some(KeyAction::Enter),
            57 => Some(KeyAction::Space),
            102 => Some(KeyAction::Home),
            105 => Some(KeyAction::Left),
            106 => Some(KeyAction::Right),
            107 => Some(KeyAction::End),
            111 => Some(KeyAction::Delete),
            _ => evdev_to_ascii(code, shift).map(KeyAction::Char),
        }
    }

    fn evdev_to_ascii(code: u32, shift: bool) -> Option<char> {
        let pair = match code {
            2 => ('1', '!'),
            3 => ('2', '@'),
            4 => ('3', '#'),
            5 => ('4', '$'),
            6 => ('5', '%'),
            7 => ('6', '^'),
            8 => ('7', '&'),
            9 => ('8', '*'),
            10 => ('9', '('),
            11 => ('0', ')'),
            12 => ('-', '_'),
            13 => ('=', '+'),
            16 => ('q', 'Q'),
            17 => ('w', 'W'),
            18 => ('e', 'E'),
            19 => ('r', 'R'),
            20 => ('t', 'T'),
            21 => ('y', 'Y'),
            22 => ('u', 'U'),
            23 => ('i', 'I'),
            24 => ('o', 'O'),
            25 => ('p', 'P'),
            26 => ('[', '{'),
            27 => (']', '}'),
            30 => ('a', 'A'),
            31 => ('s', 'S'),
            32 => ('d', 'D'),
            33 => ('f', 'F'),
            34 => ('g', 'G'),
            35 => ('h', 'H'),
            36 => ('j', 'J'),
            37 => ('k', 'K'),
            38 => ('l', 'L'),
            39 => (';', ':'),
            40 => ('\'', '"'),
            41 => ('`', '~'),
            43 => ('\\', '|'),
            44 => ('z', 'Z'),
            45 => ('x', 'X'),
            46 => ('c', 'C'),
            47 => ('v', 'V'),
            48 => ('b', 'B'),
            49 => ('n', 'N'),
            50 => ('m', 'M'),
            51 => (',', '<'),
            52 => ('.', '>'),
            53 => ('/', '?'),
            _ => return None,
        };
        Some(if shift { pair.1 } else { pair.0 })
    }

    pub fn run(args: &Args) -> Result<i32, String> {
        let conn = Connection::connect_to_env().map_err(|e| format!("wayland connect: {e}"))?;
        let display = conn.display();
        let mut queue = conn.new_event_queue::<WlApp>();
        let qh = queue.handle();

        let initial_scale = env_scale_override().map_or(1, |s| s.round() as i32);
        let mut app = WlApp {
            ctrl: GuiController::new(args)?,
            compositor: None,
            shm: None,
            wm_base: None,
            deco_mgr: None,
            seat: None,
            pointer: None,
            keyboard: None,
            surface: None,
            xdg_surface: None,
            toplevel: None,
            _decoration: None,
            buffers: [None, None],
            configured: false,
            scale: initial_scale,
            pointer_pos: (0.0, 0.0),
            mod_shift: false,
            mod_ctrl: false,
        };

        let _registry = display.get_registry(&qh, ());
        queue
            .roundtrip(&mut app)
            .map_err(|e| format!("wayland roundtrip: {e}"))?;

        let compositor = app
            .compositor
            .clone()
            .ok_or_else(|| "missing wl_compositor".to_owned())?;
        if app.shm.is_none() {
            return Err("missing wl_shm".into());
        }
        let wm_base = app
            .wm_base
            .clone()
            .ok_or_else(|| "missing xdg_wm_base".to_owned())?;

        // Default to CSD if the compositor does not advertise xdg-decoration.
        let has_deco_mgr = app.deco_mgr.is_some();
        app.ctrl.set_csd_bar(!has_deco_mgr);

        let surface = compositor.create_surface(&qh, ());
        let xdg_surface = wm_base.get_xdg_surface(&surface, &qh, ());
        let toplevel = xdg_surface.get_toplevel(&qh, ());
        toplevel.set_title("hexu installer".into());
        toplevel.set_app_id("hexu-installer".into());
        let w = LOGICAL_W as i32;
        let h = app.ctrl.state.logical_height() as i32;
        toplevel.set_min_size(w, h);
        toplevel.set_max_size(w, h);

        if let Some(deco_mgr) = app.deco_mgr.as_ref() {
            let deco = deco_mgr.get_toplevel_decoration(&toplevel, &qh, ());
            deco.set_mode(zxdg_toplevel_decoration_v1::Mode::ServerSide);
            app._decoration = Some(deco);
        }

        surface.commit();
        app.surface = Some(surface);
        app.xdg_surface = Some(xdg_surface);
        app.toplevel = Some(toplevel);

        queue
            .roundtrip(&mut app)
            .map_err(|e| format!("wayland initial configure: {e}"))?;

        while !app.ctrl.should_close {
            app.ctrl.drain_worker();
            app.ctrl.tick();
            if app.ctrl.dirty {
                app.paint(&qh);
            }
            let _ = queue.flush();

            if let Some(guard) = queue.prepare_read() {
                let wl_fd = guard.connection_fd().as_raw_fd();
                let wake_fd = app.ctrl.wakeup.read_raw();
                poll_two_fds(wl_fd, wake_fd, app.ctrl.poll_timeout_ms());
                let _ = guard.read();
            }
            if queue.dispatch_pending(&mut app).is_err() {
                break;
            }
        }

        Ok(app.ctrl.state.exit_code)
    }
}

mod x11 {
    use super::*;
    use x11rb::{
        COPY_DEPTH_FROM_PARENT,
        connection::{Connection as _, RequestConnection as _},
        protocol::{
            Event,
            xproto::{
                AtomEnum, ChangeWindowAttributesAux, ClientMessageData, ClientMessageEvent,
                ConfigureWindowAux, ConnectionExt as _, CreateGCAux, CreateWindowAux, EventMask,
                ImageFormat, KeyButMask, PropMode, SelectionNotifyEvent, WindowClass,
            },
        },
        rust_connection::RustConnection,
        wrapper::ConnectionExt as _,
    };

    const XC_HAND2: u16 = 60;
    const XC_LEFT_PTR: u16 = 68;
    const XC_XTERM: u16 = 152;

    struct Atoms {
        wm_protocols: u32,
        wm_delete_window: u32,
        net_wm_name: u32,
        net_wm_pid: u32,
        net_wm_icon: u32,
        utf8_string: u32,
        gtk_theme_variant: u32,
        clipboard: u32,
        targets: u32,
        text: u32,
    }

    impl Atoms {
        fn intern(conn: &RustConnection) -> Result<Self, String> {
            let intern = |name: &[u8]| -> Result<u32, String> {
                conn.intern_atom(false, name)
                    .map_err(|e| format!("x11 intern atom: {e}"))?
                    .reply()
                    .map(|r| r.atom)
                    .map_err(|e| format!("x11 intern atom reply: {e}"))
            };
            Ok(Self {
                wm_protocols: intern(b"WM_PROTOCOLS")?,
                wm_delete_window: intern(b"WM_DELETE_WINDOW")?,
                net_wm_name: intern(b"_NET_WM_NAME")?,
                net_wm_pid: intern(b"_NET_WM_PID")?,
                net_wm_icon: intern(b"_NET_WM_ICON")?,
                utf8_string: intern(b"UTF8_STRING")?,
                gtk_theme_variant: intern(b"_GTK_THEME_VARIANT")?,
                clipboard: intern(b"CLIPBOARD")?,
                targets: intern(b"TARGETS")?,
                text: intern(b"TEXT")?,
            })
        }
    }

    struct KeyMap {
        min_keycode: u8,
        keysyms_per_keycode: usize,
        keysyms: Vec<u32>,
    }

    impl KeyMap {
        fn load(conn: &RustConnection) -> Self {
            let setup = conn.setup();
            let min = setup.min_keycode;
            let count = setup.max_keycode.saturating_sub(min).saturating_add(1);
            if let Ok(cookie) = conn.get_keyboard_mapping(min, count)
                && let Ok(reply) = cookie.reply()
            {
                return Self {
                    min_keycode: min,
                    keysyms_per_keycode: reply.keysyms_per_keycode as usize,
                    keysyms: reply.keysyms,
                };
            }
            Self {
                min_keycode: min,
                keysyms_per_keycode: 0,
                keysyms: Vec::new(),
            }
        }

        fn lookup(&self, keycode: u8, shift: bool) -> u32 {
            if self.keysyms_per_keycode == 0 || keycode < self.min_keycode {
                return 0;
            }
            let base = (keycode - self.min_keycode) as usize * self.keysyms_per_keycode;
            let unshifted = self.keysyms.get(base).copied().unwrap_or(0);
            if !shift {
                return unshifted;
            }
            let shifted = if self.keysyms_per_keycode >= 2 {
                self.keysyms.get(base + 1).copied().unwrap_or(0)
            } else {
                0
            };
            if shifted != 0 {
                shifted
            } else if (0x61..=0x7A).contains(&unshifted) {
                unshifted - 0x20
            } else {
                unshifted
            }
        }
    }

    fn keysym_to_action(sym: u32, shift: bool, ctrl: bool) -> Option<KeyAction> {
        if ctrl {
            return match sym {
                0x0075 | 0x0055 => Some(KeyAction::ClearLine), // u / U
                0x0063 | 0x0043 => Some(KeyAction::Copy),      // c / C
                _ => None,
            };
        }
        match sym {
            0xFF09 => Some(KeyAction::Tab { shift }),
            0xFE20 => Some(KeyAction::Tab { shift: true }), // ISO_Left_Tab
            0xFF0D | 0xFF8D => Some(KeyAction::Enter),
            0x0020 => Some(KeyAction::Space),
            0xFF1B => Some(KeyAction::Escape),
            0xFF08 => Some(KeyAction::Backspace),
            0xFFFF => Some(KeyAction::Delete),
            0xFF51 => Some(KeyAction::Left),
            0xFF53 => Some(KeyAction::Right),
            0xFF50 => Some(KeyAction::Home),
            0xFF57 => Some(KeyAction::End),
            0x0021..=0x007E | 0x00A0..=0x00FF => char::from_u32(sym).map(KeyAction::Char),
            sym if (sym & 0xFF00_0000) == 0x0100_0000 => {
                char::from_u32(sym & 0x00FF_FFFF).map(KeyAction::Char)
            }
            _ => None,
        }
    }

    fn detect_scale(conn: &RustConnection, root: u32) -> f32 {
        if let Some(env_scale) = env_scale_override() {
            return env_scale;
        }
        if let Ok(cookie) = conn.get_property(
            false,
            root,
            AtomEnum::RESOURCE_MANAGER,
            AtomEnum::STRING,
            0,
            65536,
        ) && let Ok(reply) = cookie.reply()
            && let Ok(text) = std::str::from_utf8(&reply.value)
        {
            for line in text.lines() {
                let trimmed = line.trim();
                if let Some(rest) = trimmed
                    .strip_prefix("Xft.dpi:")
                    .or_else(|| trimmed.strip_prefix("*dpi:"))
                    && let Ok(dpi) = rest.trim().parse::<f32>()
                    && dpi.is_finite()
                    && dpi >= 72.0
                {
                    return (dpi / 96.0).clamp(1.0, 3.0);
                }
            }
        }
        1.0
    }

    fn load_glyph_cursor(conn: &RustConnection, font: u32, glyph: u16) -> Option<u32> {
        let cid = conn.generate_id().ok()?;
        conn.create_glyph_cursor(
            cid,
            font,
            font,
            glyph,
            glyph + 1,
            0xFFFF,
            0xFFFF,
            0xFFFF,
            0x0000,
            0x0000,
            0x0000,
        )
        .ok()?;
        Some(cid)
    }

    struct X11Window {
        conn: RustConnection,
        atoms: Atoms,
        win: u32,
        gc: u32,
        depth: u8,
        bpp: u8,
        scale: f32,
        cursor_arrow: Option<u32>,
        cursor_hand: Option<u32>,
        cursor_text: Option<u32>,
        current_cursor: CursorKind,
        keymap: KeyMap,
    }

    impl X11Window {
        fn open(logical_h: f32) -> Result<Self, String> {
            let (conn, screen_num) =
                RustConnection::connect(None).map_err(|e| format!("x11 connect: {e}"))?;
            let atoms = Atoms::intern(&conn)?;
            let screen = conn
                .setup()
                .roots
                .get(screen_num)
                .ok_or_else(|| "missing x11 screen".to_owned())?;
            let root = screen.root;
            let depth = screen.root_depth;
            let bpp = conn
                .setup()
                .pixmap_formats
                .iter()
                .find(|f| f.depth == depth)
                .map_or(32, |f| f.bits_per_pixel);

            let scale = detect_scale(&conn, root);
            let phys_w = (LOGICAL_W * scale).round().max(1.0) as u16;
            let phys_h = (logical_h * scale).round().max(1.0) as u16;
            let x = (screen.width_in_pixels.saturating_sub(phys_w) / 2) as i16;
            let y = (screen.height_in_pixels.saturating_sub(phys_h) / 2) as i16;

            let win = conn.generate_id().map_err(|e| format!("x11 id: {e}"))?;
            let gc = conn.generate_id().map_err(|e| format!("x11 gc id: {e}"))?;

            let win_aux = CreateWindowAux::new()
                .background_pixel(0x0003_060D)
                .event_mask(
                    EventMask::EXPOSURE
                        | EventMask::STRUCTURE_NOTIFY
                        | EventMask::KEY_PRESS
                        | EventMask::BUTTON_PRESS
                        | EventMask::BUTTON_RELEASE
                        | EventMask::POINTER_MOTION
                        | EventMask::LEAVE_WINDOW,
                );
            conn.create_window(
                COPY_DEPTH_FROM_PARENT,
                win,
                root,
                x,
                y,
                phys_w,
                phys_h,
                0,
                WindowClass::INPUT_OUTPUT,
                0,
                &win_aux,
            )
            .map_err(|e| format!("x11 create_window: {e}"))?;

            conn.create_gc(gc, win, &CreateGCAux::new())
                .map_err(|e| format!("x11 create_gc: {e}"))?;

            // Window titles & identity.
            let title = b"hexu installer";
            let _ = conn.change_property8(
                PropMode::REPLACE,
                win,
                AtomEnum::WM_NAME,
                AtomEnum::STRING,
                title,
            );
            let _ = conn.change_property8(
                PropMode::REPLACE,
                win,
                atoms.net_wm_name,
                atoms.utf8_string,
                title,
            );
            let _ = conn.change_property8(
                PropMode::REPLACE,
                win,
                AtomEnum::WM_CLASS,
                AtomEnum::STRING,
                b"hexu-installer\0hexu-installer\0",
            );
            let _ = conn.change_property32(
                PropMode::REPLACE,
                win,
                atoms.net_wm_pid,
                AtomEnum::CARDINAL,
                &[std::process::id()],
            );
            let _ = conn.change_property8(
                PropMode::REPLACE,
                win,
                atoms.gtk_theme_variant,
                atoms.utf8_string,
                b"dark",
            );
            let _ = conn.change_property32(
                PropMode::REPLACE,
                win,
                atoms.wm_protocols,
                AtomEnum::ATOM,
                &[atoms.wm_delete_window],
            );

            // Fixed size WM_NORMAL_HINTS (PPosition | PSize | PMinSize | PMaxSize = 0x3C).
            let mut hints = [0u32; 18];
            hints[0] = (1 << 2) | (1 << 3) | (1 << 4) | (1 << 5);
            hints[1] = x as u32;
            hints[2] = y as u32;
            hints[3] = phys_w as u32;
            hints[4] = phys_h as u32;
            hints[5] = phys_w as u32;
            hints[6] = phys_h as u32;
            hints[7] = phys_w as u32;
            hints[8] = phys_h as u32;
            let _ = conn.change_property32(
                PropMode::REPLACE,
                win,
                AtomEnum::WM_NORMAL_HINTS,
                AtomEnum::WM_SIZE_HINTS,
                &hints,
            );

            // Embed 32x32 and 48x48 Hexu vector icon in _NET_WM_ICON.
            let mut icon_data = Vec::with_capacity(2 + 32 * 32 + 2 + 48 * 48);
            for size in [32u32, 48u32] {
                icon_data.push(size);
                icon_data.push(size);
                icon_data.extend(render_app_icon_argb(size));
            }
            let _ = conn.change_property32(
                PropMode::REPLACE,
                win,
                atoms.net_wm_icon,
                AtomEnum::CARDINAL,
                &icon_data,
            );

            let (cursor_arrow, cursor_hand, cursor_text) = if let Ok(font) = conn.generate_id()
                && conn.open_font(font, b"cursor").is_ok()
            {
                let a = load_glyph_cursor(&conn, font, XC_LEFT_PTR);
                let h = load_glyph_cursor(&conn, font, XC_HAND2);
                let t = load_glyph_cursor(&conn, font, XC_XTERM);
                let _ = conn.close_font(font);
                (a, h, t)
            } else {
                (None, None, None)
            };

            let keymap = KeyMap::load(&conn);

            conn.map_window(win)
                .map_err(|e| format!("x11 map_window: {e}"))?;
            let _ = conn.configure_window(
                win,
                &ConfigureWindowAux::new().x(i32::from(x)).y(i32::from(y)),
            );
            conn.flush().map_err(|e| format!("x11 flush: {e}"))?;

            Ok(Self {
                conn,
                atoms,
                win,
                gc,
                depth,
                bpp,
                scale,
                cursor_arrow,
                cursor_hand,
                cursor_text,
                current_cursor: CursorKind::Arrow,
                keymap,
            })
        }

        fn set_cursor(&mut self, kind: CursorKind) {
            if kind == self.current_cursor {
                return;
            }
            self.current_cursor = kind;
            let cid = match kind {
                CursorKind::Arrow => self.cursor_arrow,
                CursorKind::Hand => self.cursor_hand,
                CursorKind::Text => self.cursor_text,
            };
            if let Some(cursor) = cid {
                let _ = self.conn.change_window_attributes(
                    self.win,
                    &ChangeWindowAttributesAux::new().cursor(cursor),
                );
            }
        }

        fn blit(&self, pixmap: &Pixmap) -> Result<(), String> {
            let width = pixmap.width() as usize;
            let height = pixmap.height() as usize;
            let bytes_per_pixel = match self.bpp {
                24 => 3usize,
                _ => 4usize,
            };
            let stride = width * bytes_per_pixel;
            let max_req = self.conn.maximum_request_bytes().saturating_sub(64).max(stride);
            let rows_per_chunk = (max_req / stride).max(1).min(height);

            let mut row_buf = Vec::with_capacity(rows_per_chunk * stride);
            let src = pixmap.data();

            let mut y = 0usize;
            while y < height {
                let chunk_rows = (height - y).min(rows_per_chunk);
                row_buf.clear();
                let start = y * width * 4;
                let end = (y + chunk_rows) * width * 4;
                for px in src[start..end].chunks_exact(4) {
                    // Little-endian BGRX / BGR for standard 24/32-bit TrueColor X11 visuals.
                    row_buf.push(px[2]);
                    row_buf.push(px[1]);
                    row_buf.push(px[0]);
                    if bytes_per_pixel == 4 {
                        row_buf.push(0xFF);
                    }
                }
                self.conn
                    .put_image(
                        ImageFormat::Z_PIXMAP,
                        self.win,
                        self.gc,
                        width as u16,
                        chunk_rows as u16,
                        0,
                        y as i16,
                        0,
                        self.depth,
                        &row_buf,
                    )
                    .map_err(|e| format!("x11 put_image: {e}"))?;
                y += chunk_rows;
            }
            self.conn.flush().map_err(|e| format!("x11 flush: {e}"))?;
            Ok(())
        }

        fn claim_clipboard(&self) {
            let _ = self
                .conn
                .set_selection_owner(self.win, self.atoms.clipboard, x11rb::CURRENT_TIME);
        }

        fn handle_selection_request(
            &self,
            req: &x11rb::protocol::xproto::SelectionRequestEvent,
            text: &str,
        ) {
            let property = if req.property == 0 {
                req.target
            } else {
                req.property
            };
            let mut reply_prop = 0u32;
            if req.selection == self.atoms.clipboard {
                if req.target == self.atoms.targets {
                    let targets = [
                        self.atoms.targets,
                        self.atoms.utf8_string,
                        u32::from(AtomEnum::STRING),
                        self.atoms.text,
                    ];
                    if self
                        .conn
                        .change_property32(
                            PropMode::REPLACE,
                            req.requestor,
                            property,
                            AtomEnum::ATOM,
                            &targets,
                        )
                        .is_ok()
                    {
                        reply_prop = property;
                    }
                } else if req.target == self.atoms.utf8_string
                    || req.target == u32::from(AtomEnum::STRING)
                    || req.target == self.atoms.text
                {
                    if self
                        .conn
                        .change_property8(
                            PropMode::REPLACE,
                            req.requestor,
                            property,
                            req.target,
                            text.as_bytes(),
                        )
                        .is_ok()
                    {
                        reply_prop = property;
                    }
                }
            }
            let notify = SelectionNotifyEvent {
                response_type: x11rb::protocol::xproto::SELECTION_NOTIFY_EVENT,
                sequence: 0,
                time: req.time,
                requestor: req.requestor,
                selection: req.selection,
                target: req.target,
                property: reply_prop,
            };
            let _ = self
                .conn
                .send_event(false, req.requestor, EventMask::NO_EVENT, notify);
            let _ = self.conn.flush();
        }
    }

    impl Drop for X11Window {
        fn drop(&mut self) {
            let _ = self.conn.destroy_window(self.win);
            let _ = self.conn.free_gc(self.gc);
            let _ = self.conn.flush();
        }
    }

    pub fn smoke_test() -> Result<(), String> {
        let state = GuiState::new(Args::default());
        let renderer = Renderer::new();
        let xwin = X11Window::open(state.logical_height())?;
        let pixmap = renderer.render(&state, xwin.scale);
        xwin.blit(&pixmap)?;
        // Roundtrip with X server to ensure zero protocol errors occurred during create/map/blit.
        xwin.conn
            .get_input_focus()
            .map_err(|e| format!("x11 sync: {e}"))?
            .reply()
            .map_err(|e| format!("x11 sync reply: {e}"))?;
        Ok(())
    }

    pub fn run(args: &Args) -> Result<i32, String> {
        let mut ctrl = GuiController::new(args)?;
        let mut xwin = X11Window::open(ctrl.state.logical_height())?;
        let mut clipboard_buf = String::new();

        while !ctrl.should_close {
            while let Ok(Some(ev)) = xwin.conn.poll_for_event() {
                match ev {
                    Event::Expose(_) => ctrl.dirty = true,
                    Event::MotionNotify(m) => {
                        let lx = f32::from(m.event_x) / xwin.scale;
                        let ly = f32::from(m.event_y) / xwin.scale;
                        let cursor = ctrl.handle_pointer_move(lx, ly);
                        xwin.set_cursor(cursor);
                    }
                    Event::LeaveNotify(_) => {
                        ctrl.handle_pointer_leave();
                        xwin.set_cursor(CursorKind::Arrow);
                    }
                    Event::ButtonPress(b) if b.detail == 1 => {
                        let lx = f32::from(b.event_x) / xwin.scale;
                        let ly = f32::from(b.event_y) / xwin.scale;
                        let _ = ctrl.handle_pointer_down(lx, ly);
                    }
                    Event::ButtonRelease(b) if b.detail == 1 => {
                        let lx = f32::from(b.event_x) / xwin.scale;
                        let ly = f32::from(b.event_y) / xwin.scale;
                        ctrl.handle_pointer_up(lx, ly);
                    }
                    Event::KeyPress(k) => {
                        let shift = k.state.contains(KeyButMask::SHIFT);
                        let ctrl_mod = k.state.contains(KeyButMask::CONTROL);
                        let sym = xwin.keymap.lookup(k.detail, shift);
                        if let Some(action) = keysym_to_action(sym, shift, ctrl_mod) {
                            ctrl.handle_key(action);
                        }
                    }
                    Event::ClientMessage(ClientMessageEvent {
                        type_,
                        data: ClientMessageData { .. },
                        ..
                    }) if type_ == xwin.atoms.wm_protocols => {
                        if let Event::ClientMessage(cm) = ev
                            && cm.data.as_data32()[0] == xwin.atoms.wm_delete_window
                        {
                            ctrl.request_close();
                        }
                    }
                    Event::SelectionRequest(req) => {
                        xwin.handle_selection_request(&req, &clipboard_buf);
                    }
                    Event::DestroyNotify(_) => ctrl.should_close = true,
                    _ => {}
                }
            }

            ctrl.drain_worker();
            ctrl.tick();

            if let Some(text) = ctrl.pending_clipboard.take() {
                clipboard_buf = text;
                xwin.claim_clipboard();
            }

            if ctrl.dirty {
                let pixmap = ctrl.render(xwin.scale);
                if xwin.blit(&pixmap).is_err() {
                    break;
                }
                ctrl.dirty = false;
            }

            if !ctrl.should_close {
                let x_fd = xwin.conn.stream().as_raw_fd();
                let wake_fd = ctrl.wakeup.read_raw();
                poll_two_fds(x_fd, wake_fd, ctrl.poll_timeout_ms());
            }
        }

        Ok(ctrl.state.exit_code)
    }
}
