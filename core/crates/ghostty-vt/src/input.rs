//! What the person does, as the bytes the program expects. All of it depends
//! on the modes in force, so it is asked of the terminal.

use crate::keys;
use crate::raw::{Error, check, encoded, pointer};
use crate::{Key, MouseTracking, Terminal};
use ghostty_vt_sys as sys;
use std::ffi::c_void;
use std::ptr::{from_mut, from_ref, null, null_mut};

/// The keys held with another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers(u16);

impl Modifiers {
    pub const NONE: Self = Self(0);
    pub const SHIFT: Self = Self(sys::GHOSTTY_MODS_SHIFT as u16);
    pub const CONTROL: Self = Self(sys::GHOSTTY_MODS_CTRL as u16);
    pub const ALT: Self = Self(sys::GHOSTTY_MODS_ALT as u16);
    /// Command, or the Windows key.
    pub const SUPER: Self = Self(sys::GHOSTTY_MODS_SUPER as u16);
    pub const CAPS_LOCK: Self = Self(sys::GHOSTTY_MODS_CAPS_LOCK as u16);
    pub const NUM_LOCK: Self = Self(sys::GHOSTTY_MODS_NUM_LOCK as u16);
    /// Set with `ALT` when it is the right one, for [`OptionAsAlt`].
    pub const RIGHT_ALT: Self = Self(sys::GHOSTTY_MODS_ALT_SIDE as u16);

    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

impl std::ops::BitOr for Modifiers {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyAction {
    #[default]
    Press,
    Repeat,
    Release,
}

/// A key pressed, or let go.
#[derive(Clone, Copy, Debug, Default)]
pub struct KeyPress<'a> {
    pub key: Key,
    pub action: KeyAction,
    pub modifiers: Modifiers,
    /// Those that went into making `text`, as Shift does an `A`.
    pub consumed: Modifiers,
    /// What the layout types with it; when an Option is Alt
    /// ([`option_is_alt`](Terminal::option_is_alt)), without that. Not a control character: give what the
    /// key types without Control, and none for keys that type nothing.
    pub text: &'a str,
    /// What it types with no modifier.
    pub unshifted: Option<char>,
    /// An input method is putting characters together: nothing is sent.
    pub composing: bool,
}

/// Which of a Mac's Option keys are Alt, and which type characters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OptionAsAlt {
    #[default]
    None,
    Both,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseAction {
    Press,
    Release,
    Motion,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    WheelUp,
    WheelDown,
    WheelLeft,
    WheelRight,
    Back,
    Forward,
}

#[derive(Clone, Copy, Debug)]
pub struct MouseEvent {
    pub action: MouseAction,
    /// The one pressed, let go, or held while moving.
    pub button: Option<MouseButton>,
    pub modifiers: Modifiers,
    /// From the grid's top left corner, in the pixels of [`Size`](crate::Size).
    pub x: f32,
    pub y: f32,
}

/// A paste that could run a command: more than one line where the program
/// takes each as typed, or one that ends the bracket it is put in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnsafePaste;

impl std::fmt::Display for UnsafePaste {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the text could run commands")
    }
}

impl std::error::Error for UnsafePaste {}

/// The library's encoders.
pub(crate) struct Encoders {
    keys: sys::GhosttyKeyEncoder,
    key: sys::GhosttyKeyEvent,
    mouse: sys::GhosttyMouseEncoder,
    event: sys::GhosttyMouseEvent,
    option_as_alt: OptionAsAlt,
    /// The cell the mouse was last reported in.
    pub cell: Option<(i32, i32)>,
}

impl Encoders {
    pub fn new(option_as_alt: OptionAsAlt) -> Result<Self, Error> {
        let mut new = Self {
            keys: null_mut(),
            key: null_mut(),
            mouse: null_mut(),
            event: null_mut(),
            option_as_alt,
            cell: None,
        };
        // SAFETY: a null allocator is the library's own; each writes one
        // handle, which `drop` frees.
        unsafe {
            check(sys::ghostty_key_encoder_new(null(), &raw mut new.keys))?;
            check(sys::ghostty_key_event_new(null(), &raw mut new.key))?;
            check(sys::ghostty_mouse_encoder_new(null(), &raw mut new.mouse))?;
            check(sys::ghostty_mouse_event_new(null(), &raw mut new.event))?;
        }
        Ok(new)
    }
}

