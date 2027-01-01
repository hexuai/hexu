#![no_std]

use core::{arch::wasm32::unreachable, panic::PanicInfo, ptr, slice};

#[panic_handler]
fn panic(_: &PanicInfo) -> ! {
    unreachable()
}

#[link(wasm_import_module = "env")]
unsafe extern "C" {
    fn hexu_host_log(level: i32, message: *const u8, len: usize);
    fn hexu_host_kv_get(key: *const u8, len: usize, out: *mut u8, cap: usize) -> i32;
    fn hexu_host_kv_set(key: *const u8, len: usize, value: *const u8, size: usize) -> i32;
    fn hexu_host_now_ms() -> u64;
}

static mut INPUT: [u8; 16384] = [0; 16384];
static mut OUTPUT: [u8; 96] = [0; 96];
const KEY: &[u8] = b"tally";
const MANIFEST: &[u8] = br#"{"output":{"methods":["tally.add","tally.read"],"tools":[
  {"name":"rust_tally_add","method":"tally.add","description":"Increase the tally.",
   "inputSchema":{"type":"object","properties":{"by":{"type":"integer","minimum":1,"maximum":1000000}},"required":["by"],"additionalProperties":false}},
  {"name":"rust_tally_read","method":"tally.read","description":"Read the tally.",
   "inputSchema":{"type":"object","properties":{},"additionalProperties":false}}
]}}"#;

#[unsafe(no_mangle)]
pub extern "C" fn hexu_input_v1() -> *mut u8 {
    ptr::addr_of_mut!(INPUT).cast()
}

fn pack(bytes: &'static [u8]) -> u64 {
    ((bytes.as_ptr() as u64) << 32) | bytes.len() as u64
}

fn parse(bytes: &[u8]) -> Option<u32> {
    if bytes.is_empty() || (bytes.len() > 1 && bytes[0] == b'0') {
        return None;
    }
    bytes.iter().try_fold(0u32, |n, &byte| {
        if !byte.is_ascii_digit() {
            return None;
        }
        n.checked_mul(10)?.checked_add((byte - b'0') as u32)
    })
}

fn digits(mut n: u64, buf: &mut [u8; 20]) -> &[u8] {
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            return &buf[i..];
        }
    }
}

// v1 writes compact JSON in method/input order. These methods have at most one field.
#[unsafe(no_mangle)]
pub extern "C" fn hexu_eval_v1(len: usize) -> u64 {
    let invalid = br#"{"error":"Invalid tally request"}"#;
    if len > 16384 {
        return pack(invalid);
    }
    // The host serializes calls and only writes INPUT between evaluations.
    let request = unsafe { slice::from_raw_parts(hexu_input_v1(), len) };
    let by = match request {
        br#"{"method":"hexu.manifest"}"# => return pack(MANIFEST),
        br#"{"method":"tally.read","input":{}}"# => 0,
        _ => {
            let Some(n @ 1..=1_000_000) = request
                .strip_prefix(br#"{"method":"tally.add","input":{"by":"#)
                .and_then(|s| s.strip_suffix(b"}}"))
                .and_then(parse)
            else {
                return pack(invalid);
            };
            n
        }
    };
    let mut saved = [0u8; 10];
    let size =
        unsafe { hexu_host_kv_get(KEY.as_ptr(), KEY.len(), saved.as_mut_ptr(), saved.len()) };
    let old = match size {
        -1 => Some(0),
        1..=10 => parse(&saved[..size as usize]),
        _ => None,
    };
    let Some(total) = old.and_then(|n| n.checked_add(by)) else {
        return pack(br#"{"error":"Invalid or overflowing tally"}"#);
    };
    let mut count = [0; 20];
    let value = digits(total as u64, &mut count);
    if by > 0 {
        let log = b"Tally updated";
        unsafe {
            if hexu_host_kv_set(KEY.as_ptr(), KEY.len(), value.as_ptr(), value.len()) != 0 {
                return pack(br#"{"error":"Cannot save tally"}"#);
            }
            hexu_host_log(1, log.as_ptr(), log.len());
        }
    }
    let mut clock = [0; 20];
    let now = digits(unsafe { hexu_host_now_ms() }, &mut clock);
    // No other reference to the response survives the next synchronous call.
    let output = unsafe { &mut *ptr::addr_of_mut!(OUTPUT) };
    let mut used = 0;
    for part in [
        br#"{"output":{"count":"#.as_slice(),
        value,
        br#","nowMs":"#,
        now,
        b"}}",
    ] {
        output[used..used + part.len()].copy_from_slice(part);
        used += part.len();
    }
    pack(&output[..used])
}

#[unsafe(no_mangle)]
pub extern "C" fn hexu_server_shutdown() {
    let message = b"Tally stopped";
    unsafe { hexu_host_log(1, message.as_ptr(), message.len()) };
}
