#![cfg(target_os = "macos")]

include!("../src/main.rs");

#[unsafe(no_mangle)]
pub extern "C" fn tpui_run() -> i32 {
    match main() {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("TPUI: {error}");
            1
        }
    }
}