impl Drop for Encoders {
    fn drop(&mut self) {
        // SAFETY: each made in `new`, or null, which is let through.
        unsafe {
            sys::ghostty_mouse_event_free(self.event);
            sys::ghostty_mouse_encoder_free(self.mouse);
            sys::ghostty_key_event_free(self.key);
            sys::ghostty_key_encoder_free(self.keys);
        }
    }
}

impl Terminal {
    pub fn set_option_as_alt(&mut self, option: OptionAsAlt) {
        self.encoders.option_as_alt = option;
    }

    /// Whether a Mac's Option, held so, is Alt and not part of the text.
    pub fn option_is_alt(&self, modifiers: Modifiers) -> bool {
        let right = modifiers.contains(Modifiers::RIGHT_ALT);
        modifiers.contains(Modifiers::ALT)
            && match self.encoders.option_as_alt {
                OptionAsAlt::None => false,
                OptionAsAlt::Both => true,
                OptionAsAlt::Left => !right,
                OptionAsAlt::Right => right,
            }
    }

    /// The bytes a key sends; none for one that sends nothing now.
    pub fn encode_key(&mut self, press: &KeyPress) -> Vec<u8> {
        let (encoder, key) = (self.encoders.keys, self.encoders.key);
        let option = match self.encoders.option_as_alt {
            OptionAsAlt::None => sys::GHOSTTY_OPTION_AS_ALT_FALSE,
            OptionAsAlt::Both => sys::GHOSTTY_OPTION_AS_ALT_TRUE,
            OptionAsAlt::Left => sys::GHOSTTY_OPTION_AS_ALT_LEFT,
            OptionAsAlt::Right => sys::GHOSTTY_OPTION_AS_ALT_RIGHT,
        };
        let action = match press.action {
            KeyAction::Press => sys::GHOSTTY_KEY_ACTION_PRESS,
            KeyAction::Repeat => sys::GHOSTTY_KEY_ACTION_REPEAT,
            KeyAction::Release => sys::GHOSTTY_KEY_ACTION_RELEASE,
        };
        // SAFETY: our handles and our terminal. The event borrows the text,
        // which outlives the encoding, and is given none after it.
        unsafe {
            sys::ghostty_key_encoder_setopt_from_terminal(encoder, self.raw());
            // The terminal doesn't know this one, and the call before clears it.
            let name = keys::GHOSTTY_KEY_ENCODER_OPT_MACOS_OPTION_AS_ALT.id;
            sys::ghostty_key_encoder_setopt(encoder, name, from_ref(&option).cast());
            sys::ghostty_key_event_set_action(key, action);
            sys::ghostty_key_event_set_key(key, press.key as sys::GhosttyKey);
            sys::ghostty_key_event_set_mods(key, press.modifiers.0);
            sys::ghostty_key_event_set_consumed_mods(key, press.consumed.0);
            sys::ghostty_key_event_set_composing(key, press.composing);
            sys::ghostty_key_event_set_unshifted_codepoint(
                key,
                press.unshifted.map_or(0, u32::from),
            );
            sys::ghostty_key_event_set_utf8(key, press.text.as_ptr().cast(), press.text.len());
            let bytes = encoded(|out, room, length| {
                sys::ghostty_key_encoder_encode(encoder, key, out, room, length)
            });
            sys::ghostty_key_event_set_utf8(key, null(), 0);
            bytes
        }
    }

