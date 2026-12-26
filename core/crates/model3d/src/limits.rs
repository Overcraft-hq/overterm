use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::error::{Error, Result};
use crate::format::Format;
use crate::siblings::Siblings;

/// How much is read at all. A file past one of these is said, never half
/// read into memory: these come from anywhere.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    pub file_bytes: u64,
    /// STEP, IGES and BREP: exact surfaces take many times the file's size.
    pub cad_bytes: u64,
    /// Everything taken out of one archive, whatever it claims.
    pub unpacked_bytes: u64,
    pub zip_entries: usize,
    /// How deep a file's own nesting goes: XML, groups, components, layers.
    pub depth: usize,
    /// Drawn: a mesh used ten times counts ten times.
    pub triangles: usize,
    pub vertices: usize,
    pub instances: usize,
    pub parts: usize,
    pub textures: usize,
    /// A picture's longer side, scaled down to it.
    pub texture_pixels: u32,
    pub texture_bytes: usize,
    /// Files read beside its own, all of them together.
    pub sibling_files: usize,
    pub sibling_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            file_bytes: 512 << 20,
            cad_bytes: 64 << 20,
            unpacked_bytes: 1 << 30,
            zip_entries: 10_000,
            depth: 64,
            triangles: 10_000_000,
            vertices: 20_000_000,
            instances: 20_000,
            parts: 5_000,
            textures: 64,
            texture_pixels: 2048,
            texture_bytes: 256 << 20,
            sibling_files: 500,
            sibling_bytes: 1 << 30,
        }
    }
}

impl Limits {
    /// Whether a file so long is read at all.
    pub(crate) fn check_file(&self, format: Format, bytes: u64) -> Result<()> {
        let most = if format.is_cad() { self.cad_bytes } else { self.file_bytes };
        if bytes > most {
            return Err(Error::too_large(format!(
                "Too large to show here: {} files over {} aren't read.",
                format.name(),
                size(most)
            )));
        }
        Ok(())
    }

    pub(crate) fn check_triangles(&self, count: usize) -> Result<()> {
        if count > self.triangles {
            let most = grouped(self.triangles);
            return Err(Error::too_large(format!(
                "Too many triangles to show here: more than {most}."
            )));
        }
        Ok(())
    }

    pub(crate) fn check_vertices(&self, count: usize) -> Result<()> {
        if count > self.vertices {
            let most = grouped(self.vertices);
            return Err(Error::too_large(format!(
                "Too many points to show here: more than {most}."
            )));
        }
        Ok(())
    }

    pub(crate) fn check_instances(&self, count: usize) -> Result<()> {
        if count > self.instances {
            let most = grouped(self.instances);
            return Err(Error::too_large(format!(
                "Too many bodies to show here: more than {most}."
            )));
        }
        Ok(())
    }
}

/// For the way to the process that reads (`process`), in one order.
macro_rules! numbers {
    ($($name:ident),*) => {
        impl Limits {
            pub(crate) fn numbers(&self) -> [u64; [$(stringify!($name)),*].len()] {
                [$(self.$name as u64),*]
            }

            pub(crate) fn of_numbers(numbers: [u64; [$(stringify!($name)),*].len()]) -> Self {
                let [$($name),*] = numbers;
                Self { $($name: $name.try_into().unwrap_or(Default::default())),* }
            }
        }
    };
}

numbers!(
    file_bytes,
    cad_bytes,
    unpacked_bytes,
    zip_entries,
    depth,
    triangles,
    vertices,
    instances,
    parts,
    textures,
    texture_pixels,
    texture_bytes,
    sibling_files,
    sibling_bytes
);

/// 1000000 as "1,000,000", in whatever language the system is.
pub fn grouped(number: usize) -> String {
    let digits = number.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// A size as a sentence says it.
pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} bytes");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    let digits = usize::from(value < 10.0 && (value * 10.0).round() % 10.0 != 0.0);
    format!("{value:.digits$} {}", UNITS[unit])
}

/// A person's "stop", or a clock's: given as a file starts being read,
/// pressed from any thread. Clones are the same one.
#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// What a reader is given beside the file's bytes.
#[derive(Clone, Copy)]
pub struct Job<'a> {
    pub limits: &'a Limits,
    pub siblings: &'a dyn Siblings,
    pub cancel: &'a Cancel,
}

impl Job<'_> {
    /// Asked for at least every hundred thousand steps of a loop.
    pub(crate) fn check(&self) -> Result<()> {
        if self.cancel.is_cancelled() { Err(Error::stopped()) } else { Ok(()) }
    }

    /// `check`, for a loop's counter.
    pub(crate) fn every(&self, step: usize) -> Result<()> {
        if step & 0xFFFF == 0 { self.check() } else { Ok(()) }
    }
}
