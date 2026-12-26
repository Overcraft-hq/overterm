//! Every field and option of the library's this crate uses, with the type the
//! library reads or writes there. Its functions take a number and an untyped
//! pointer, so a wrong type is wrong memory: calls go through a [`Key`], which
//! has the right one, and a test reads the types again from the headers.

use ghostty_vt_sys as sys;
use std::ffi::c_int;
use std::marker::PhantomData;

pub(crate) struct Key<T> {
    pub id: c_int,
    kind: PhantomData<fn(T)>,
}

impl<T> Clone for Key<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Key<T> {}

macro_rules! keys {
    ($($name:ident: $kind:ty,)*) => {
        $(pub(crate) const $name: Key<$kind> = Key { id: sys::$name, kind: PhantomData };)*

        #[cfg(test)]
        const ALL: &[(&str, &str)] = &[$((stringify!($name), stringify!($kind)),)*];
    };
}

keys! {
    GHOSTTY_TERMINAL_DATA_ACTIVE_SCREEN: sys::GhosttyTerminalScreen,
    GHOSTTY_TERMINAL_DATA_COLS: u16,
    GHOSTTY_TERMINAL_DATA_CURSOR_AT_PROMPT: bool,
    GHOSTTY_TERMINAL_DATA_CURSOR_X: u16,
    GHOSTTY_TERMINAL_DATA_CURSOR_Y: u16,
    GHOSTTY_TERMINAL_DATA_KITTY_GRAPHICS: sys::GhosttyKittyGraphics,
    GHOSTTY_TERMINAL_DATA_KITTY_KEYBOARD_FLAGS: sys::GhosttyKittyKeyFlags,
    GHOSTTY_TERMINAL_DATA_MEMORY_USAGE: sys::GhosttyTerminalMemoryUsage,
    GHOSTTY_TERMINAL_DATA_MODE: sys::GhosttyTerminalModeConfig,
    GHOSTTY_TERMINAL_DATA_MOUSE_SHAPE: sys::GhosttyMouseShape,
    GHOSTTY_TERMINAL_DATA_PWD: sys::GhosttyString,
    GHOSTTY_TERMINAL_DATA_SCROLLBACK_ROWS: usize,
    GHOSTTY_TERMINAL_DATA_SCROLLBAR: sys::GhosttyTerminalScrollbar,
    GHOSTTY_TERMINAL_DATA_SELECTION: sys::GhosttySelection,
    GHOSTTY_TERMINAL_DATA_TITLE: sys::GhosttyString,
    GHOSTTY_TERMINAL_OPT_APC_MAX_BYTES: usize,
    GHOSTTY_TERMINAL_OPT_CLIPBOARD_WRITE_MAX_BYTES: usize,
    GHOSTTY_TERMINAL_OPT_COLOR_BACKGROUND: sys::GhosttyColorRgb,
    GHOSTTY_TERMINAL_OPT_COLOR_CURSOR: sys::GhosttyColorRgb,
    GHOSTTY_TERMINAL_OPT_COLOR_FOREGROUND: sys::GhosttyColorRgb,
    GHOSTTY_TERMINAL_OPT_COLOR_PALETTE: [sys::GhosttyColorRgb; 256],
    GHOSTTY_TERMINAL_OPT_CONTINUATION_MAX_BYTES: usize,
    GHOSTTY_TERMINAL_OPT_DEFAULT_CURSOR_BLINK: bool,
    GHOSTTY_TERMINAL_OPT_DEFAULT_CURSOR_STYLE: sys::GhosttyTerminalCursorStyle,
    GHOSTTY_TERMINAL_OPT_GLYPH_PROTOCOL: bool,
    GHOSTTY_TERMINAL_OPT_KITTY_IMAGE_MEDIUM_FILE: bool,
    GHOSTTY_TERMINAL_OPT_KITTY_IMAGE_MEDIUM_SHARED_MEM: bool,
    GHOSTTY_TERMINAL_OPT_KITTY_IMAGE_MEDIUM_TEMP_FILE: sys::GhosttyString,
    GHOSTTY_TERMINAL_OPT_KITTY_IMAGE_STORAGE_LIMIT: u64,
    GHOSTTY_TERMINAL_OPT_MODE: sys::GhosttyTerminalModeConfig,
    GHOSTTY_TERMINAL_OPT_MODE_DEFAULT: sys::GhosttyTerminalModeConfig,
    GHOSTTY_TERMINAL_OPT_RESIZE_PULL_SCROLLBACK: bool,
    GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_BYTES: usize,
    GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_LINES: usize,
    GHOSTTY_TERMINAL_OPT_SELECTION: sys::GhosttySelection,
    GHOSTTY_TERMINAL_OPT_TERMINFO_NAME: sys::GhosttyString,
    GHOSTTY_TERMINAL_OPT_TITLE_REPORT: bool,
    GHOSTTY_TERMINAL_OPT_WRITE_PTY: sys::GhosttyTerminalWritePtyFn,
    GHOSTTY_TERMINAL_OPT_BELL: sys::GhosttyTerminalBellFn,
    GHOSTTY_TERMINAL_OPT_XTVERSION: sys::GhosttyTerminalXtversionFn,
    GHOSTTY_TERMINAL_OPT_TITLE_CHANGED: sys::GhosttyTerminalTitleChangedFn,
    GHOSTTY_TERMINAL_OPT_PWD_CHANGED: sys::GhosttyTerminalPwdChangedFn,
    GHOSTTY_TERMINAL_OPT_SIZE: sys::GhosttyTerminalSizeFn,
    GHOSTTY_TERMINAL_OPT_COLOR_SCHEME: sys::GhosttyTerminalColorSchemeFn,
    GHOSTTY_TERMINAL_OPT_DEVICE_ATTRIBUTES: sys::GhosttyTerminalDeviceAttributesFn,
    GHOSTTY_TERMINAL_OPT_DESKTOP_NOTIFICATION: sys::GhosttyTerminalDesktopNotificationFn,
    GHOSTTY_TERMINAL_OPT_PROGRESS_REPORT: sys::GhosttyTerminalProgressReportFn,
    GHOSTTY_TERMINAL_OPT_PROGRAM_STATUS: sys::GhosttyTerminalProgramStatusFn,
    GHOSTTY_TERMINAL_OPT_SEMANTIC_PROMPT: sys::GhosttyTerminalSemanticPromptFn,
    GHOSTTY_TERMINAL_OPT_CLIPBOARD_WRITE: sys::GhosttyTerminalClipboardWriteFn,
    GHOSTTY_TERMINAL_OPT_CLIPBOARD_READ: sys::GhosttyTerminalClipboardReadFn,
    GHOSTTY_TERMINAL_OPT_RESIZE_WINDOW: sys::GhosttyTerminalResizeWindowFn,
    GHOSTTY_TERMINAL_OPT_RESET: sys::GhosttyTerminalResetFn,
    GHOSTTY_TERMINAL_OPT_RENDER_HOLD: sys::GhosttyTerminalRenderHoldFn,
    GHOSTTY_RENDER_STATE_DATA_COLORS: sys::GhosttyRenderStateColors,
    GHOSTTY_RENDER_STATE_DATA_COLS: u16,
    GHOSTTY_RENDER_STATE_DATA_CURSOR: sys::GhosttyRenderStateCursor,
    GHOSTTY_RENDER_STATE_DATA_DIRTY: sys::GhosttyRenderStateDirty,
    GHOSTTY_RENDER_STATE_DATA_IMAGE_ITERATOR: sys::GhosttyRenderStateImageIterator,
    GHOSTTY_RENDER_STATE_DATA_IMAGE_PLACEMENTS_GENERATION: u64,
    GHOSTTY_RENDER_STATE_DATA_ROW_ITERATOR: sys::GhosttyRenderStateRowIterator,
    GHOSTTY_RENDER_STATE_ROW_DATA_CELLS: sys::GhosttyRenderStateRowCells,
    GHOSTTY_RENDER_STATE_ROW_DATA_CELLS_RAW: sys::GhosttyCellsView,
    GHOSTTY_RENDER_STATE_ROW_DATA_DIRTY: bool,
    GHOSTTY_RENDER_STATE_ROW_DATA_ID: sys::GhosttyRenderStateRowId,
    GHOSTTY_RENDER_STATE_ROW_DATA_RAW: sys::GhosttyRow,
    GHOSTTY_RENDER_STATE_ROW_DATA_SELECTION: sys::GhosttyRenderStateRowSelection,
    GHOSTTY_ROW_DATA_WRAP: bool,
    GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_UTF8: sys::GhosttyBuffer,
    GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_STYLE: sys::GhosttyStyle,
    GHOSTTY_RENDER_STATE_IMAGE_DATA_PROTOCOL: sys::GhosttyImageProtocol,
    GHOSTTY_RENDER_STATE_IMAGE_DATA_IMAGE_ID: u32,
    GHOSTTY_RENDER_STATE_IMAGE_DATA_IMAGE_GENERATION: u64,
    GHOSTTY_RENDER_STATE_IMAGE_DATA_LAYER: sys::GhosttyRenderStateImageLayer,
    GHOSTTY_RENDER_STATE_IMAGE_DATA_Z: i32,
    GHOSTTY_RENDER_STATE_IMAGE_DATA_VIEWPORT_COL: i32,
    GHOSTTY_RENDER_STATE_IMAGE_DATA_VIEWPORT_ROW: i32,
    GHOSTTY_RENDER_STATE_IMAGE_DATA_CELL_OFFSET_X: u32,
    GHOSTTY_RENDER_STATE_IMAGE_DATA_CELL_OFFSET_Y: u32,
    GHOSTTY_RENDER_STATE_IMAGE_DATA_PIXEL_WIDTH: u32,
    GHOSTTY_RENDER_STATE_IMAGE_DATA_PIXEL_HEIGHT: u32,
    GHOSTTY_RENDER_STATE_IMAGE_DATA_SOURCE_X: u32,
    GHOSTTY_RENDER_STATE_IMAGE_DATA_SOURCE_Y: u32,
    GHOSTTY_RENDER_STATE_IMAGE_DATA_SOURCE_WIDTH: u32,
    GHOSTTY_RENDER_STATE_IMAGE_DATA_SOURCE_HEIGHT: u32,
    GHOSTTY_KITTY_GRAPHICS_DATA_GENERATION: u64,
    GHOSTTY_KITTY_IMAGE_DATA_WIDTH: u32,
    GHOSTTY_KITTY_IMAGE_DATA_HEIGHT: u32,
    GHOSTTY_KITTY_IMAGE_DATA_FORMAT: sys::GhosttyKittyImageFormat,
    GHOSTTY_KITTY_IMAGE_DATA_DATA_PTR: *const u8,
    GHOSTTY_KITTY_IMAGE_DATA_DATA_LEN: usize,
    GHOSTTY_SEARCH_DATA_MATCHES: sys::GhosttySelectionBuffer,
    GHOSTTY_SEARCH_DATA_VIEWPORT_MATCHES: sys::GhosttySelectionBuffer,
    GHOSTTY_SEARCH_DATA_SELECTED_INDEX: usize,
    GHOSTTY_SEARCH_DATA_SELECTED_MATCH: sys::GhosttySelection,
    GHOSTTY_SEARCH_DATA_STATUS: sys::GhosttySearchStatus,
    GHOSTTY_SEARCH_DATA_TOTAL_MATCHES: usize,
    GHOSTTY_SEARCH_OPT_NEEDLE: sys::GhosttyString,
    GHOSTTY_KEY_ENCODER_OPT_MACOS_OPTION_AS_ALT: sys::GhosttyOptionAsAlt,
    GHOSTTY_MOUSE_ENCODER_OPT_SIZE: sys::GhosttyMouseEncoderSize,
    GHOSTTY_MOUSE_ENCODER_OPT_ANY_BUTTON_PRESSED: bool,
}

