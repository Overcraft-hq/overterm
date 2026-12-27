//! The room on a disk: how much, whether it is low, and what is said when a
//! command failed for want of it. Nothing is ever cleaned because of it.

use std::collections::HashSet;

use crate::text;

/// The room on one disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Space {
    /// What the system would let the person have. On macOS with what it would
    /// clear for them: said "available", never "free".
    pub available: u64,
    pub total: u64,
    /// Without what the system would clear, where it tells the two apart.
    pub plain: Option<u64>,
}

impl Space {
    /// What the system would clear, from a gigabyte on: the two figures move
    /// by hundreds of megabytes by themselves.
    pub fn purgeable(&self) -> Option<u64> {
        self.plain.and_then(|plain| self.available.checked_sub(plain)).filter(|more| *more > GB)
    }

    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.available)
    }

    /// What is used and isn't among what Overterm has listed: not read, only
    /// what is left of the sum.
    pub fn elsewhere(&self, listed: u64) -> u64 {
        self.used().saturating_sub(listed)
    }

    /// From 0 to 1.
    pub fn used_share(&self) -> f64 {
        if self.total == 0 { 0.0 } else { self.used() as f64 / self.total as f64 }
    }

    /// `42.1 GB available of 494.4 GB, about 3 GB of it purgeable`
    pub fn said(&self) -> String {
        let mut said =
            format!("{} available of {}", text::size(self.available), text::size(self.total));
        if let Some(purgeable) = self.purgeable() {
            said.push_str(&format!(", about {} of it purgeable", text::size(purgeable)));
        }
        said
    }
}

const GB: u64 = 1_000_000_000;

/// A disk, as the system calls it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Volume {
    /// The number that its files' identities have.
    pub id: u64,
    /// `Macintosh HD`, `/home`, `Data (D:)`.
    pub name: Option<String>,
    pub space: Space,
    /// What a download that can wait may have (macOS).
    pub patient: Option<u64>,
}

impl Volume {
    /// `Macintosh HD: 40 GB available of 994 GB`.
    pub fn said(&self) -> String {
        let name = self.name.as_deref().map(|name| format!("{}: ", text::shown(name)));
        name.unwrap_or_default() + &self.space.said()
    }
}

/// When room is low: `disk.lowSpaceGB`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    pub gigabytes: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Level {
    #[default]
    Enough,
    Low,
    /// Under half the line.
    Critical,
}

impl Line {
    fn bytes(self) -> u64 {
        // A setting of nonsense is a line of 0: never low.
        (self.gigabytes.max(0.0) * GB as f64) as u64
    }

    pub fn level(self, available: u64) -> Level {
        let line = self.bytes();
        if available < line / 2 {
            Level::Critical
        } else if available < line {
            Level::Low
        } else {
            Level::Enough
        }
    }
}

/// The disks under the line, each told of once: again only after it was above.
#[derive(Debug, Clone, Default)]
pub struct Crossings {
    under: HashSet<u64>,
}

impl Crossings {
    /// Those that went under just now. A disk that isn't among these any more
    /// isn't under the line either.
    pub fn update(&mut self, volumes: &[Volume], line: Line) -> Vec<Volume> {
        let is_low = |volume: &&Volume| line.level(volume.space.available) != Level::Enough;
        let under: Vec<&Volume> = volumes.iter().filter(is_low).collect();
        let new = under.iter().filter(|volume| !self.under.contains(&volume.id));
        let new = new.map(|volume| (*volume).clone()).collect();
        self.under = under.iter().map(|volume| volume.id).collect();
        new
    }
}

/// What the person is told when a disk crosses the line: title and text.
pub fn notice(volume: &Volume, line: Line) -> (String, String) {
    let name = volume.name.as_deref().map_or("your disk".to_owned(), text::shown);
    let body = format!(
        "{} available — under {} GB. The Disk page shows what could go; nothing is cleaned on its own.",
        text::size(volume.space.available),
        line.gigabytes
    );
    (format!("Low disk: {name}"), body)
}

/// Less than this, and a command that failed failed for it.
const NEXT_TO_NOTHING: u64 = GB;
/// So many of a screen's last lines are looked at.
const LINES: usize = 40;

/// A command failed because the disk is full: there is next to nothing left,
/// or its last lines say so. The screen is read for nothing else.
pub fn failed_for_room(
    exit: Option<i32>,
    available: Option<u64>,
    screen: impl FnOnce() -> Option<String>,
) -> bool {
    if exit.is_none_or(|exit| exit == 0) {
        return false;
    }
    available.is_some_and(|available| available < NEXT_TO_NOTHING)
        || screen().is_some_and(|screen| says_full(&screen))
}

/// The words of the systems and of the tools that run on them.
pub fn says_full(screen: &str) -> bool {
    const WORDS: [&str; 7] = [
        "no space left on device",
        "enospc",
        "errno 28",
        "not enough space on the disk",
        "disk full",
        "os error 112",
        "disk quota exceeded",
    ];
    // Blank rows, and rows of NULs, lie under what was printed.
    let is_blank = |line: &&str| line.chars().all(|c| c.is_whitespace() || c == '\0');
    screen.lines().rev().filter(|line| !is_blank(line)).take(LINES).any(|line| {
        let line = line.to_lowercase();
        WORDS.iter().any(|words| line.contains(words))
    })
}

/// `disk full — 180 MB`, for a pane's header; with `available`, for its tab.
pub fn full(available: Option<u64>, is_long: bool) -> String {
    match available {
        Some(bytes) => {
            format!("disk full — {}{}", text::size(bytes), if is_long { " available" } else { "" })
        }
        None => "disk full".to_owned(),
    }
}

