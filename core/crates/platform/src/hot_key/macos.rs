#![allow(unsafe_code, reason = "Carbon's is a C interface")]

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::{Mutex, OnceLock, PoisonError};

use super::{HotKey, Pressed, Refused, mac_key_code};

type OSStatus = i32;
type Ref = *mut c_void;
type Handler = extern "C" fn(Ref, Ref, Ref) -> OSStatus;

#[repr(C)]
#[derive(Clone, Copy)]
struct EventHotKeyID {
    signature: u32,
    id: u32,
}

#[repr(C)]
struct EventTypeSpec {
    class: u32,
    kind: u32,
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> Ref;
    fn InstallEventHandler(
        target: Ref,
        handler: Handler,
        count: usize,
        types: *const EventTypeSpec,
        user_data: Ref,
        installed: *mut Ref,
    ) -> OSStatus;
    fn RegisterEventHotKey(
        code: u32,
        modifiers: u32,
        id: EventHotKeyID,
        target: Ref,
        options: u32,
        registered: *mut Ref,
    ) -> OSStatus;
    fn UnregisterEventHotKey(registered: Ref) -> OSStatus;
    fn GetEventParameter(
        event: Ref,
        name: u32,
        wanted: u32,
        actual: *mut u32,
        size: usize,
        actual_size: *mut usize,
        data: *mut c_void,
    ) -> OSStatus;
}

const KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
const HOT_KEY_PRESSED: u32 = 5;
const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");
const HOT_KEY_ID: u32 = u32::from_be_bytes(*b"hkid");
/// 'OVTC'.
const SIGNATURE: u32 = u32::from_be_bytes(*b"OVTC");
/// Without it Carbon registers a key another app holds, and the clash is never known.
const EXCLUSIVE: u32 = 1;
const EXISTS: OSStatus = -9878;

const COMMAND: u32 = 0x100;
const SHIFT: u32 = 0x200;
const OPTION: u32 = 0x800;
const CONTROL: u32 = 0x1000;

/// What each key taken does, by its id.
fn actions() -> &'static Mutex<HashMap<u32, Pressed>> {
    static ACTIONS: OnceLock<Mutex<HashMap<u32, Pressed>>> = OnceLock::new();
    ACTIONS.get_or_init(Mutex::default)
}

/// The one handler for every key, installed with the first.
fn installed() -> bool {
    static INSTALLED: OnceLock<bool> = OnceLock::new();
    *INSTALLED.get_or_init(|| {
        let spec = EventTypeSpec { class: KEYBOARD, kind: HOT_KEY_PRESSED };
        let mut handler: Ref = std::ptr::null_mut();
        // SAFETY: the spec and the handler outlive the call; the handler stays
        // for the life of the app.
        let status = unsafe {
            InstallEventHandler(
                GetApplicationEventTarget(),
                pressed,
                1,
                &raw const spec,
                std::ptr::null_mut(),
                &raw mut handler,
            )
        };
        status == 0
    })
}

extern "C" fn pressed(_: Ref, event: Ref, _: Ref) -> OSStatus {
    let mut id = EventHotKeyID { signature: 0, id: 0 };
    // SAFETY: Carbon's event, read into a value of the size it says.
    let status = unsafe {
        GetEventParameter(
            event,
            DIRECT_OBJECT,
            HOT_KEY_ID,
            std::ptr::null_mut(),
            std::mem::size_of::<EventHotKeyID>(),
            std::ptr::null_mut(),
            (&raw mut id).cast(),
        )
    };
    if status != 0 || id.signature != SIGNATURE {
        return status;
    }
    let action = actions().lock().unwrap_or_else(PoisonError::into_inner).get(&id.id).cloned();
    if let Some(action) = action {
        action();
    }
    0
}

pub(super) struct Taken {
    registered: Ref,
    id: u32,
}

pub(super) fn register(key: &HotKey, action: Pressed) -> Result<Taken, Refused> {
    let code = mac_key_code(&key.key).ok_or(Refused::Unusable)?;
    if !installed() {
        return Err(Refused::Taken(EXISTS));
    }
    let modifiers =
        [(key.command, COMMAND), (key.shift, SHIFT), (key.option, OPTION), (key.control, CONTROL)]
            .into_iter()
            .filter(|(held, _)| *held)
            .fold(0, |all, (_, bit)| all | bit);
    static NEXT: Mutex<u32> = Mutex::new(1);
    let id = {
        let mut next = NEXT.lock().unwrap_or_else(PoisonError::into_inner);
        *next += 1;
        *next
    };
    actions().lock().unwrap_or_else(PoisonError::into_inner).insert(id, action);
    let mut registered: Ref = std::ptr::null_mut();
    // SAFETY: plain values in; the reference out is given back by `Taken`.
    let status = unsafe {
        RegisterEventHotKey(
            code,
            modifiers,
            EventHotKeyID { signature: SIGNATURE, id },
            GetApplicationEventTarget(),
            EXCLUSIVE,
            &raw mut registered,
        )
    };
    if status != 0 || registered.is_null() {
        actions().lock().unwrap_or_else(PoisonError::into_inner).remove(&id);
        return Err(Refused::Taken(if status == 0 { EXISTS } else { status }));
    }
    Ok(Taken { registered, id })
}

impl Drop for Taken {
    fn drop(&mut self) {
        // SAFETY: the reference Carbon gave, given back once.
        unsafe { UnregisterEventHotKey(self.registered) };
        actions().lock().unwrap_or_else(PoisonError::into_inner).remove(&self.id);
    }
}
