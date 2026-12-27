#![allow(unsafe_code, reason = "setrlimit is the C library's")]

use std::ffi::c_int;

use super::Open;

#[repr(C)]
struct Limit {
    soft: u64,
    hard: u64,
}

// The C library's own; no crate for one function (docs/rust.md, 3D files).
unsafe extern "C" {
    fn setrlimit(resource: c_int, limit: *const Limit) -> c_int;
}

const CPU: c_int = 0;
const CORE: c_int = 4;

/// macOS takes a limit of memory and doesn't keep it, so it isn't asked.
#[cfg(target_os = "linux")]
const ADDRESSES: c_int = 9;

/// Beside what is counted: the stacks, the program itself, and what the C
/// library's allocator sets aside.
#[cfg(target_os = "linux")]
const MORE: u64 = 1 << 30;

pub(super) fn limit(memory: u64, seconds: u64) -> Result<(), Open> {
    // At the first it is told (SIGXCPU), at the second killed: at both at
    // once, Linux only kills, and nobody learns why.
    set(CPU, seconds, seconds.saturating_add(5))?;
    // Of a crash, no picture of a person's file on disk.
    set(CORE, 0, 0)?;
    #[cfg(target_os = "linux")]
    {
        let most = memory.saturating_add(MORE);
        set(ADDRESSES, most, most)?;
    }
    #[cfg(not(target_os = "linux"))]
    let _ = memory;
    Ok(())
}

fn set(resource: c_int, soft: u64, hard: u64) -> Result<(), Open> {
    let limit = Limit { soft, hard };
    // SAFETY: the limit lives for the call, which only reads it, and is laid
    // out as `struct rlimit`: two numbers of 64 bits on every 64-bit system.
    let answer = unsafe { setrlimit(resource, &raw const limit) };
    if answer == 0 { Ok(()) } else { Err(Open) }
}
