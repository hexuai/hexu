use std::ffi::c_void;
use std::ptr::NonNull;
use std::slice;

type Raw = *mut c_void;

#[repr(C)]
struct Writer {
    write: unsafe extern "C" fn(Raw, *const u8, usize) -> bool,
    context: Raw,
}

type VisitCell = unsafe extern "C" fn(Raw, u16, u16, u32, u32, u8, *const u8, usize);

unsafe extern "C" {
    fn tpui_vt_new(cols: u16, rows: u16) -> Raw;
    fn tpui_vt_free(terminal: Raw);
    fn tpui_vt_set_colors(terminal: Raw, foreground: u32, background: u32, ansi: *const u32);
    fn tpui_vt_write(terminal: Raw, data: *const u8, len: usize);
    fn tpui_vt_resize(
        terminal: Raw,
        cols: u16,
        rows: u16,
        cell_width: u32,
        cell_height: u32,
    ) -> bool;
    fn tpui_vt_scroll(terminal: Raw, delta: i32);
    fn tpui_vt_render(
        terminal: Raw,
        visit: VisitCell,
        context: Raw,
        background: &mut u32,
        cursor_x: &mut i32,
        cursor_y: &mut i32,
        cursor_style: &mut u8,
    ) -> bool;
    fn tpui_vt_select(terminal: Raw, x1: u16, y1: u16, x2: u16, y2: u16) -> bool;
    fn tpui_vt_clear_selection(terminal: Raw);
    fn tpui_vt_copy(terminal: Raw, writer: Writer) -> bool;
    fn tpui_vt_paste(terminal: Raw, data: *const u8, len: usize, writer: Writer) -> bool;
    fn tpui_vt_pointer(terminal: Raw) -> u8;
    fn tpui_vt_mouse(
        terminal: Raw,
        action: u8,
        button: u8,
        mods: u8,
        x: u16,
        y: u16,
        cols: u16,
        rows: u16,
        out: *mut u8,
        cap: usize,
    ) -> usize;
    fn tpui_vt_key(
        terminal: Raw,
        key: u8,
        mods: u8,
        repeat: bool,
        out: *mut u8,
        cap: usize,
    ) -> usize;
}

#[derive(Default)]
pub struct Frame {
    pub cells: Vec<Cell>,
    pub background: u32,
    pub cursor: Option<(u16, u16, u8)>,
}

pub struct Cell {
    pub x: u16,
    pub y: u16,
    pub foreground: u32,
    pub background: u32,
    pub flags: u8,
    pub text: String,
}

/// The colours a program gets when it does not name an RGB value, each as `0xRRGGBB`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    pub foreground: u32,
    pub background: u32,
    pub ansi: [u32; 16],
}

/// Who takes the wheel and the buttons over the terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointer {
    /// The wheel scrolls back, and a drag selects text.
    Shell,
    /// A full-screen program, such as `less`, scrolls with the arrow keys.
    Arrows,
    /// A program, such as `htop`, follows the mouse.
    Program,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum MouseAction {
    Press = 0,
    Release = 1,
    Motion = 2,
}

/// The buttons as libghostty-vt counts them.
pub mod mouse_button {
    pub const NONE: u8 = 0;
    pub const LEFT: u8 = 1;
    pub const RIGHT: u8 = 2;
    pub const MIDDLE: u8 = 3;
    pub const WHEEL_UP: u8 = 4;
    pub const WHEEL_DOWN: u8 = 5;
}

#[derive(Debug)]
pub struct Terminal {
    handle: NonNull<c_void>,
    colors: Option<Colors>,
    pub rows: u16,
    pub cols: u16,
}

impl Terminal {
    pub fn new(rows: u16, cols: u16) -> Option<Self> {
        Some(Self {
            handle: NonNull::new(unsafe { tpui_vt_new(cols, rows) })?,
            colors: None,
            rows,
            cols,
        })
    }

    pub fn set_colors(&mut self, colors: Colors) {
        if self.colors.replace(colors) != Some(colors) {
            let Colors { foreground, background, ansi } = colors;
            unsafe {
                tpui_vt_set_colors(self.handle.as_ptr(), foreground, background, ansi.as_ptr())
            }
        }
    }

    pub fn write(&mut self, bytes: &[u8]) {
        unsafe { tpui_vt_write(self.handle.as_ptr(), bytes.as_ptr(), bytes.len()) }
    }