/// A pane whose command failed for want of room, until there is some.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    pub volume: u64,
    /// What there was when it failed.
    pub available: Option<u64>,
}

impl Mark {
    /// There is room again: above the line, and a gigabyte more than when it
    /// failed. It may have failed with room to spare, for a quota's sake or on
    /// a container's own disk: then it stays until that grows.
    pub fn is_over(&self, volumes: &[Volume], line: Line) -> bool {
        let enough = line.bytes().max(self.available.unwrap_or(0) + NEXT_TO_NOTHING);
        let volume = volumes.iter().find(|volume| volume.id == self.volume);
        volume.is_some_and(|volume| volume.space.available >= enough)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: Line = Line { gigabytes: 10.0 };

    fn volume(id: u64, available: u64) -> Volume {
        let space = Space { available, total: 500 * GB, plain: None };
        Volume { id, name: Some("Data".to_owned()), space, patient: None }
    }

    #[test]
    fn the_room_is_said_with_what_could_be_cleared() {
        let mut space = Space {
            available: 42_100_000_000,
            total: 494_400_000_000,
            plain: Some(39_100_000_000),
        };
        assert_eq!(space.said(), "42.1 GB available of 494.4 GB, about 3 GB of it purgeable");
        space.plain = Some(41_500_000_000);
        assert_eq!(space.said(), "42.1 GB available of 494.4 GB");
        assert_eq!(volume(1, 8 * GB).said(), "Data: 8 GB available of 500 GB");
        assert!((volume(1, 8 * GB).space.used_share() - 0.984).abs() < 1e-9);
        assert_eq!(Space::default().used_share(), 0.0);
    }

    #[test]
    fn low_is_under_the_line_and_critical_under_half_of_it() {
        assert_eq!(LINE.level(20 * GB), Level::Enough);
        assert_eq!(LINE.level(8 * GB), Level::Low);
        assert_eq!(LINE.level(4 * GB), Level::Critical);
        assert_eq!(Line { gigabytes: f64::NAN }.level(0), Level::Enough);
        assert_eq!(Line { gigabytes: -3.0 }.level(0), Level::Enough);
    }

    #[test]
    fn a_crossing_is_told_once() {
        let mut crossings = Crossings::default();
        let mut told = |of: &[(u64, u64)]| {
            let volumes: Vec<_> = of.iter().map(|(id, gb)| volume(*id, gb * GB)).collect();
            let new = crossings.update(&volumes, LINE);
            new.iter().map(|volume| volume.id).collect::<Vec<_>>()
        };
        assert!(told(&[(1, 20)]).is_empty());
        assert_eq!(told(&[(1, 8)]), [1]);
        assert!(told(&[(1, 3)]).is_empty(), "still under");
        assert!(told(&[(1, 20)]).is_empty());
        assert_eq!(told(&[(1, 8), (7, 1)]), [1, 7], "each disk for itself");
        assert!(told(&[(1, 8)]).is_empty());
        assert_eq!(told(&[(1, 8), (7, 1)]), [7], "it was gone in between");
        let (title, body) = notice(&volume(1, 8 * GB), LINE);
        assert_eq!(title, "Low disk: Data");
        assert!(body.starts_with("8 GB available — under 10 GB. "), "{body}");
    }

    #[test]
    fn a_failure_is_the_disks_only_when_the_figure_or_the_screen_says_so() {
        let mut read = 0;
        let mut says = |exit, available, words: &str| {
            failed_for_room(exit, available, || {
                read += 1;
                Some(words.to_owned())
            })
        };
        let full = "npm ERR! ENOSPC: no space left on device, write";
        assert!(!says(Some(0), Some(1), full), "it went well");
        assert!(!says(None, Some(1), full));
        assert!(says(Some(1), Some(GB / 2), full));
        assert!(says(Some(1), Some(50 * GB), full));
        assert!(says(Some(1), None, full));
        assert!(!says(Some(2), Some(50 * GB), "error: tests failed"));
        assert_eq!(read, 3, "the screen only when the figure doesn't say it");
    }

    #[test]
    fn the_words_are_found_above_a_screens_blank_rows() {
        assert!(says_full("OSError: [Errno 28] No space left on device"));
        assert!(says_full("error: There is not enough space on the disk. (os error 112)"));
        let blank = format!("{}\n", " ".repeat(80)).repeat(60);
        assert!(says_full(&format!("$ npm ci\nnpm ERR! ENOSPC\n{blank}")));
        assert!(says_full(&format!("No space left on device\n{}", "\0\0\n".repeat(60))));
        let since = "$ ls\n".repeat(60);
        assert!(!says_full(&format!("No space left on device\n{since}")), "long ago");
        assert_eq!(full(Some(180_000_000), false), "disk full — 180 MB");
        assert_eq!(full(Some(180_000_000), true), "disk full — 180 MB available");
    }

    #[test]
    fn a_mark_goes_when_there_is_room_again() {
        let mark = Mark { volume: 1, available: Some(180_000_000) };
        assert!(!mark.is_over(&[volume(1, 5 * GB)], LINE));
        assert!(mark.is_over(&[volume(1, 12 * GB)], LINE));
        assert!(!mark.is_over(&[volume(2, 12 * GB)], LINE), "another disk's room");
        let quota = Mark { volume: 1, available: Some(40 * GB) };
        assert!(!quota.is_over(&[volume(1, 40 * GB)], LINE), "there was room when it failed");
        assert!(quota.is_over(&[volume(1, 41 * GB)], LINE));
    }
}