    /// The bytes a mouse event sends; none when the program didn't ask for it,
    /// and none for motion inside the cell last reported.
    pub fn encode_mouse(&mut self, event: &MouseEvent) -> Vec<u8> {
        // The library can leave such motion out itself, but forgets the cell
        // whenever it is told the modes or the size.
        let size = self.size();
        let of = |at: f32, cell: u32| (at / cell as f32).floor() as i32;
        let cell = Some((of(event.x, size.cell_width), of(event.y, size.cell_height)));
        let in_pixels = self.mode(1016);
        if event.action == MouseAction::Motion && cell == self.encoders.cell && !in_pixels {
            return Vec::new();
        }
        let bytes = self.mouse_bytes(event);
        if !bytes.is_empty() {
            self.encoders.cell = cell;
        }
        bytes
    }

    /// Which mouse events the program gets. The library keeps the mode set
    /// last, whatever others are on, and says it only by what it encodes.
    pub(crate) fn mouse_tracking(&mut self) -> MouseTracking {
        if ![9, 1000, 1002, 1003].into_iter().any(|mode| self.mode(mode)) {
            return MouseTracking::Off;
        }
        let mut sends = |action, button| {
            let (modifiers, x, y) = (Modifiers::NONE, 0.0, 0.0);
            !self.mouse_bytes(&MouseEvent { action, button, modifiers, x, y }).is_empty()
        };
        let left = Some(MouseButton::Left);
        if sends(MouseAction::Motion, None) {
            MouseTracking::Motion
        } else if sends(MouseAction::Motion, left) {
            MouseTracking::Drags
        } else if sends(MouseAction::Release, left) {
            MouseTracking::Clicks
        } else if sends(MouseAction::Press, left) {
            MouseTracking::Presses
        } else {
            MouseTracking::Off
        }
    }

    fn mouse_bytes(&mut self, event: &MouseEvent) -> Vec<u8> {
        let size = self.size();
        let (mouse, raw) = (self.encoders.mouse, self.encoders.event);
        let button = event.button.map(|button| match button {
            MouseButton::Left => sys::GHOSTTY_MOUSE_BUTTON_LEFT,
            MouseButton::Right => sys::GHOSTTY_MOUSE_BUTTON_RIGHT,
            MouseButton::Middle => sys::GHOSTTY_MOUSE_BUTTON_MIDDLE,
            MouseButton::WheelUp => sys::GHOSTTY_MOUSE_BUTTON_FOUR,
            MouseButton::WheelDown => sys::GHOSTTY_MOUSE_BUTTON_FIVE,
            MouseButton::WheelLeft => sys::GHOSTTY_MOUSE_BUTTON_SIX,
            MouseButton::WheelRight => sys::GHOSTTY_MOUSE_BUTTON_SEVEN,
            MouseButton::Back => sys::GHOSTTY_MOUSE_BUTTON_EIGHT,
            MouseButton::Forward => sys::GHOSTTY_MOUSE_BUTTON_NINE,
        });
        let action = match event.action {
            MouseAction::Press => sys::GHOSTTY_MOUSE_ACTION_PRESS,
            MouseAction::Release => sys::GHOSTTY_MOUSE_ACTION_RELEASE,
            MouseAction::Motion => sys::GHOSTTY_MOUSE_ACTION_MOTION,
        };
        let held = button.is_some() && event.action != MouseAction::Release;
        let grid = sys::GhosttyMouseEncoderSize {
            size: size_of::<sys::GhosttyMouseEncoderSize>(),
            screen_width: u32::from(size.cols) * size.cell_width,
            screen_height: u32::from(size.rows) * size.cell_height,
            cell_width: size.cell_width,
            cell_height: size.cell_height,
            ..Default::default()
        };
        // SAFETY: our handles and our terminal; each option gets the type the
        // headers give it.
        unsafe {
            unsafe fn set<T>(mouse: sys::GhosttyMouseEncoder, option: keys::Key<T>, value: &T) {
                // SAFETY: a live encoder, and the type the key says.
                unsafe {
                    sys::ghostty_mouse_encoder_setopt(mouse, option.id, from_ref(value).cast());
                }
            }
            sys::ghostty_mouse_encoder_setopt_from_terminal(mouse, self.raw());
            set(mouse, keys::GHOSTTY_MOUSE_ENCODER_OPT_SIZE, &grid);
            set(mouse, keys::GHOSTTY_MOUSE_ENCODER_OPT_ANY_BUTTON_PRESSED, &held);
            sys::ghostty_mouse_event_set_action(raw, action);
            match button {
                Some(button) => sys::ghostty_mouse_event_set_button(raw, button),
                None => sys::ghostty_mouse_event_clear_button(raw),
            }
            sys::ghostty_mouse_event_set_mods(raw, event.modifiers.0);
            let position = sys::GhosttyMousePosition { x: event.x, y: event.y };
            sys::ghostty_mouse_event_set_position(raw, position);
            encoded(|out, room, length| {
                sys::ghostty_mouse_encoder_encode(mouse, raw, out, room, length)
            })
        }
    }