    pub fn resize(&mut self, rows: u16, cols: u16, width: u32, height: u32) {
        if unsafe { tpui_vt_resize(self.handle.as_ptr(), cols, rows, width, height) } {
            self.rows = rows;
            self.cols = cols;
        }
    }

    pub fn scroll(&mut self, lines: i32) {
        unsafe { tpui_vt_scroll(self.handle.as_ptr(), lines) }
    }

    pub fn render(&mut self) -> Frame {
        unsafe extern "C" fn visit(
            context: Raw,
            x: u16,
            y: u16,
            foreground: u32,
            background: u32,
            flags: u8,
            text: *const u8,
            len: usize,
        ) {
            // The bridge borrows the cell bytes for the duration of this call.
            let cells = unsafe { &mut *context.cast::<Vec<Cell>>() };
            let text =
                String::from_utf8_lossy(unsafe { slice::from_raw_parts(text, len) }).into_owned();
            cells.push(Cell {
                x,
                y,
                foreground,
                background,
                flags,
                text,
            });
        }

        let mut frame = Frame::default();
        let (mut x, mut y, mut style) = (-1, -1, 0);
        unsafe {
            tpui_vt_render(
                self.handle.as_ptr(),
                visit,
                (&mut frame.cells as *mut Vec<Cell>).cast(),
                &mut frame.background,
                &mut x,
                &mut y,
                &mut style,
            );
        }
        frame.cursor = u16::try_from(x)
            .ok()
            .zip(u16::try_from(y).ok())
            .map(|(x, y)| (x, y, style));
        frame
    }

    pub fn select(&mut self, (x1, y1): (u16, u16), (x2, y2): (u16, u16)) {
        unsafe { tpui_vt_select(self.handle.as_ptr(), x1, y1, x2, y2) };
    }

    pub fn clear_selection(&mut self) {
        unsafe { tpui_vt_clear_selection(self.handle.as_ptr()) }
    }

    pub fn copy(&mut self) -> Option<String> {
        let mut bytes = Vec::new();
        unsafe { tpui_vt_copy(self.handle.as_ptr(), writer(&mut bytes)) }
            .then(|| String::from_utf8_lossy(&bytes).into_owned())
    }

    pub fn paste(&mut self, text: &str) -> Option<String> {
        let mut bytes = Vec::new();
        unsafe {
            tpui_vt_paste(
                self.handle.as_ptr(),
                text.as_ptr(),
                text.len(),
                writer(&mut bytes),
            )
        }
        .then(|| String::from_utf8_lossy(&bytes).into_owned())
    }

    pub fn pointer(&self) -> Pointer {
        match unsafe { tpui_vt_pointer(self.handle.as_ptr()) } {
            1 => Pointer::Arrows,
            2 => Pointer::Program,
            _ => Pointer::Shell,
        }
    }

    /// What a program that follows the mouse reads, empty when it does not ask for this event.
    pub fn mouse(&mut self, action: MouseAction, button: u8, mods: u8, (x, y): (u16, u16)) -> String {
        let mut bytes = [0; 64];
        let len = unsafe {
            tpui_vt_mouse(
                self.handle.as_ptr(),
                action as u8,
                button,
                mods,
                x,
                y,
                self.cols,
                self.rows,
                bytes.as_mut_ptr(),
                bytes.len(),
            )
        };
        String::from_utf8_lossy(&bytes[..len]).into_owned()
    }

    pub fn key(&mut self, key: u8, mods: u8, repeat: bool) -> String {
        let mut bytes = [0; 128];
        let len = unsafe {
            tpui_vt_key(
                self.handle.as_ptr(),
                key,
                mods,
                repeat,
                bytes.as_mut_ptr(),
                bytes.len(),
            )
        };
        String::from_utf8_lossy(&bytes[..len]).into_owned()
    }
}

