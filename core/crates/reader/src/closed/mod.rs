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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Open;

/// What stays open all the same.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Way {
    #[default]
    None,
    /// To macOS' decoder of video, which HEIC pictures are made of: a program
    /// of the system's that it closes off itself. What the program has to
    /// load for it, it loads before. And how many processors there are, which
    /// what draws them asks. Elsewhere this opens nothing.
    VideoDecoder,
}

/// `memory` in bytes and `seconds` of processor time are the system's own
/// limits where it has them. On Windows who starts this has set them.
pub(crate) fn close(memory: u64, seconds: u64, way: Way) -> Result<(), Open> {
    #[cfg(not(target_os = "macos"))]
    let _ = way;
    #[cfg(unix)]
    unix::limit(memory, seconds)?;
    #[cfg(target_os = "macos")]
    return macos::close(memory, way);
    #[cfg(target_os = "linux")]
    return linux::close();
    #[cfg(not(unix))]
    let _ = (memory, seconds);
    #[cfg(windows)]
    return windows::close();
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    Err(Open)
}