    /// The bytes that say the pane got or lost the keyboard; none when the
    /// program didn't ask.
    pub fn encode_focus(&mut self, focused: bool) -> Vec<u8> {
        if !self.modes().focus_reports {
            return Vec::new();
        }
        let event = if focused { sys::GHOSTTY_FOCUS_GAINED } else { sys::GHOSTTY_FOCUS_LOST };
        encoded(|out, room, length| {
            // SAFETY: writes at most `room` bytes and their number.
            unsafe { sys::ghostty_focus_encode(event, out, room, length) }
        })
    }

    /// Text the person pasted, as the program takes it: in brackets if it asks
    /// for them, else each line's end a Return. Refused if it could run a
    /// command, until it is called with `sure`, the person having been asked.
    pub fn paste(&mut self, text: &str, sure: bool) -> Result<Vec<u8>, UnsafePaste> {
        self.put(text, sys::GHOSTTY_PASTE_SOURCE_CLIPBOARD, sure)
    }

    /// Text put in some other way (dropped, from an input method, from the
    /// app), by the same rules.
    pub fn insert(&mut self, text: &str, sure: bool) -> Result<Vec<u8>, UnsafePaste> {
        self.put(text, sys::GHOSTTY_PASTE_SOURCE_TEXT, sure)
    }

    fn put(
        &mut self,
        text: &str,
        source: sys::GhosttyPasteSource,
        sure: bool,
    ) -> Result<Vec<u8>, UnsafePaste> {
        let mime = crate::raw::lend(b"text/plain");
        let mut lent = text.as_bytes();
        let paste = sys::GhosttyPaste {
            size: size_of::<sys::GhosttyPaste>(),
            location: sys::GHOSTTY_CLIPBOARD_LOCATION_STANDARD,
            source,
            mimes: &raw const mime,
            mimes_len: 1,
            reader: sys::GhosttyMimeReader { read: Some(give), userdata: pointer(&mut lent) },
            allow_unsafe: sure,
        };
        // Its bytes are kept apart from what the terminal says of itself.
        self.state().aside = Some(Vec::new());
        // SAFETY: our terminal; everything the paste points to outlives the
        // call. It writes through `on_reply`, with no borrow of the state held.
        let result = unsafe {
            sys::ghostty_terminal_paste(self.raw(), &raw const paste, from_mut(&mut false))
        };
        let state = self.state();
        let bytes = state.aside.take().unwrap_or_default();
        if bytes.starts_with(b"\x1b]5522") {
            // The program was told of a paste and will ask for the text.
            state.pasted = text.as_bytes().to_vec();
        }
        if result == sys::GHOSTTY_REJECTED { Err(UnsafePaste) } else { Ok(bytes) }
    }
}

/// Hands the pasted text over, when the library asks.
unsafe extern "C" fn give(
    userdata: *mut c_void,
    _: sys::GhosttyString,
    writer: sys::GhosttyWriter,
) -> bool {
    let Some(write) = writer.write else { return false };
    // SAFETY: `put`'s own text, which outlives the paste, and the library's
    // writer, which copies.
    unsafe {
        let text = *userdata.cast::<&[u8]>();
        write(writer.userdata, text.as_ptr(), text.len())
    }
}
