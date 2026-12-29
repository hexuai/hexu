#![cfg(target_os = "ios")]

include!("../../src/main.rs");

#[unsafe(no_mangle)]
pub extern "C" fn tpui_run_ios() -> i32 {
    match ios_host::run() {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("TPUI: {error}");
            1
        }
    }
}
