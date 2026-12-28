//! Kerberos through the system's GSS-API (RFC 2744), as Swift's
//! `KafkaKerberos` reaches GSS.framework: a security context's tokens until
//! it is established, then messages wrapped and unwrapped with it. Both
//! sides are here — the initiator a client signs in with, the acceptor a
//! test's stand-in server answers with.
//!
//! The library is loaded when first asked, never linked: macOS's
//! GSS.framework (Heimdal), and on Linux MIT krb5's `libgssapi_krb5` or
//! Heimdal's `libgssapi`, so a Linux machine without Kerberos still runs
//! everything else and is told, when it signs in, that the library is
//! missing. Windows has no GSS-API (its Kerberos is SSPI): the crate is
//! empty there.
//!
//! Tickets are the system's — the default credentials cache, or the one
//! `KRB5CCNAME` names; an acceptor's keys the keytab `KRB5_KTNAME` names.
//! Nothing here reads or keeps a password.
//!
//! GSS blocks while it asks the KDC: call it from a thread that may block
//! (`spawn_blocking`), never an async executor's own.
//!
//! The crate's purpose is that C binding: its `unsafe` is here and nowhere
//! else, each block with its reason.

#![cfg(any(target_os = "macos", target_os = "linux"))]
// The crate is the binding: every block below says why it is sound.
#![allow(unsafe_code)]

use std::fmt;
use std::ptr::null_mut;

/// GSS_S_COMPLETE.
pub const COMPLETE: u32 = 0;
/// GSS_S_CONTINUE_NEEDED: the context wants another token.
pub const CONTINUE_NEEDED: u32 = 1;
/// The routine error's bits of a major status.
pub const ROUTINE_ERROR_MASK: u32 = 0x00FF_0000;
/// GSS_S_NO_CRED: no credential (no ticket).
pub const NO_CRED: u32 = 7 << 16;
/// GSS_S_CREDENTIALS_EXPIRED.
pub const CREDENTIALS_EXPIRED: u32 = 11 << 16;

/// The OIDs by their bytes — GSS compares them by value:
/// GSS_C_NT_HOSTBASED_SERVICE (1.2.840.113554.1.2.1.4), GSS_C_NT_USER_NAME
/// (…1.2.1.1), Kerberos 5 (1.2.840.113554.1.2.2).
const HOSTBASED_SERVICE: [u8; 10] = [0x2A, 0x86, 0x48, 0x86, 0xF7, 0x12, 0x01, 0x02, 0x01, 0x04];
const USER_NAME: [u8; 10] = [0x2A, 0x86, 0x48, 0x86, 0xF7, 0x12, 0x01, 0x02, 0x01, 0x01];
const KERBEROS_5: [u8; 9] = [0x2A, 0x86, 0x48, 0x86, 0xF7, 0x12, 0x01, 0x02, 0x02];

/// What went wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The system has no GSS-API library, or not all of it: why.
    Missing(String),
    /// GSS's failure: its codes, and what `gss_display_status` says of them.
    Failed { major: u32, minor: u32, said: String },
}

impl Error {
    /// No credential, or an expired one: the person has no valid ticket.
    pub fn no_credential(&self) -> bool {
        matches!(self, Error::Failed { major, .. }
            if matches!(major & ROUTINE_ERROR_MASK, NO_CRED | CREDENTIALS_EXPIRED))
    }

    /// What GSS said (the major's words, then the mechanism's), or why the
    /// library is missing.
    pub fn said(&self) -> &str {
        match self {
            Error::Missing(said) | Error::Failed { said, .. } => said,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.said())
    }
}

impl std::error::Error for Error {}

/// One step of a context: the token to send (perhaps empty), and whether
/// the context is established.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub token: Vec<u8>,
    pub done: bool,
}

/// Whether the system's GSS-API library can be loaded.
pub fn available() -> Result<(), Error> {
    ffi::api().map(|_| ())
}

/// An initiator's credential: the default ticket, or a principal's.
pub struct Credential {
    handle: ffi::Cred,
}

// SAFETY: a credential handle is an opaque pointer GSS allows any thread to
// use; this type is used by one thread at a time (`&mut` or by value).
unsafe impl Send for Credential {}

