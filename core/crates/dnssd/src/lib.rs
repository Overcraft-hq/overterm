//! macOS's system resolver through dnssd (`dns_sd.h`, in libSystem), as
//! Swift's `MongoSRV.query` asks it: `DNSServiceQueryRecord`, its socket
//! polled and its results processed until it has said all it has at once,
//! or the time given passes. It is the resolver every Mac program gets, so a
//! VPN's split DNS and the other scoped resolvers `scutil --dns` lists are
//! followed — the servers in `/etc/resolv.conf` alone miss them.
//!
//! The crate's purpose is that C binding: its `unsafe` is here and nowhere
//! else, each block with its reason. On other systems it is empty.

#![cfg(target_os = "macos")]
// The crate is the binding: every block below says why it is sound.
#![allow(unsafe_code)]

use std::ffi::{CString, c_char, c_int, c_void};
use std::time::{Duration, Instant};

/// A record type: SRV.
pub const SRV: u16 = 33;
/// A record type: TXT.
pub const TXT: u16 = 16;

/// What dnssd answered for one question.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    /// Each record's rdata, as the record has it (names in it uncompressed).
    pub records: Vec<Vec<u8>>,
    /// Why there are none, when dnssd said: "no such record", or its error.
    pub error: Option<String>,
}

/// `name`'s records of `kind` in class IN, waited for up to `wait` on the
/// calling thread. Err only when the question couldn't be asked.
pub fn query(name: &str, kind: u16, wait: Duration) -> Result<Answer, String> {
    let fullname = CString::new(name)
        .map_err(|_| format!("Couldn't ask DNS for {name}: the name holds a NUL."))?;
    let mut answers = Answers { asked: kind, ..Answers::default() };
    let mut service: ffi::DNSServiceRef = std::ptr::null_mut();
    // SAFETY: `service` is written by dnssd before it returns; `fullname`
    // is a NUL-terminated string that outlives the call; `reply` matches
    // `DNSServiceQueryRecordReply`; the context points at `answers`, which
    // outlives every callback: dnssd calls back only from
    // `DNSServiceProcessResult` below, and the ref is deallocated before
    // `answers` goes out of scope.
    let started = unsafe {
        ffi::DNSServiceQueryRecord(
            &mut service,
            ffi::FLAGS_RETURN_INTERMEDIATES,
            0,
            fullname.as_ptr(),
            kind,
            ffi::CLASS_IN,
            reply,
            (&raw mut answers).cast(),
        )
    };
    if started != ffi::NO_ERROR || service.is_null() {
        return Err(format!("Couldn't ask DNS for {name} (dnssd error {started})."));
    }
    let service = Service(service);
    // SAFETY: a live ref from a successful `DNSServiceQueryRecord`.
    let socket = unsafe { ffi::DNSServiceRefSockFD(service.0) };
    let deadline = Instant::now() + wait;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        let mut poller = libc::pollfd { fd: socket, events: libc::POLLIN, revents: 0 };
        let milliseconds = c_int::try_from(left.as_millis().max(1)).unwrap_or(c_int::MAX);
        // SAFETY: one `pollfd`, valid for the call.
        let ready = unsafe { libc::poll(&mut poller, 1, milliseconds) };
        if ready <= 0 {
            break;
        }
        // SAFETY: a live ref; its callback writes `answers` through the
        // context given above, on this thread, within this call.
        if unsafe { ffi::DNSServiceProcessResult(service.0) } != ffi::NO_ERROR {
            break;
        }
        if (answers.error.is_some() || !answers.records.is_empty()) && !answers.more {
            break;
        }
    }
    drop(service);
    if answers.records.is_empty() && answers.error.is_none() && Instant::now() >= deadline {
        return Ok(Answer {
            records: Vec::new(),
            error: Some(format!("no answer in {} s", wait.as_secs())),
        });
    }
    Ok(Answer { records: answers.records, error: answers.error })
}

#[derive(Default)]
struct Answers {
    asked: u16,
    records: Vec<Vec<u8>>,
    error: Option<String>,
    more: bool,
}

/// The query's ref, deallocated once.
struct Service(ffi::DNSServiceRef);

