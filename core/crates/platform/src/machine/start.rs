//! When Windows was started, as it wrote that down itself.
//!
//! None of its clocks says it. With its fast start, which is how most computers have it, a
//! shutdown ends everybody's programs and puts the system itself to sleep: the next day it
//! has the same start as the day before, and the time since then goes on. But each time a
//! computer is turned on the system writes an event, and in it how it came up: anew, by the
//! fast start, or out of hibernation. After the first two nothing of before runs; after the
//! third everything does, so such an event is passed over.
//!
//! What can't be read is not known: a log that was emptied, or that has no event so old any
//! more.

/// `Microsoft-Windows-Kernel-Boot`'s "The boot type was 0x0".
#[cfg(windows)]
const QUERY: &str = "*[System[Provider[@Name='Microsoft-Windows-Kernel-Boot'] and (EventID=27)]]";

#[derive(Debug, PartialEq, Eq)]
enum Event {
    /// Nothing of before runs. With the name that this start has.
    Started(String),
    /// Out of hibernation: everything goes on.
    Resumed,
}

/// `None` where it isn't what was expected.
fn event(xml: &str) -> Option<Event> {
    let after = |from: &str| xml.split_once(from).map(|(_, after)| after);
    let kind = after("'BootType'").or_else(|| after("\"BootType\""))?;
    let kind = kind.strip_prefix('>')?.split('<').next()?.trim();
    let kind = kind.strip_prefix("0x").unwrap_or(kind);
    match u32::from_str_radix(kind, 16).ok()? {
        0 | 1 => {
            let time = after("SystemTime=")?;
            let quote = time.chars().next().filter(|letter| matches!(letter, '\'' | '"'))?;
            let time = time[1..].split(quote).next().filter(|time| time.len() > 10)?;
            let number = after("<EventRecordID>")?.split('<').next()?;
            Some(Event::Started(format!("{time} {number}")))
        }
        2 => Some(Event::Resumed),
        _ => None,
    }
}

/// The last start, by a name that no other has. Newest first are the events that `next` has.
fn last(mut next: impl FnMut() -> Option<String>) -> Option<String> {
    /// So often a computer may have slept since.
    const MOST: usize = 500;
    for _ in 0..MOST {
        match event(&next()?)? {
            Event::Started(name) => return Some(name),
            Event::Resumed => {}
        }
    }
    None
}

#[cfg(windows)]
pub(super) use system::start;

#[cfg(windows)]
#[allow(unsafe_code, reason = "the event log has no safe wrapper")]
mod system {
    use windows::Win32::System::EventLog::{
        EVT_HANDLE, EvtClose, EvtNext, EvtQuery, EvtQueryChannelPath, EvtQueryReverseDirection,
        EvtRender, EvtRenderEventXml,
    };
    use windows::core::{HSTRING, w};

    struct Handle(EVT_HANDLE);

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: it is open, and nobody else closes it.
            let _ = unsafe { EvtClose(self.0) };
        }
    }

    pub(in crate::machine) fn start() -> Option<String> {
        let how = EvtQueryChannelPath.0 | EvtQueryReverseDirection.0;
        // SAFETY: both texts are ended by a zero, and the new handle is nobody else's.
        let events =
            unsafe { EvtQuery(None, w!("System"), &HSTRING::from(super::QUERY), how) }.ok()?;
        let events = Handle(events);
        super::last(|| next(&events))
    }

    fn next(events: &Handle) -> Option<String> {
        /// In milliseconds. They are in a file of this computer's.
        const TIME: u32 = 2_000;
        let (mut one, mut count) = ([0_isize; 1], 0);
        // SAFETY: the query is open; `one` and `count` are there to write to, and one event
        // is all that `one` has room for.
        unsafe { EvtNext(events.0, &mut one, TIME, 0, &raw mut count) }.ok()?;
        (count == 1).then(|| Handle(EVT_HANDLE(one[0]))).and_then(|event| xml(&event))
    }

    fn xml(event: &Handle) -> Option<String> {
        // Real ones have about a thousand letters.
        let mut text = vec![0_u16; 32 << 10];
        let (mut used, mut properties) = (0, 0);
        let size = size_of_val(text.as_slice()) as u32;
        let into = Some(text.as_mut_ptr().cast());
        // SAFETY: the event is open, and the buffer as large as is said.
        unsafe {
            EvtRender(
                None,
                event.0,
                EvtRenderEventXml.0,
                size,
                into,
                &raw mut used,
                &raw mut properties,
            )
        }
        .ok()?;
        let units = text.get(..used as usize / size_of::<u16>())?;
        Some(String::from_utf16_lossy(units))
    }
}

#[cfg(test)]
mod tests {
    fn xml(kind: &str, number: u32) -> String {
        format!(
            "<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System>\
             <Provider Name='Microsoft-Windows-Kernel-Boot'/><EventID>27</EventID>\
             <TimeCreated SystemTime='2026-12-27T06:30:0{number}.1234567Z'/>\
             <EventRecordID>{number}</EventRecordID></System><EventData>\
             <Data Name='BootType'>{kind}</Data><Data Name='LoadOptions'></Data></EventData></Event>"
        )
    }

    #[test]
    fn a_start_is_the_last_one_that_ended_what_was_before() {
        let last = |events: &[String]| {
            let mut events = events.iter().cloned();
            super::last(move || events.next())
        };
        let name = |number: u32| Some(format!("2026-12-27T06:30:0{number}.1234567Z {number}"));
        assert_eq!(last(&[xml("0", 7), xml("1", 6)]), name(7));
        assert_eq!(last(&[xml("0x1", 7)]), name(7), "the fast one");
        assert_eq!(last(&[xml("2", 9), xml("0x2", 8), xml("1", 7)]), name(7), "it only slept");
        assert_eq!(last(&[xml("2", 9)]), None, "the start itself is no longer there");
        assert_eq!(last(&[]), None);
        for odd in ["<Event/>", &xml("9", 1), &xml("", 1), &xml("0", 1).replace("SystemTime", "")] {
            assert_eq!(last(&[odd.to_owned(), xml("0", 7)]), None, "{odd}");
        }
    }
}