impl Credential {
    /// The ticket to initiate with: the default cache's when `principal` is
    /// `None`, else that principal's (`user@REALM`). Its lifetime is asked
    /// at once — macOS finds the ticket lazily, so without that a missing
    /// one would be said only when the first token is made.
    pub fn initiate(principal: Option<&str>) -> Result<Credential, Error> {
        let api = ffi::api()?;
        let user = principal.map(|it| Name::import(api, it, &USER_NAME)).transpose()?;
        let mut minor = 0;
        let mut handle: ffi::Cred = null_mut();
        // SAFETY: the name is live or null (the default); no mechanisms
        // asked (null set); the out pointers are valid for the call, the
        // ones not wanted null.
        let major = unsafe {
            (api.acquire_cred)(
                &mut minor,
                user.as_ref().map_or(null_mut(), |it| it.handle),
                ffi::INDEFINITE,
                null_mut(),
                ffi::INITIATE,
                &mut handle,
                null_mut(),
                null_mut(),
            )
        };
        if major != COMPLETE {
            return Err(failure(api, major, minor));
        }
        let credential = Credential { handle };
        let mut lifetime = 0;
        // SAFETY: a live credential; the lifetime written, the rest null.
        let major = unsafe {
            (api.inquire_cred)(
                &mut minor,
                credential.handle,
                null_mut(),
                &mut lifetime,
                null_mut(),
                null_mut(),
            )
        };
        if major != COMPLETE {
            return Err(failure(api, major, minor));
        }
        if lifetime == 0 {
            return Err(failure(api, CREDENTIALS_EXPIRED, 0));
        }
        Ok(credential)
    }
}

impl Drop for Credential {
    fn drop(&mut self) {
        if let Ok(api) = ffi::api() {
            let mut minor = 0;
            // SAFETY: a credential this type owns, released once.
            unsafe { (api.release_cred)(&mut minor, &mut self.handle) };
        }
    }
}

/// A GSS name, released when dropped.
struct Name {
    handle: ffi::Name,
}

impl Name {
    fn import(api: &ffi::Api, text: &str, kind: &'static [u8]) -> Result<Name, Error> {
        let mut minor = 0;
        let mut handle: ffi::Name = null_mut();
        let buffer = ffi::Buffer { length: text.len(), value: text.as_ptr().cast_mut().cast() };
        let oid = ffi::oid(kind);
        // SAFETY: the buffer points at `text`'s bytes and the OID at a
        // static, both outliving the call; GSS copies what it keeps and
        // writes neither. The name is written before it returns.
        let major = unsafe { (api.import_name)(&mut minor, &buffer, &oid, &mut handle) };
        if major != COMPLETE {
            return Err(failure(api, major, minor));
        }
        Ok(Name { handle })
    }

    /// The name as text (`user@REALM`).
    fn display(&self, api: &ffi::Api) -> Option<String> {
        let mut minor = 0;
        let mut out = ffi::Buffer::empty();
        // SAFETY: a live name; the buffer GSS fills is released by `taken`.
        let major = unsafe { (api.display_name)(&mut minor, self.handle, &mut out, null_mut()) };
        let bytes = taken(api, &mut out);
        (major == COMPLETE).then(|| String::from_utf8_lossy(&bytes).into_owned())
    }
}

impl Drop for Name {
    fn drop(&mut self) {
        if let Ok(api) = ffi::api() {
            let mut minor = 0;
            // SAFETY: a name this type owns, released once.
            unsafe { (api.release_name)(&mut minor, &mut self.handle) };
        }
    }
}

/// A security context, deleted when dropped.
struct Context {
    handle: ffi::Ctx,
}

impl Context {
    fn wrap(&self, api: &ffi::Api, message: &[u8]) -> Result<Vec<u8>, Error> {
        if self.handle.is_null() {
            return Err(Error::Failed { major: 0, minor: 0, said: "no security context".into() });
        }
        let mut minor = 0;
        let input = ffi::Buffer::of(message);
        let mut out = ffi::Buffer::empty();
        // SAFETY: a live context; the input points at `message`, which GSS
        // only reads; the output is released by `taken`. Integrity only (no
        // confidentiality asked), the default protection.
        let major =
            unsafe { (api.wrap)(&mut minor, self.handle, 0, 0, &input, null_mut(), &mut out) };
        let bytes = taken(api, &mut out);
        if major != COMPLETE {
            return Err(failure(api, major, minor));
        }
        Ok(bytes)
    }

