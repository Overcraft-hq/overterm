#![allow(unsafe_code, reason = "the key is Win32's")]

use std::sync::mpsc;
use std::thread::JoinHandle;

use windows::Win32::Foundation::{GetLastError, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey,
    UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_HOTKEY, WM_QUIT,
};

use super::{HotKey, Pressed, Refused, windows_key_code};

const ID: i32 = 0x4F56;

/// The key's thread, which waits for it; told to end when this goes.
pub(super) struct Taken {
    thread: u32,
    waiting: Option<JoinHandle<()>>,
}

pub(super) fn register(key: &HotKey, pressed: Pressed) -> Result<Taken, Refused> {
    let code = windows_key_code(&key.key).ok_or(Refused::Unusable)?;
    let modifiers = [
        (key.option, MOD_ALT),
        (key.control, MOD_CONTROL),
        (key.shift, MOD_SHIFT),
        (key.command, MOD_WIN),
    ]
    .into_iter()
    .filter(|(held, _)| *held)
    .fold(MOD_NOREPEAT, |all, (_, bit)| HOT_KEY_MODIFIERS(all.0 | bit.0));
    let (told, said) = mpsc::channel();
    let waiting = std::thread::Builder::new()
        .name("overterm-hot-key".into())
        .spawn(move || {
            let mut message = MSG::default();
            // SAFETY: this thread's own queue, made before it is posted to; the
            // key is this thread's and given back on it.
            unsafe {
                let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
                let taken = RegisterHotKey(None, ID, modifiers, code);
                let status = if taken.is_ok() { 0 } else { GetLastError().0 as i32 };
                let _ = told.send((status, GetCurrentThreadId()));
                if status != 0 {
                    return;
                }
                while GetMessageW(&mut message, None, 0, 0).as_bool() {
                    if message.message == WM_HOTKEY {
                        pressed();
                    }
                }
                let _ = UnregisterHotKey(None, ID);
            }
        })
        .map_err(|_| Refused::NotHere)?;
    let (status, thread) = said.recv().map_err(|_| Refused::NotHere)?;
    if status != 0 {
        let _ = waiting.join();
        return Err(Refused::Taken(status));
    }
    Ok(Taken { thread, waiting: Some(waiting) })
}

impl Drop for Taken {
    fn drop(&mut self) {
        // SAFETY: a message to the key's own thread, which ends at it.
        let _ = unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(waiting) = self.waiting.take() {
            let _ = waiting.join();
        }
    }
}
