#![allow(unsafe_code, reason = "the clipboard is Win32's")]

use std::collections::BTreeSet;
use std::path::Path;

use windows::Win32::Foundation::{CloseHandle, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardFormatNameW, GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW,
    SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
use windows::core::{HSTRING, PWSTR};

use super::{CONCEALED, FrontApp, TRANSIENT};

const CF_UNICODETEXT: u32 = 13;
/// What a password manager puts on its copy: no clipboard history keeps it.
const EXCLUDED: &str = "ExcludeClipboardContentFromMonitorProcessing";
/// A copy viewers are to pass by.
const IGNORED: &str = "Clipboard Viewer Ignore";

pub(super) fn change_count() -> i64 {
    // SAFETY: takes nothing, gives a number.
    i64::from(unsafe { GetClipboardSequenceNumber() })
}

/// The clipboard opened, closed when it goes. Another app may hold it a moment.
struct Open;

impl Open {
    fn new() -> Option<Open> {
        for _ in 0..5 {
            // SAFETY: no window: the clipboard is this thread's until closed.
            if unsafe { OpenClipboard(None) }.is_ok() {
                return Some(Open);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        None
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: it was opened by this thread.
        let _ = unsafe { CloseClipboard() };
    }
}

pub(super) fn types() -> BTreeSet<String> {
    let mut types = BTreeSet::new();
    let Some(_open) = Open::new() else { return types };
    let mut format = 0;
    for _ in 0..1_000 {
        // SAFETY: the clipboard is open.
        format = unsafe { EnumClipboardFormats(format) };
        if format == 0 {
            break;
        }
        let mut name = [0u16; 256];
        // SAFETY: the buffer is as long as it says.
        let length = unsafe { GetClipboardFormatNameW(format, &mut name) };
        let name = match usize::try_from(length) {
            Ok(length) if length > 0 => String::from_utf16_lossy(&name[..length]),
            _ => format!("CF_{format}"),
        };
        // Said by the names the history reads.
        let mark = match name.as_str() {
            EXCLUDED => Some(CONCEALED),
            IGNORED => Some(TRANSIENT),
            _ => None,
        };
        types.extend(mark.map(str::to_owned));
        types.insert(name);
    }
    types
}

pub(super) fn text() -> Option<String> {
    let _open = Open::new()?;
    // SAFETY: the clipboard is open; its memory is locked while it is read, and
    // the text ends with a zero.
    unsafe {
        let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
        let memory = HGLOBAL(handle.0);
        let start = GlobalLock(memory).cast::<u16>();
        if start.is_null() {
            return None;
        }
        let mut length = 0;
        while *start.add(length) != 0 && length < 64 * 1024 * 1024 {
            length += 1;
        }
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(start, length));
        let _ = GlobalUnlock(memory);
        Some(text)
    }
}

/// Memory the clipboard takes, holding `units`.
fn global(units: &[u16]) -> Option<HANDLE> {
    let bytes = std::mem::size_of_val(units);
    // SAFETY: as much as is copied into it; given to the clipboard, which
    // owns it from then on.
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.max(2)).ok()?;
        let start = GlobalLock(memory).cast::<u16>();
        if start.is_null() {
            return None;
        }
        std::ptr::copy_nonoverlapping(units.as_ptr(), start, units.len());
        let _ = GlobalUnlock(memory);
        Some(HANDLE(memory.0))
    }
}

pub(super) fn write_text(text: &str, marks: &[&str]) -> i64 {
    let Some(_open) = Open::new() else { return change_count() };
    let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
    // SAFETY: the clipboard is open; what is set is the clipboard's.
    unsafe {
        let _ = EmptyClipboard();
        if let Some(memory) = global(&units) {
            let _ = SetClipboardData(CF_UNICODETEXT, Some(memory));
        }
        let mut names: Vec<&str> = marks.to_vec();
        // A concealed copy is one Windows' own history leaves out too.
        if marks.contains(&CONCEALED) {
            names.push(EXCLUDED);
        }
        for name in names {
            let format = RegisterClipboardFormatW(&HSTRING::from(name));
            if format != 0
                && let Some(memory) = global(&[0])
            {
                let _ = SetClipboardData(format, Some(memory));
            }
        }
    }
    change_count()
}

pub(super) fn front_app() -> Option<FrontApp> {
    // SAFETY: the window in front, and its process opened to read its name only.
    unsafe {
        let window = GetForegroundWindow();
        if window.is_invalid() {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(window, Some(&mut pid));
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut name = [0u16; 1024];
        let mut length = name.len() as u32;
        let named = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(name.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(process);
        named.ok()?;
        let path = String::from_utf16_lossy(&name[..length as usize]);
        let file = Path::new(&path).file_name()?.to_string_lossy().into_owned();
        let shown = Path::new(&file)
            .file_stem()
            .map_or(file.clone(), |it| it.to_string_lossy().into_owned());
        Some(FrontApp { id: file, name: shown })
    }
}