    fn unwrap(&self, api: &ffi::Api, message: &[u8]) -> Result<Vec<u8>, Error> {
        if self.handle.is_null() {
            return Err(Error::Failed { major: 0, minor: 0, said: "no security context".into() });
        }
        let mut minor = 0;
        let input = ffi::Buffer::of(message);
        let mut out = ffi::Buffer::empty();
        // SAFETY: as `wrap`'s; the states not wanted are null.
        let major = unsafe {
            (api.unwrap)(&mut minor, self.handle, &input, &mut out, null_mut(), null_mut())
        };
        let bytes = taken(api, &mut out);
        if major != COMPLETE {
            return Err(failure(api, major, minor));
        }
        Ok(bytes)
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        if self.handle.is_null() {
            return;
        }
        if let Ok(api) = ffi::api() {
            let mut minor = 0;
            // SAFETY: a context this type owns, deleted once; no token wanted.
            unsafe { (api.delete_sec_context)(&mut minor, &mut self.handle, null_mut()) };
        }
    }
}

/// The client's side: Kerberos 5 to `service@host`, mutual authentication
/// and sequence checks asked, as Swift's.
pub struct Initiator {
    // Fields drop in order: the context before what made it.
    context: Context,
    target: Name,
    credential: Credential,
}

// SAFETY: the handles are opaque pointers GSS allows any thread to use; an
// initiator is used by one thread at a time (`&mut self`).
unsafe impl Send for Initiator {}

impl Initiator {
    /// A context to `target`, a host-based service name (`kafka@broker`).
    pub fn new(target: &str, credential: Credential) -> Result<Initiator, Error> {
        let api = ffi::api()?;
        let target = Name::import(api, target, &HOSTBASED_SERVICE)?;
        Ok(Initiator { context: Context { handle: null_mut() }, target, credential })
    }

    /// One `gss_init_sec_context`: the first with no input, then each with
    /// the server's token.
    pub fn step(&mut self, input: Option<&[u8]>) -> Result<Step, Error> {
        let api = ffi::api()?;
        let mut minor = 0;
        let buffer = input.map(ffi::Buffer::of);
        let mechanism = ffi::oid(&KERBEROS_5);
        let mut out = ffi::Buffer::empty();
        // SAFETY: the credential and name are live, owned by `self`; the
        // context handle is null the first time and GSS's after; the input
        // (or null) points at bytes only read; the mechanism OID at a
        // static; no channel bindings; the output released by `taken`.
        let major = unsafe {
            (api.init_sec_context)(
                &mut minor,
                self.credential.handle,
                &mut self.context.handle,
                self.target.handle,
                &mechanism,
                ffi::MUTUAL_FLAG | ffi::SEQUENCE_FLAG,
                0,
                null_mut(),
                buffer.as_ref().map_or(std::ptr::null(), |it| it as *const ffi::Buffer),
                null_mut(),
                &mut out,
                null_mut(),
                null_mut(),
            )
        };
        let token = taken(api, &mut out);
        match major {
            COMPLETE => Ok(Step { token, done: true }),
            CONTINUE_NEEDED => Ok(Step { token, done: false }),
            _ => Err(failure(api, major, minor)),
        }
    }

    pub fn wrap(&mut self, message: &[u8]) -> Result<Vec<u8>, Error> {
        self.context.wrap(ffi::api()?, message)
    }

    pub fn unwrap(&mut self, message: &[u8]) -> Result<Vec<u8>, Error> {
        self.context.unwrap(ffi::api()?, message)
    }
}

/// The server's side, with the keys of the keytab `KRB5_KTNAME` names (or
/// the system's): what a test's stand-in answers a client with.
pub struct Acceptor {
    context: Context,
    peer: Option<String>,
}

// SAFETY: as `Initiator`'s.
unsafe impl Send for Acceptor {}

impl Acceptor {
    pub fn new() -> Result<Acceptor, Error> {
        ffi::api()?;
        Ok(Acceptor { context: Context { handle: null_mut() }, peer: None })
    }

