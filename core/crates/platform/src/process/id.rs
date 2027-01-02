use std::fmt;
use std::str::FromStr;

/// One process, and no other: its number and when it started, since numbers
/// are used again. Its text (`<pid>.<start>.<boot>`) can be kept in a file
/// and read by the app's next run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProcessId {
    pub(crate) pid: u32,
    /// In the system's own measure: only compared.
    pub(crate) start: u64,
    /// Which run of the system `start` counts from, where it counts from the
    /// system's start (Linux). 0 where the start is a date.
    pub(crate) boot: u64,
}

impl ProcessId {
    pub fn pid(&self) -> u32 {
        self.pid
    }
}

impl fmt::Display for ProcessId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{:x}", self.pid, self.start, self.boot)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("not a process's id")]
pub struct NotAProcessId;

impl FromStr for ProcessId {
    type Err = NotAProcessId;

    fn from_str(text: &str) -> Result<Self, NotAProcessId> {
        let mut parts = text.split('.');
        let mut next = || parts.next().ok_or(NotAProcessId);
        let (pid, start, boot) = (next()?, next()?, next()?);
        if parts.next().is_some() {
            return Err(NotAProcessId);
        }
        let pid = pid.parse().map_err(|_| NotAProcessId)?;
        // 0 and 1 are never ours, and a negative number means a group.
        if !(2..=i32::MAX as u32).contains(&pid) {
            return Err(NotAProcessId);
        }
        Ok(Self {
            pid,
            start: start.parse().map_err(|_| NotAProcessId)?,
            boot: u64::from_str_radix(boot, 16).map_err(|_| NotAProcessId)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_is_read_back_from_its_text() {
        let id = ProcessId { pid: 4711, start: 1_766_755_200_123_456, boot: 0xfeed };
        assert_eq!(id.to_string().parse(), Ok(id));
    }

    #[test]
    fn a_text_that_names_no_process_is_refused() {
        for text in [
            "",
            "4711",
            "4711.5",
            "4711.5.x!",
            "4711.5.0.1",
            "-4711.5.0",
            "0.5.0",
            "1.5.0",
            "4294967295.5.0",
        ] {
            assert_eq!(text.parse::<ProcessId>(), Err(NotAProcessId), "{text}");
        }
    }
}
