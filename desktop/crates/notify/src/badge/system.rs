//! The buttons in Windows' taskbar.
#![allow(unsafe_code, reason = "the taskbar is spoken to through COM")]

use gpui::{AnyWindowHandle, App};
use raw_window_handle::{HasWindowHandle as _, RawWindowHandle};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::{ITaskbarList3, TaskbarList};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, DestroyIcon, HICON, ICONINFO};
use windows::core::{HSTRING, Result};

use super::{SIDE, picture};

pub(super) fn say(count: usize, windows: &[AnyWindowHandle], cx: &mut App) {
    let handles: Vec<isize> = windows.iter().filter_map(|it| handle(*it, cx)).collect();
    // While the taskbar is spoken to Windows may call the windows' own procedures,
    // which find the app busy inside an update: so after this one.
    cx.spawn(async move |_| {
        if let Err(error) = put(count, &handles) {
            eprintln!("overterm: the taskbar can't show how many tabs wait: {error}");
        }
    })
    .detach();
}

fn handle(window: AnyWindowHandle, cx: &mut App) -> Option<isize> {
    let handle = window.update(cx, |_, window, _| match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(it) => Some(it.hwnd.get()),
        _ => None,
    });
    handle.ok()?
}

fn put(count: usize, windows: &[isize]) -> Result<()> {
    // SAFETY: this is the interface's thread, on which GPUI has started COM.
    let taskbar: ITaskbarList3 =
        unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)? };
    // SAFETY: as the interface wants it, before anything else.
    unsafe { taskbar.HrInit()? };
    let icon = if count > 0 { Some(Icon::of(count)?) } else { None };
    let words = HSTRING::from(match count {
        1 => "1 tab needs you".to_owned(),
        count => format!("{count} tabs need you"),
    });
    for window in windows {
        let window = HWND(*window as *mut _);
        let icon = icon.as_ref().map_or(HICON::default(), |it| it.0);
        // SAFETY: the taskbar copies the icon and the words, both here until then. A
        // window that has closed meanwhile is an error, and no more.
        let _ = unsafe { taskbar.SetOverlayIcon(window, icon, &words) };
    }
    Ok(())
}

struct Icon(HICON);

impl Icon {
    fn of(count: usize) -> Result<Self> {
        let (points, side) = (picture(count), SIDE as i32);
        // All of it may be drawn: how much, the points say themselves.
        let mask = [0_u8; SIDE * SIDE / 8];
        // SAFETY: each has as many bytes as its size and depth come to, and is copied.
        let (color, mask) = unsafe {
            let color = CreateBitmap(side, side, 1, 32, Some(points.as_ptr().cast()));
            (color, CreateBitmap(side, side, 1, 1, Some(mask.as_ptr().cast())))
        };
        let info =
            ICONINFO { fIcon: true.into(), hbmColor: color, hbmMask: mask, ..Default::default() };
        // SAFETY: the icon has copies of both, which are ours to throw away.
        unsafe {
            let icon = CreateIconIndirect(&raw const info);
            let _ = DeleteObject(color.into());
            let _ = DeleteObject(mask.into());
            icon.map(Self)
        }
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: it was made here, and nobody else has it.
        let _ = unsafe { DestroyIcon(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_makes_an_icon() {
        for count in [1, 9, 10] {
            Icon::of(count).unwrap();
        }
    }
}
