//! A system's structure, read field by field: a layout that a system may
//! change is then a wrong number and nothing worse.

/// A structure as the kernel filled it. What lies beyond its end reads as 0.
#[derive(Clone, Copy)]
pub struct Record<'a>(pub &'a [u8]);

impl Record<'_> {
    pub fn bytes<const N: usize>(self, at: usize) -> [u8; N] {
        let found = self.0.get(at..).and_then(|rest| rest.first_chunk());
        found.copied().unwrap_or([0; N])
    }

    #[cfg(target_os = "macos")]
    pub fn u8(self, at: usize) -> u8 {
        u8::from_ne_bytes(self.bytes(at))
    }

    pub fn u16(self, at: usize) -> u16 {
        u16::from_ne_bytes(self.bytes(at))
    }

    pub fn u32(self, at: usize) -> u32 {
        u32::from_ne_bytes(self.bytes(at))
    }

    pub fn i32(self, at: usize) -> i32 {
        i32::from_ne_bytes(self.bytes(at))
    }

    pub fn u64(self, at: usize) -> u64 {
        u64::from_ne_bytes(self.bytes(at))
    }

    #[cfg(target_os = "macos")]
    /// Up to its NUL. `None` when there is nothing.
    pub fn text(self, at: usize, longest: usize) -> Option<String> {
        let rest = self.0.get(at..)?;
        let bytes = &rest[..longest.min(rest.len())];
        let text = bytes.split(|byte| *byte == 0).next().unwrap_or(bytes);
        (!text.is_empty()).then(|| String::from_utf8_lossy(text).into_owned())
    }
}