    /// One `gss_accept_sec_context` with the client's token.
    pub fn step(&mut self, input: &[u8]) -> Result<Step, Error> {
        let api = ffi::api()?;
        let mut minor = 0;
        let buffer = ffi::Buffer::of(input);
        let mut out = ffi::Buffer::empty();
        let mut source: ffi::Name = null_mut();
        // SAFETY: the context handle is null the first time and GSS's
        // after; the default acceptor credential (null); the input points at
        // bytes only read; no channel bindings; the client's name written
        // and owned below; the output released by `taken`; nothing else
        // wanted.
        let major = unsafe {
            (api.accept_sec_context)(
                &mut minor,
                &mut self.context.handle,
                null_mut(),
                &buffer,
                null_mut(),
                &mut source,
                null_mut(),
                &mut out,
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        let token = taken(api, &mut out);
        if !source.is_null() {
            let source = Name { handle: source };
            if major == COMPLETE {
                self.peer = source.display(api);
            }
        }
        match major {
            COMPLETE => Ok(Step { token, done: true }),
            CONTINUE_NEEDED => Ok(Step { token, done: false }),
            _ => Err(failure(api, major, minor)),
        }
    }

    /// The client's principal, once the context is established.
    pub fn peer(&self) -> Option<&str> {
        self.peer.as_deref()
    }

    pub fn wrap(&mut self, message: &[u8]) -> Result<Vec<u8>, Error> {
        self.context.wrap(ffi::api()?, message)
    }

    pub fn unwrap(&mut self, message: &[u8]) -> Result<Vec<u8>, Error> {
        self.context.unwrap(ffi::api()?, message)
    }
}

/// A buffer GSS filled, copied out and released.
fn taken(api: &ffi::Api, buffer: &mut ffi::Buffer) -> Vec<u8> {
    let bytes = if buffer.value.is_null() || buffer.length == 0 {
        Vec::new()
    } else {
        // SAFETY: GSS gives `length` bytes at `value`, valid until the
        // buffer is released below.
        unsafe { std::slice::from_raw_parts(buffer.value.cast::<u8>(), buffer.length) }.to_vec()
    };
    let mut minor = 0;
    // SAFETY: a buffer GSS filled (or left empty), released once.
    unsafe { (api.release_buffer)(&mut minor, buffer) };
    bytes
}

/// GSS's failure, with what it says of both codes; a mechanism's code 0's
/// filler left out.
fn failure(api: &ffi::Api, major: u32, minor: u32) -> Error {
    let said = [status(api, major, ffi::GSS_CODE), status(api, minor, ffi::MECH_CODE)]
        .into_iter()
        .filter(|it| !it.is_empty() && !it.starts_with("unknown mech-code 0"))
        .collect::<Vec<_>>()
        .join(": ");
    Error::Failed { major, minor, said }
}

fn status(api: &ffi::Api, code: u32, kind: i32) -> String {
    if code == 0 {
        return String::new();
    }
    let mut words = Vec::new();
    let mut context = 0;
    loop {
        let mut minor = 0;
        let mut out = ffi::Buffer::empty();
        // SAFETY: the message context is GSS's own counter; the buffer it
        // fills is released by `taken`; no mechanism named.
        let major = unsafe {
            (api.display_status)(&mut minor, code, kind, null_mut(), &mut context, &mut out)
        };
        let bytes = taken(api, &mut out);
        if major != COMPLETE {
            break;
        }
        words.push(String::from_utf8_lossy(&bytes).into_owned());
        if context == 0 || words.len() >= 4 {
            break;
        }
    }
    words.join("; ")
}

/// `gssapi.h`'s declarations this crate uses, and the library they are
/// looked up in.
mod ffi {
    use std::ffi::{CStr, c_char, c_int, c_void};
    use std::sync::OnceLock;

    use super::Error;

    pub type Name = *mut c_void;
    pub type Cred = *mut c_void;
    pub type Ctx = *mut c_void;

    pub const INDEFINITE: u32 = 0xFFFF_FFFF;
    pub const INITIATE: c_int = 1;
    pub const MUTUAL_FLAG: u32 = 2;
    pub const SEQUENCE_FLAG: u32 = 8;
    pub const GSS_CODE: c_int = 1;
    pub const MECH_CODE: c_int = 2;

    /// `gss_buffer_desc`.
    #[repr(C)]
    pub struct Buffer {
        pub length: usize,
        pub value: *mut c_void,
    }

    impl Buffer {
        pub fn empty() -> Buffer {
            Buffer { length: 0, value: std::ptr::null_mut() }
        }

        /// Bytes GSS only reads.
        pub fn of(bytes: &[u8]) -> Buffer {
            Buffer { length: bytes.len(), value: bytes.as_ptr().cast_mut().cast() }
        }
    }

    /// `gss_OID_desc` — packed to two bytes in Apple's header on Intel
    /// (MIT's old layout), so the pointer comes right after the length
    /// there; natural on Apple silicon and Linux.
    #[cfg_attr(all(target_os = "macos", target_arch = "x86_64"), repr(C, packed(2)))]
    #[cfg_attr(not(all(target_os = "macos", target_arch = "x86_64")), repr(C))]
    pub struct Oid {
        pub length: u32,
        pub elements: *mut c_void,
    }

    /// An OID over static bytes GSS only reads.
    pub fn oid(bytes: &'static [u8]) -> Oid {
        Oid { length: bytes.len() as u32, elements: bytes.as_ptr().cast_mut().cast() }
    }

    type ImportName = unsafe extern "C" fn(*mut u32, *const Buffer, *const Oid, *mut Name) -> u32;
    type AcquireCred = unsafe extern "C" fn(
        *mut u32,
        Name,
        u32,
        *mut c_void,
        c_int,
        *mut Cred,
        *mut c_void,
        *mut u32,
    ) -> u32;
    type InquireCred =
        unsafe extern "C" fn(*mut u32, Cred, *mut Name, *mut u32, *mut c_int, *mut c_void) -> u32;
    type InitSecContext = unsafe extern "C" fn(
        *mut u32,
        Cred,
        *mut Ctx,
        Name,
        *const Oid,
        u32,
        u32,
        *mut c_void,
        *const Buffer,
        *mut c_void,
        *mut Buffer,
        *mut u32,
        *mut u32,
    ) -> u32;
    type AcceptSecContext = unsafe extern "C" fn(
        *mut u32,
        *mut Ctx,
        Cred,
        *const Buffer,
        *mut c_void,
        *mut Name,
        *mut c_void,
        *mut Buffer,
        *mut u32,
        *mut u32,
        *mut Cred,
    ) -> u32;
    type Wrap = unsafe extern "C" fn(
        *mut u32,
        Ctx,
        c_int,
        u32,
        *const Buffer,
        *mut c_int,
        *mut Buffer,
    ) -> u32;
    type Unwrap = unsafe extern "C" fn(
        *mut u32,
        Ctx,
        *const Buffer,
        *mut Buffer,
        *mut c_int,
        *mut u32,
    ) -> u32;
    type ReleaseBuffer = unsafe extern "C" fn(*mut u32, *mut Buffer) -> u32;
    type ReleaseName = unsafe extern "C" fn(*mut u32, *mut Name) -> u32;
    type ReleaseCred = unsafe extern "C" fn(*mut u32, *mut Cred) -> u32;
    type DeleteSecContext = unsafe extern "C" fn(*mut u32, *mut Ctx, *mut Buffer) -> u32;
    type DisplayStatus =
        unsafe extern "C" fn(*mut u32, u32, c_int, *const Oid, *mut u32, *mut Buffer) -> u32;
    type DisplayName = unsafe extern "C" fn(*mut u32, Name, *mut Buffer, *mut c_void) -> u32;

    /// The library's functions this crate calls.
    pub struct Api {
        pub import_name: ImportName,
        pub acquire_cred: AcquireCred,
        pub inquire_cred: InquireCred,
        pub init_sec_context: InitSecContext,
        pub accept_sec_context: AcceptSecContext,
        pub wrap: Wrap,
        pub unwrap: Unwrap,
        pub release_buffer: ReleaseBuffer,
        pub release_name: ReleaseName,
        pub release_cred: ReleaseCred,
        pub delete_sec_context: DeleteSecContext,
        pub display_status: DisplayStatus,
        pub display_name: DisplayName,
    }

    #[cfg(target_os = "macos")]
    const LIBRARIES: &[&CStr] = &[c"/System/Library/Frameworks/GSS.framework/GSS"];
    #[cfg(target_os = "linux")]
    const LIBRARIES: &[&CStr] =
        &[c"libgssapi_krb5.so.2", c"libgssapi_krb5.so", c"libgssapi.so.3", c"libgssapi.so"];

    /// The library, loaded once and never unloaded.
    pub fn api() -> Result<&'static Api, Error> {
        static API: OnceLock<Result<Api, Error>> = OnceLock::new();
        API.get_or_init(load).as_ref().map_err(Clone::clone)
    }

    fn load() -> Result<Api, Error> {
        let library = LIBRARIES
            .iter()
            .find_map(|name| {
                // SAFETY: a NUL-terminated name; the handle is kept for the
                // process's life (never closed), so every symbol stays valid.
                let handle =
                    unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
                (!handle.is_null()).then_some(handle)
            })
            .ok_or_else(|| {
                Error::Missing(format!(
                    "the system's GSS-API library isn't here ({}){}",
                    LIBRARIES.iter().map(|it| it.to_string_lossy()).collect::<Vec<_>>().join(", "),
                    if cfg!(target_os = "linux") {
                        " — install MIT Kerberos's (libgssapi-krb5-2, krb5-libs)"
                    } else {
                        ""
                    }
                ))
            })?;
        let symbol = |name: &CStr| -> Result<*mut c_void, Error> {
            // SAFETY: a live handle and a NUL-terminated name.
            let found = unsafe { libc::dlsym(library, name.as_ptr() as *const c_char) };
            if found.is_null() {
                Err(Error::Missing(format!(
                    "the system's GSS-API library has no {}",
                    name.to_string_lossy()
                )))
            } else {
                Ok(found)
            }
        };
        // SAFETY: each symbol is the RFC 2744 function of that name, whose C
        // signature the type it is cast to spells; a function pointer and a
        // data pointer have one size on the systems this crate builds for.
        unsafe {
            Ok(Api {
                import_name: std::mem::transmute::<*mut c_void, ImportName>(symbol(
                    c"gss_import_name",
                )?),
                acquire_cred: std::mem::transmute::<*mut c_void, AcquireCred>(symbol(
                    c"gss_acquire_cred",
                )?),
                inquire_cred: std::mem::transmute::<*mut c_void, InquireCred>(symbol(
                    c"gss_inquire_cred",
                )?),
                init_sec_context: std::mem::transmute::<*mut c_void, InitSecContext>(symbol(
                    c"gss_init_sec_context",
                )?),
                accept_sec_context: std::mem::transmute::<*mut c_void, AcceptSecContext>(symbol(
                    c"gss_accept_sec_context",
                )?),
                wrap: std::mem::transmute::<*mut c_void, Wrap>(symbol(c"gss_wrap")?),
                unwrap: std::mem::transmute::<*mut c_void, Unwrap>(symbol(c"gss_unwrap")?),
                release_buffer: std::mem::transmute::<*mut c_void, ReleaseBuffer>(symbol(
                    c"gss_release_buffer",
                )?),
                release_name: std::mem::transmute::<*mut c_void, ReleaseName>(symbol(
                    c"gss_release_name",
                )?),
                release_cred: std::mem::transmute::<*mut c_void, ReleaseCred>(symbol(
                    c"gss_release_cred",
                )?),
                delete_sec_context: std::mem::transmute::<*mut c_void, DeleteSecContext>(symbol(
                    c"gss_delete_sec_context",
                )?),
                display_status: std::mem::transmute::<*mut c_void, DisplayStatus>(symbol(
                    c"gss_display_status",
                )?),
                display_name: std::mem::transmute::<*mut c_void, DisplayName>(symbol(
                    c"gss_display_name",
                )?),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Apple's header packs `gss_OID_desc` to two bytes on Intel: the
    /// pointer at 4 there, at 8 elsewhere.
    #[test]
    fn an_oid_is_laid_out_as_the_header_has_it() {
        let offset = std::mem::offset_of!(ffi::Oid, elements);
        let intel_mac = cfg!(all(target_os = "macos", target_arch = "x86_64"));
        assert_eq!(offset, if intel_mac { 4 } else { 8 });
    }

    #[test]
    fn no_ticket_is_told_from_other_failures() {
        let failed = |major| Error::Failed { major, minor: 0, said: String::new() };
        assert!(failed(NO_CRED).no_credential());
        assert!(failed(CREDENTIALS_EXPIRED).no_credential());
        assert!(!failed(13 << 16).no_credential());
        assert!(!Error::Missing("gone".into()).no_credential());
    }

    /// macOS always has GSS.framework; its words for a status come back.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_framework_loads_and_says_a_status() {
        available().expect("GSS.framework");
        let api = ffi::api().unwrap();
        let Error::Failed { said, .. } = failure(api, NO_CRED, 0) else { panic!() };
        assert!(!said.is_empty());
    }

    /// A host-based service name imports and is released.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_service_name_imports_and_is_released() {
        let api = ffi::api().unwrap();
        let name = Name::import(api, "kafka@nowhere.invalid", &HOSTBASED_SERVICE).expect("a name");
        drop(name);
    }
}
