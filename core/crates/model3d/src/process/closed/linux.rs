//! A seccomp filter: the kernel answers these calls and refuses every other,
//! so no file can be opened, no socket made and no program started, whatever
//! the kernel's version, and with no more of it needed than what every
//! browser's and container's filter needs.

#![allow(unsafe_code, reason = "putting the filter on is two calls of the C library's")]

use std::ffi::{c_int, c_long, c_ulong};

use super::Open;

unsafe extern "C" {
    fn prctl(operation: c_int, ...) -> c_int;
    fn syscall(number: c_long, ...) -> c_long;
}

const PR_SET_NO_NEW_PRIVS: c_int = 38;
const SECCOMP_SET_MODE_FILTER: c_ulong = 1;
/// The program's other thread too, which only waits.
const SECCOMP_FILTER_FLAG_TSYNC: c_ulong = 1;

/// Of the processor the program was made for: its name in the filter's data
/// and its numbers of the calls. A number is never given to another call.
#[cfg(target_arch = "x86_64")]
mod calls {
    pub const ARCHITECTURE: u32 = 0xC000_003E;
    pub const SECCOMP: i64 = 317;
    /// `mmap` and `mprotect`: never for memory that can be run.
    pub const NOT_TO_RUN: [u32; 2] = [9, 10];
    /// read, write, close, munmap, brk, rt_sigaction, rt_sigprocmask,
    /// rt_sigreturn, readv, writev, sched_yield, mremap, madvise, nanosleep,
    /// getpid, exit, sigaltstack, gettid, futex, restart_syscall,
    /// clock_gettime, clock_nanosleep, exit_group, getrandom.
    pub const ALLOWED: [u32; 24] = [
        0, 1, 3, 11, 12, 13, 14, 15, 19, 20, 24, 25, 28, 35, 39, 60, 131, 186, 202, 219, 228, 230,
        231, 318,
    ];
}

#[cfg(target_arch = "aarch64")]
mod calls {
    pub const ARCHITECTURE: u32 = 0xC000_00B7;
    pub const SECCOMP: i64 = 277;
    pub const NOT_TO_RUN: [u32; 2] = [222, 226];
    /// The same, in the same order.
    pub const ALLOWED: [u32; 24] = [
        63, 64, 57, 215, 214, 134, 135, 139, 65, 66, 124, 216, 233, 101, 172, 93, 132, 178, 98,
        128, 113, 115, 94, 278,
    ];
}

/// One step of the kernel's filter machine.
#[repr(C)]
#[derive(Clone, Copy)]
struct Step {
    code: u16,
    yes: u8,
    no: u8,
    value: u32,
}

#[repr(C)]
struct Program {
    length: u16,
    steps: *const Step,
}

/// Loads a word of the call's data: its number, the processor, the low half
/// of its third argument.
const LOAD: u16 = 0x20;
const NUMBER: u32 = 0;
const PROCESSOR: u32 = 4;
const THIRD: u32 = 32;
const IS: u16 = 0x15;
const HAS_BIT: u16 = 0x45;
const ANSWER: u16 = 0x06;

const ALLOW: u32 = 0x7FFF_0000;
/// The call fails with EPERM, and the program goes on.
const REFUSE: u32 = 0x0005_0001;
const KILL: u32 = 0x8000_0000;
const PROT_EXEC: u32 = 4;

fn filter() -> Vec<Step> {
    let step = |code, value| Step { code, yes: 0, no: 0, value };
    let mut steps = vec![
        // Another processor's calls (a 32-bit one's) have other numbers.
        step(LOAD, PROCESSOR),
        Step { code: IS, yes: 1, no: 0, value: calls::ARCHITECTURE },
        step(ANSWER, KILL),
        step(LOAD, NUMBER),
    ];
    for call in calls::ALLOWED {
        steps.push(Step { code: IS, yes: 0, no: 1, value: call });
        steps.push(step(ANSWER, ALLOW));
    }
    for call in calls::NOT_TO_RUN {
        steps.extend([
            Step { code: IS, yes: 0, no: 4, value: call },
            step(LOAD, THIRD),
            Step { code: HAS_BIT, yes: 1, no: 0, value: PROT_EXEC },
            step(ANSWER, ALLOW),
            step(ANSWER, REFUSE),
        ]);
    }
    steps.push(step(ANSWER, REFUSE));
    steps
}

pub(super) fn close() -> Result<(), Open> {
    let steps = filter();
    let program = Program { length: steps.len() as u16, steps: steps.as_ptr() };
    // SAFETY: both calls take numbers and, the second, a pointer to a program
    // the kernel copies: it and its steps live until the call is over, and
    // are laid out as `sock_fprog` and `sock_filter`.
    let answer = unsafe {
        let one: c_ulong = 1;
        let none: c_ulong = 0;
        if prctl(PR_SET_NO_NEW_PRIVS, one, none, none, none) != 0 {
            return Err(Open);
        }
        syscall(
            calls::SECCOMP,
            SECCOMP_SET_MODE_FILTER,
            SECCOMP_FILTER_FLAG_TSYNC,
            &raw const program,
        )
    };
    if answer == 0 { Ok(()) } else { Err(Open) }
}
