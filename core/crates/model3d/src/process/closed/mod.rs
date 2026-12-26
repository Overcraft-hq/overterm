//! Every way out of the process, closed by itself before it reads a file:
//! what the system lets a program give up without privileges.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

/// It couldn't be: then nothing is read.
pub(super) struct Open;

/// `memory` in bytes and `seconds` of processor time are the system's own
/// limits where it has them. On Windows who starts this has set them.
pub(super) fn close(memory: u64, seconds: u64) -> Result<(), Open> {
    #[cfg(unix)]
    unix::limit(memory, seconds)?;
    #[cfg(target_os = "macos")]
    return macos::close();
    #[cfg(target_os = "linux")]
    return linux::close();
    #[cfg(not(unix))]
    let _ = (memory, seconds);
    #[cfg(windows)]
    return windows::close();
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    Err(Open)
}