fn writer(bytes: &mut Vec<u8>) -> Writer {
    unsafe extern "C" fn append(context: Raw, bytes: *const u8, len: usize) -> bool {
        if len > 0 {
            unsafe { &mut *context.cast::<Vec<u8>>() }
                .extend_from_slice(unsafe { slice::from_raw_parts(bytes, len) });
        }
        true
    }
    Writer {
        write: append,
        context: (bytes as *mut Vec<u8>).cast(),
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        unsafe { tpui_vt_free(self.handle.as_ptr()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ghostty_renders_split_utf8_and_formats_selection() {
        let mut terminal = Terminal::new(3, 20).unwrap();
        terminal.write(b"\x1b[31m\xf0\x9f");
        terminal.write(b"\x98\x80!\x1b[0m");
        let frame = terminal.render();
        assert_eq!(frame.cells[0].text, "😀");
        assert_eq!(frame.cells[2].text, "!");
        assert_ne!(frame.cells[0].foreground, frame.cells[3].foreground);
        terminal.select((0, 0), (2, 0));
        assert_eq!(terminal.copy().as_deref(), Some("😀!"));
        terminal.clear_selection();
        assert_eq!(terminal.copy(), None);
    }

    #[test]
    fn the_mouse_goes_to_the_program_that_asks_for_it() {
        let mut terminal = Terminal::new(10, 40).unwrap();
        assert_eq!(terminal.pointer(), Pointer::Shell);
        assert_eq!(terminal.mouse(MouseAction::Press, mouse_button::LEFT, 0, (4, 2)), "");
        terminal.write(b"\x1b[?1049h");
        assert_eq!(terminal.pointer(), Pointer::Arrows);
        terminal.write(b"\x1b[?1002h\x1b[?1006h");
        assert_eq!(terminal.pointer(), Pointer::Program);
        let mut at = |action, button, mods| terminal.mouse(action, button, mods, (4, 2));
        assert_eq!(at(MouseAction::Press, mouse_button::LEFT, 0), "\x1b[<0;5;3M");
        assert_eq!(at(MouseAction::Motion, mouse_button::LEFT, 0), "\x1b[<32;5;3M");
        assert_eq!(at(MouseAction::Release, mouse_button::LEFT, 0), "\x1b[<0;5;3m");
        assert_eq!(at(MouseAction::Press, mouse_button::WHEEL_UP, 0), "\x1b[<64;5;3M");
        assert_eq!(at(MouseAction::Press, mouse_button::WHEEL_DOWN, 2), "\x1b[<81;5;3M");
        assert_eq!(at(MouseAction::Motion, mouse_button::NONE, 0), "", "only drags are asked for");
        terminal.write(b"\x1b[?1002l\x1b[?1049l");
        assert_eq!(terminal.pointer(), Pointer::Shell);
    }

    #[test]
    fn text_on_screen_follows_the_theme() {
        let mut terminal = Terminal::new(2, 20).unwrap();
        terminal.write(b"a\x1b[31mb\x1b[38;5;196mc\x1b[38;2;1;2;3md");
        let mut ansi = [0; 16];
        ansi[1] = 0xdc2626;
        let light = Colors { foreground: 0x1a1a1e, background: 0xffffff, ansi };
        terminal.set_colors(light);
        let frame = terminal.render();
        let shown: Vec<u32> = frame.cells[..4].iter().map(|cell| cell.foreground).collect();
        assert_eq!(frame.background, 0xffffff);
        assert_eq!(shown, [0x1a1a1e, 0xdc2626, 0xff0000, 0x010203]);

        ansi[1] = 0xe07070;
        terminal.set_colors(Colors { foreground: 0xfafafa, background: 0x181b1a, ansi });
        let frame = terminal.render();
        assert_eq!(frame.background, 0x181b1a);
        assert_eq!(frame.cells[1].foreground, 0xe07070);
    }

    #[test]
    fn ghostty_encodes_terminal_keys_and_bracketed_paste() {
        let mut terminal = Terminal::new(3, 20).unwrap();
        assert_eq!(terminal.key(0, 0, false), "\r");
        assert_eq!(terminal.key(b'c', 2, false), "\x03");
        assert_eq!(terminal.key(4, 0, false), "\x1b[A");
        terminal.write(b"\x1b[?1h\x1b[?2004h");
        assert_eq!(terminal.key(4, 0, false), "\x1bOA");
        assert_eq!(
            terminal.paste("one\ntwo").as_deref(),
            Some("\x1b[200~one\ntwo\x1b[201~")
        );
        terminal.write(b"\x1b[?2004l");
        assert_eq!(terminal.paste("one\ntwo").as_deref(), Some("one\rtwo"));
    }
}
