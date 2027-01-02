//! What an environment says to a few names that are known beforehand. No other entry of
//! it is even made a text, nor is its name: any may be a secret, or tell of one.

/// No value that is read is longer.
pub const LONGEST: usize = 512;

/// What Windows is told of an environment that one of Cygwin's programs gives
/// to another.
#[cfg(any(windows, test))]
const CYGWINS: [&str; 5] = ["PATH", "MSYSTEM", "SYSTEMDRIVE", "SYSTEMROOT", "WINDIR"];

/// What is said to one name.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Entry {
    #[default]
    Missing,
    Said(String),
    TooLong,
}

impl Entry {
    pub fn said(self) -> Option<String> {
        match self {
            Self::Said(said) => Some(said),
            Self::Missing | Self::TooLong => None,
        }
    }
}

/// From an environment as the system keeps it, `NAME=value` with a NUL after each. An
/// empty entry ends it. The first of a name counts.
pub fn of<const N: usize>(mut environment: &[u8], names: &[&str; N]) -> [Entry; N] {
    let mut found = [const { Entry::Missing }; N];
    while !environment.is_empty() && environment[0] != 0 {
        let end = environment.iter().position(|byte| *byte == 0).unwrap_or(environment.len());
        let (entry, rest) = environment.split_at(end);
        environment = rest.get(1..).unwrap_or(&[]);
        let said = |name: &str| entry.strip_prefix(name.as_bytes())?.strip_prefix(b"=");
        for (name, value) in names.iter().zip(&mut found) {
            let Some(said) = said(name) else { continue };
            if *value == Entry::Missing {
                *value = match said.len() <= LONGEST {
                    true => Entry::Said(String::from_utf8_lossy(said).into_owned()),
                    false => Entry::TooLong,
                };
            }
            break;
        }
    }
    found
}

/// The same of Windows' two bytes to a letter, where a name is the same in capitals.
///
/// `None` if it doesn't say: Git's programs, which are built on Cygwin, hand their
/// environment to each other in a way of their own, and all that Windows has of one is
/// [`CYGWINS`]. What else it has isn't seen.
#[cfg(any(windows, test))]
pub fn of_wide<const N: usize>(environment: &[u16], names: &[&str; N]) -> Option<[Entry; N]> {
    let mut found = [const { Entry::Missing }; N];
    let mut says = false;
    let is = |entry: &[u16], name: &str| {
        let same = |(byte, unit): (u8, &u16)| {
            u8::try_from(*unit).is_ok_and(|unit| unit.eq_ignore_ascii_case(&byte))
        };
        entry.get(name.len()) == Some(&u16::from(b'=')) && name.bytes().zip(entry).all(same)
    };
    for entry in environment.split(|unit| *unit == 0).take_while(|entry| !entry.is_empty()) {
        says = says || !CYGWINS.iter().any(|name| is(entry, name));
        for (name, value) in names.iter().zip(&mut found) {
            if !is(entry, name) {
                continue;
            }
            let said = &entry[name.len() + 1..];
            if *value == Entry::Missing {
                *value = match said.len() <= LONGEST {
                    true => Entry::Said(String::from_utf16_lossy(said)),
                    false => Entry::TooLong,
                };
            }
            break;
        }
    }
    says.then_some(found)
}
