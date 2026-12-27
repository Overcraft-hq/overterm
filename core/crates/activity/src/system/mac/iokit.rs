//! What IOKit says of the whole computer: its disks, and who keeps it awake.

#![allow(unsafe_code, reason = "IOKit's calls are C's")]

use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void};
use std::ptr::{self, NonNull};

use objc2_core_foundation::{CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType};

use crate::meters::{SleepHold, Transfer};

type Dictionary = CFDictionary<CFString, CFType>;

/// What every disk read and wrote since the computer started. `None` when
/// there is none that says.
pub fn disks() -> Option<Transfer<u64>> {
    let mut all = 0;
    // SAFETY: a C string; the dictionary it makes is given to the next call,
    // which lets go of it; that fills the last.
    let answer = unsafe {
        let wanted = IOServiceMatching(c"IOBlockStorageDriver".as_ptr());
        IOServiceGetMatchingServices(0, wanted, &raw mut all)
    };
    if answer != 0 {
        return None;
    }
    let all = Object(all);
    let mut sum = None;
    loop {
        // SAFETY: the list above, which is still held.
        let next = unsafe { IOIteratorNext(all.0) };
        if next == 0 {
            return sum;
        }
        let Some(statistics) = property(&Object(next), "Statistics") else { continue };
        let Ok(statistics) = statistics.downcast::<CFDictionary>() else { continue };
        // SAFETY: IOKit's own names are texts, and any value is a CFType.
        let statistics = unsafe { CFRetained::cast_unchecked::<Dictionary>(statistics) };
        let bytes = |name| {
            let number = statistics.get(&CFString::from_str(name))?.downcast::<CFNumber>().ok()?;
            number.as_i64().map(i64::cast_unsigned)
        };
        let sum: &mut Transfer<u64> = sum.get_or_insert_default();
        sum.into = sum.into.wrapping_add(bytes("Bytes (Read)").unwrap_or(0));
        sum.out = sum.out.wrapping_add(bytes("Bytes (Write)").unwrap_or(0));
    }
}

/// Something of IOKit's, held.
struct Object(u32);

impl Drop for Object {
    fn drop(&mut self) {
        // SAFETY: held once by whoever made this.
        unsafe { IOObjectRelease(self.0) };
    }
}

fn property(of: &Object, name: &str) -> Option<CFRetained<CFType>> {
    let name = CFString::from_str(name);
    // SAFETY: an object that is held and a text; what comes back is ours to
    // let go of.
    unsafe {
        let found = IORegistryEntryCreateCFProperty(of.0, &name, ptr::null(), 0);
        NonNull::new(found).map(|found| CFRetained::from_raw(found))
    }
}

/// Who keeps the computer or its screen awake, by pid. The kinds only: their
/// names are whatever a program wrote there, a file, an address.
pub fn awake() -> Option<HashMap<u32, SleepHold>> {
    let mut found = ptr::null_mut();
    // SAFETY: it fills the pointer with a dictionary that is ours to let go of.
    let answer = unsafe { IOPMCopyAssertionsByProcess(&raw mut found) };
    if answer != 0 {
        return None;
    }
    // SAFETY: whatever is in it is an object of CoreFoundation's.
    let all: CFRetained<CFDictionary<CFType, CFType>> =
        unsafe { CFRetained::from_raw(NonNull::new(found)?.cast()) };
    let (pids, lists) = all.to_vecs();
    let hold = |list: CFRetained<CFType>| {
        let list = list.downcast::<CFArray>().ok()?;
        // SAFETY: as above.
        let list = unsafe { CFRetained::cast_unchecked::<CFArray<CFType>>(list) };
        let hold = list.iter().filter_map(kind).fold(SleepHold::default(), |all, one| SleepHold {
            system: all.system || one.system,
            display: all.display || one.display,
        });
        (!hold.is_empty()).then_some(hold)
    };
    let one = |(pid, list): (CFRetained<CFType>, _)| {
        let pid = pid.downcast::<CFNumber>().ok()?.as_i32()?;
        Some((u32::try_from(pid).ok()?, hold(list)?))
    };
    Some(pids.into_iter().zip(lists).filter_map(one).collect())
}

/// `None` for one that keeps nothing awake for long, or isn't known.
fn kind(assertion: CFRetained<CFType>) -> Option<SleepHold> {
    let assertion = assertion.downcast::<CFDictionary>().ok()?;
    // SAFETY: IOKit's own names are texts, and any value is an object.
    let assertion = unsafe { CFRetained::cast_unchecked::<Dictionary>(assertion) };
    let kind = assertion.get(&CFString::from_str("AssertType"))?.downcast::<CFString>().ok()?;
    let kind = kind.to_string();
    let system = ["PreventUserIdleSystemSleep", "PreventSystemSleep", "NoIdleSleepAssertion"]
        .contains(&&*kind);
    let display = ["PreventUserIdleDisplaySleep", "NoDisplaySleepAssertion"].contains(&&*kind);
    (system || display).then_some(SleepHold { system, display })
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(class: *const c_char) -> *mut c_void;
    fn IOServiceGetMatchingServices(port: u32, wanted: *mut c_void, found: *mut u32) -> c_int;
    fn IOIteratorNext(iterator: u32) -> u32;
    fn IOObjectRelease(object: u32) -> c_int;
    fn IORegistryEntryCreateCFProperty(
        entry: u32,
        name: &CFString,
        allocator: *const c_void,
        options: u32,
    ) -> *mut CFType;
    fn IOPMCopyAssertionsByProcess(found: *mut *mut c_void) -> c_int;
}