#[cfg(test)]
mod tests {
    use super::ALL;
    use std::path::Path;

    /// The first type a text names.
    fn kind(text: &str) -> Option<&str> {
        let mut words = text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_');
        words.find_map(|word| {
            Some(match word {
                "bool" => "bool",
                "uint8_t" | "u8" => "u8",
                "uint16_t" | "u16" => "u16",
                "uint32_t" | "u32" => "u32",
                "int32_t" | "i32" => "i32",
                "uint64_t" | "u64" => "u64",
                "size_t" | "usize" => "usize",
                _ if word.starts_with("Ghostty") => word,
                _ => return None,
            })
        })
    }

    fn headers(folder: &Path, all: &mut String) {
        for entry in std::fs::read_dir(folder).expect("the headers").flatten() {
            let path = entry.path();
            if path.is_dir() {
                headers(&path, all);
            } else {
                *all += &std::fs::read_to_string(path).expect("a header");
            }
        }
    }

    #[test]
    fn every_type_is_the_headers() {
        let mut all = String::new();
        headers(Path::new(env!("GHOSTTY_VT_INCLUDE")), &mut all);
        for (name, ours) in ALL {
            let at = all.find(&format!(" {name} = ")).unwrap_or_else(|| panic!("no {name}"));
            let comment = &all[all[..at].rfind("/**").expect("a comment")..at];
            let said = comment.split_once("type: ").map_or(comment, |(_, said)| said);
            assert_eq!(kind(ours), kind(said), "{name}, of which the header says:\n{comment}");
        }
    }
}