impl Drop for Service {
    fn drop(&mut self) {
        // SAFETY: a live ref from a successful `DNSServiceQueryRecord`,
        // deallocated only here; no callback comes after it.
        unsafe { ffi::DNSServiceRefDeallocate(self.0) }
    }
}

/// What dnssd's error says, in words.
fn words(error: i32) -> String {
    if error == ffi::NO_SUCH_RECORD || error == ffi::NO_SUCH_NAME {
        "no such record".into()
    } else {
        format!("dnssd error {error}")
    }
}

#[allow(clippy::too_many_arguments)]
extern "C" fn reply(
    _service: ffi::DNSServiceRef,
    flags: u32,
    _interface: u32,
    error: i32,
    _fullname: *const c_char,
    kind: u16,
    _class: u16,
    length: u16,
    data: *const c_void,
    _ttl: u32,
    context: *mut c_void,
) {
    if context.is_null() {
        return;
    }
    // SAFETY: the context is the `Answers` `query` passed, alive and not
    // otherwise borrowed while `DNSServiceProcessResult` runs.
    let answers = unsafe { &mut *context.cast::<Answers>() };
    answers.more = flags & ffi::FLAGS_MORE_COMING != 0;
    if error != ffi::NO_ERROR {
        answers.error = Some(words(error));
        return;
    }
    // ReturnIntermediates brings a CNAME on the way too: only the kind asked.
    if flags & ffi::FLAGS_ADD == 0 || data.is_null() || length == 0 || kind != answers.asked {
        return;
    }
    // SAFETY: dnssd gives `length` bytes of rdata at `data`, valid for the
    // callback; they are copied before it returns.
    let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), usize::from(length)) };
    answers.records.push(bytes.to_vec());
}

/// `dns_sd.h`'s declarations this crate uses.
mod ffi {
    use std::ffi::{c_char, c_int, c_void};

    pub type DNSServiceRef = *mut c_void;

    pub type QueryRecordReply = extern "C" fn(
        DNSServiceRef,
        u32,
        u32,
        i32,
        *const c_char,
        u16,
        u16,
        u16,
        *const c_void,
        u32,
        *mut c_void,
    );

    pub const NO_ERROR: i32 = 0;
    pub const NO_SUCH_NAME: i32 = -65538;
    pub const NO_SUCH_RECORD: i32 = -65554;
    pub const FLAGS_MORE_COMING: u32 = 0x1;
    pub const FLAGS_ADD: u32 = 0x2;
    pub const FLAGS_RETURN_INTERMEDIATES: u32 = 0x1000;
    pub const CLASS_IN: u16 = 1;

    // In libSystem (libsystem_dnssd), which every program links.
    unsafe extern "C" {
        pub fn DNSServiceQueryRecord(
            service: *mut DNSServiceRef,
            flags: u32,
            interface: u32,
            fullname: *const c_char,
            rrtype: u16,
            rrclass: u16,
            reply: QueryRecordReply,
            context: *mut c_void,
        ) -> i32;
        pub fn DNSServiceRefSockFD(service: DNSServiceRef) -> c_int;
        pub fn DNSServiceProcessResult(service: DNSServiceRef) -> i32;
        pub fn DNSServiceRefDeallocate(service: DNSServiceRef);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_are_said() {
        assert_eq!(words(ffi::NO_SUCH_RECORD), "no such record");
        assert_eq!(words(ffi::NO_SUCH_NAME), "no such record");
        assert_eq!(words(-65537), "dnssd error -65537");
    }

    #[test]
    fn a_name_with_a_nul_is_refused_before_asking() {
        let said = query("a\0b", SRV, Duration::from_secs(1)).expect_err("refused");
        assert!(said.contains("NUL"), "{said}");
    }

    /// `localhost` is answered on this Mac (mDNSResponder reads
    /// /etc/hosts): nothing is sent on the network.
    #[test]
    fn localhost_is_answered_by_the_system_resolver() {
        let answer = query("localhost", 1, Duration::from_secs(5)).expect("asked");
        assert!(answer.records.contains(&vec![127, 0, 0, 1]), "{answer:?}");
    }
}
