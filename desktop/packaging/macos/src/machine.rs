//! A program's own head (Mach-O) says for which macOS it was linked and which
//! libraries it loads. One that asks for more than there is doesn't start, and
//! nothing but the head tells that before a person tries.

use std::fmt;

/// `15.4`, or `15.4.1`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u16, pub u8, pub u8);

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self(major, minor, patch) = self;
        write!(f, "{major}.{minor}")?;
        if *patch > 0 { write!(f, ".{patch}") } else { Ok(()) }
    }
}

/// What a program asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asks {
    /// The oldest macOS it says it runs on.
    pub smallest: Version,
    /// What it loads as it starts. One it could do without isn't among them.
    pub libraries: Vec<String>,
}

const MAGIC_64: u32 = 0xfeed_facf;
const LOAD_DYLIB: u32 = 0xc;
const REEXPORT_DYLIB: u32 = 0x8000_001f;
const VERSION_MIN_MACOS: u32 = 0x24;
const BUILD_VERSION: u32 = 0x32;
const MACOS: u32 = 1;

fn number(bytes: &[u8], at: usize) -> Option<u32> {
    let bytes = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

/// `0x000f0400`: sixteen bits, eight and eight.
fn version(number: u32) -> Version {
    let [major_high, major_low, minor, patch] = number.to_be_bytes();
    Version(u16::from_be_bytes([major_high, major_low]), minor, patch)
}

impl Asks {
    pub fn of(program: &[u8]) -> Result<Self, String> {
        Self::read(program).ok_or_else(|| "it is no program for a Mac of one kind".to_owned())
    }

    fn read(program: &[u8]) -> Option<Self> {
        if number(program, 0)? != MAGIC_64 {
            return None;
        }
        let (count, mut at) = (number(program, 16)?, 32);
        let (mut smallest, mut libraries) = (None, Vec::new());
        for _ in 0..count {
            let (kind, size) = (number(program, at)?, number(program, at + 4)? as usize);
            let one = program.get(at..at.checked_add(size).filter(|_| size >= 8)?)?;
            match kind {
                BUILD_VERSION if number(one, 8)? == MACOS => smallest = Some(number(one, 12)?),
                VERSION_MIN_MACOS => smallest = Some(number(one, 8)?),
                LOAD_DYLIB | REEXPORT_DYLIB => {
                    let name = one.get(number(one, 8)? as usize..)?;
                    let name = name.split(|it| *it == 0).next()?;
                    libraries.push(String::from_utf8_lossy(name).into_owned());
                }
                _ => {}
            }
            at += size;
        }
        Some(Self { smallest: version(smallest?), libraries })
    }

    /// Why it wouldn't start on a Mac with `smallest` and nothing else on it.
    pub fn refusal(&self, smallest: Version) -> Option<String> {
        self.refusal_carrying(smallest, &[])
    }

    /// The same, the bundle carrying `carried` in its Frameworks (`@rpath/…`).
    pub fn refusal_carrying(&self, smallest: Version, carried: &[&str]) -> Option<String> {
        if self.smallest > smallest {
            return Some(format!("needs macOS {}, and the app is for {smallest}", self.smallest));
        }
        let is_carried =
            |it: &String| it.strip_prefix("@rpath/").is_some_and(|name| carried.contains(&name));
        let is_the_systems = |it: &&String| {
            !it.starts_with("/usr/lib/") && !it.starts_with("/System/Library/") && !is_carried(it)
        };
        let other = self.libraries.iter().find(is_the_systems)?;
        Some(format!("loads {other}, which no other Mac has there"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DUCKDB;

    fn program(commands: &[Vec<u8>]) -> Vec<u8> {
        let count = u32::try_from(commands.len()).unwrap();
        let mut all: Vec<u8> =
            [MAGIC_64, 0, 0, 2, count, 0, 0, 0].into_iter().flat_map(u32::to_le_bytes).collect();
        all.extend(commands.concat());
        all
    }

    fn command(kind: u32, numbers: &[u32], name: &str) -> Vec<u8> {
        let mut name = name.as_bytes().to_vec();
        name.resize(name.len().next_multiple_of(8) + 8, 0);
        let size = 8 + numbers.len() * 4 + name.len();
        let head = [kind, u32::try_from(size).unwrap()];
        let head = head.into_iter().chain(numbers.iter().copied()).flat_map(u32::to_le_bytes);
        head.chain(name).collect()
    }

    fn library(kind: u32, name: &str) -> Vec<u8> {
        command(kind, &[24, 0, 0, 0], name)
    }

    #[test]
    fn a_program_says_what_it_needs() {
        let own = command(BUILD_VERSION, &[MACOS, 0x000f_0401, 0, 0], "");
        let system = library(LOAD_DYLIB, "/usr/lib/libSystem.B.dylib");
        let asks = Asks::of(&program(&[own.clone(), system.clone()])).unwrap();
        assert_eq!(asks.smallest, Version(15, 4, 1));
        assert_eq!(asks.libraries, ["/usr/lib/libSystem.B.dylib"]);
        assert_eq!(asks.refusal(Version(15, 5, 0)), None);
        let duckdb = library(LOAD_DYLIB, "@rpath/libduckdb.dylib");
        let carries = Asks::of(&program(&[own.clone(), duckdb])).unwrap();
        assert!(carries.refusal(Version(26, 0, 0)).is_some(), "not carried");
        assert_eq!(carries.refusal_carrying(Version(26, 0, 0), &[DUCKDB]), None);
        let why = asks.refusal(Version(15, 4, 0)).unwrap();
        assert_eq!(why, "needs macOS 15.4.1, and the app is for 15.4");
        // Only on the computer it was built on.
        for name in ["@rpath/libswift_Concurrency.dylib", "/opt/homebrew/lib/libz.dylib"] {
            let asks = program(&[own.clone(), system.clone(), library(LOAD_DYLIB, name)]);
            let why = Asks::of(&asks).unwrap().refusal(Version(26, 0, 0)).unwrap();
            assert!(why.contains(name), "{why}");
        }
        // One it can do without (LC_LOAD_WEAK_DYLIB).
        let weak = library(0x8000_0018, "/opt/lib/there.dylib");
        assert_eq!(Asks::of(&program(&[own, weak])).unwrap().libraries, Vec::<String>::new());
    }

    #[test]
    fn what_is_no_program_is_refused() {
        for odd in [&b""[..], b"#!/bin/sh\n", &[0xca, 0xfe, 0xba, 0xbe, 0, 0, 0, 2]] {
            assert!(Asks::of(odd).is_err());
        }
        // One that is cut off, and one that says nothing of macOS.
        let whole = program(&[command(BUILD_VERSION, &[MACOS, 0x000f_0000, 0, 0], "")]);
        assert!(Asks::of(&whole).is_ok());
        assert!(Asks::of(&whole[..whole.len() - 1]).is_err());
        assert!(Asks::of(&program(&[])).is_err());
        let mut nothing = whole;
        nothing[36..40].fill(0);
        assert!(Asks::of(&nothing).is_err());
    }
}
