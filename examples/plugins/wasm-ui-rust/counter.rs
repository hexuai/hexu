#![no_std]

use core::fmt::{self, Write};

struct Counter {
    input: [u8; 16384],
    output: [u8; 512],
    used: usize,
    count: u32,
}

static mut COUNTER: Counter = Counter {
    input: [0; 16384],
    output: [0; 512],
    used: 0,
    count: 0,
};

impl Write for Counter {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let end = self.used + s.len();
        self.output
            .get_mut(self.used..end)
            .ok_or(fmt::Error)?
            .copy_from_slice(s.as_bytes());
        self.used = end;
        Ok(())
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn hexu_input_v1() -> *mut u8 {
    unsafe { (&raw mut COUNTER.input).cast() }
}

#[unsafe(no_mangle)]
pub extern "C" fn hexu_eval_v1(len: usize) -> u64 {
    // The instance has no threads or callbacks. The host writes only between calls.
    let state = unsafe { &mut *(&raw mut COUNTER) };
    if len > state.input.len() {
        return 0;
    }
    if len > 2 {
        // Match the compact press event including its generation, ignoring replays.
        state.used = 0;
        let n = state.count;
        write!(
            state,
            r#"{{"event":{{"kind":"press","id":"increment","gen":{n}}}}}"#
        )
        .unwrap();
        if state.input[..len] == state.output[..state.used] {
            state.count = n.saturating_add(1);
        }
    }
    state.used = 0;
    let n = state.count;
    write!(
        state,
        concat!(
            r#"{{"gen":{},"screens":[{{"id":"counter","title":"Counter","#,
            r#""tree":{{"kind":"vstack","children":[{{"kind":"text","text":"Count: {}"}},"#,
            r#"{{"kind":"button","actionId":"increment","label":"Add one","disabled":{}}}]}}}}]}}"#
        ),
        n,
        n,
        n == u32::MAX
    )
    .unwrap();
    ((state.output.as_ptr() as u64) << 32) | state.used as u64
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
