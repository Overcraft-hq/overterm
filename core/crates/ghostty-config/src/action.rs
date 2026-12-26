//! What a key can be bound to: every action Ghostty 1.4.0 has, typed.

use crate::value::{Reason, escaped, integer, number};

/// What comes after an action's name, `None` when there is no `:`.
trait Parameter: Sized {
    fn read(text: Option<&str>) -> Option<Self>;
}

impl Parameter for f32 {
    fn read(text: Option<&str>) -> Option<Self> {
        number(text?).map(|number| number as Self).filter(|number| number.is_finite())
    }
}

macro_rules! integers {
    ($($kind:ty),*) => {$(
        impl Parameter for $kind {
            fn read(text: Option<&str>) -> Option<Self> {
                integer(text?, false)?.try_into().ok()
            }
        }
    )*};
}
integers!(i16, u16, i64, u64);

impl Parameter for String {
    fn read(text: Option<&str>) -> Option<Self> {
        text.map(str::to_owned)
    }
}

/// Bytes sent to the program, once the escapes in what was written are read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text(pub Vec<u8>);

impl Parameter for Text {
    fn read(text: Option<&str>) -> Option<Self> {
        escaped(text?).map(Self)
    }
}

/// Words, the first of them meant when there is none and `or` says so.
macro_rules! words {
    ($(#[$doc:meta])* $name:ident { $($word:literal $variant:ident),* $(,)? }
     $(old $($old:literal $now:ident),*)? $(or $default:ident)?) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name { $($variant),* }

        impl Parameter for $name {
            fn read(text: Option<&str>) -> Option<Self> {
                match text {
                    $(Some($word) => Some(Self::$variant),)*
                    $($(Some($old) => Some(Self::$now),)*)?
                    Some(_) => None,
                    #[allow(unreachable_code, reason = "only some have one")]
                    None => { $(return Some(Self::$default);)? None }
                }
            }
        }
    };
}

words!(CopyFormat { "plain" Plain, "vt" Styled, "html" Html, "mixed" Mixed } or Mixed);
words!(TextFormat { "plain" Plain, "vt" Styled, "html" Html });
words!(FileUse { "copy" Copy, "paste" Paste, "open" Open });
words!(Neighbour { "previous" Previous, "next" Next });
words!(Direction { "up" Up, "down" Down, "left" Left, "right" Right });
words!(NewSplit { "right" Right, "down" Down, "left" Left, "up" Up, "auto" Auto } or Auto);
words!(GotoSplit {
    "previous" Previous, "next" Next, "up" Up, "left" Left, "down" Down, "right" Right,
} old "top" Up, "bottom" Down);
words!(Inspector { "toggle" Toggle, "show" Show, "hide" Hide });
words!(OpenConfig { "os_open" System, "new_window" NewWindow } or System);
words!(CloseTab { "this" This, "other" Other, "right" Right } or This);
words!(Adjust {
    "left" Left, "right" Right, "up" Up, "down" Down, "page_up" PageUp, "page_down" PageDown,
    "home" Home, "end" End, "beginning_of_line" LineStart, "end_of_line" LineEnd,
});
words!(CrashThread { "main" Main, "io" Io, "render" Render });

/// What is written to a file, and what is done with the file's path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WriteFile {
    pub then: FileUse,
    pub format: TextFormat,
}

impl Parameter for WriteFile {
    fn read(text: Option<&str>) -> Option<Self> {
        let (then, format) = match text?.split_once(',') {
            Some((then, format)) => (then, TextFormat::read(Some(format))?),
            None => (text?, TextFormat::Plain),
        };
        Some(Self { then: FileUse::read(Some(then))?, format })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResizeSplit {
    pub direction: Direction,
    pub by: u16,
}

impl Parameter for ResizeSplit {
    fn read(text: Option<&str>) -> Option<Self> {
        let (direction, by) = text?.split_once(',')?;
        Some(Self { direction: Direction::read(Some(direction))?, by: u16::read(Some(by))? })
    }
}

macro_rules! actions {
    ($($word:literal $variant:ident $(($kind:ty))?),* $(,)?) => {
        #[derive(Clone, Debug, PartialEq)]
        pub enum Action { $($variant $(($kind))?),* }

        impl Action {
            /// Its name in the configuration, without what comes after it.
            pub fn name(&self) -> &'static str {
                match self { $(actions!(@pattern $variant $(($kind))?) => $word),* }
            }

            pub(crate) fn parse(text: &str) -> Result<Self, Reason> {
                let (name, parameter) = match text.split_once(':') {
                    Some((name, parameter)) => (name, Some(parameter)),
                    None => (text, None),
                };
                match name {
                    $($word => actions!(@read name parameter $variant $(($kind))?),)*
                    "" => Err(Reason::bad("no action after the keys")),
                    _ => Err(Reason::bad(format!("no action is called {name}"))),
                }
            }
        }
    };
    (@pattern $variant:ident) => { Self::$variant };
    (@pattern $variant:ident ($kind:ty)) => { Self::$variant(_) };
    (@read $name:ident $parameter:ident $variant:ident) => {
        match $parameter {
            None => Ok(Self::$variant),
            Some(_) => Err(Reason::bad(format!("{} takes nothing after it", $name))),
        }
    };
    (@read $name:ident $parameter:ident $variant:ident ($kind:ty)) => {
        match (<$kind>::read($parameter), $parameter) {
            (Some(read), _) => Ok(Self::$variant(read)),
            (None, None) => Err(Reason::bad(format!("{} needs a value: {}:…", $name, $name))),
            (None, Some(_)) => Err(Reason::bad(format!("{} doesn't take that value", $name))),
        }
    };
}

actions! {
    "ignore" Ignore,
    "unbind" Unbind,
    "csi" Csi(String),
    "esc" Esc(String),
    "text" Text(Text),
    "reset" Reset,
    "copy_to_clipboard" Copy(CopyFormat),
    "paste_from_clipboard" Paste,
    "paste_from_selection" PasteSelection,
    "copy_url_to_clipboard" CopyUrl,
    "copy_title_to_clipboard" CopyTitle,
    "increase_font_size" IncreaseFontSize(f32),
    "decrease_font_size" DecreaseFontSize(f32),
    "reset_font_size" ResetFontSize,
    "set_font_size" SetFontSize(f32),
    "search" Search(String),
    "search_selection" SearchSelection,
    "navigate_search" NavigateSearch(Neighbour),
    "start_search" StartSearch,
    "end_search" EndSearch,
    "clear_screen" ClearScreen,
    "select_all" SelectAll,
    "scroll_to_top" ScrollToTop,
    "scroll_to_bottom" ScrollToBottom,
    "scroll_to_selection" ScrollToSelection,
    "scroll_to_row" ScrollToRow(u64),
    "scroll_page_up" ScrollPageUp,
    "scroll_page_down" ScrollPageDown,
    "scroll_page_fractional" ScrollPages(f32),
    "scroll_page_lines" ScrollLines(i16),
    "adjust_selection" AdjustSelection(Adjust),
    "jump_to_prompt" JumpToPrompt(i16),
    "write_scrollback_file" WriteScrollback(WriteFile),
    "write_screen_file" WriteScreen(WriteFile),
    "write_selection_file" WriteSelection(WriteFile),
    "new_window" NewWindow,
    "new_tab" NewTab,
    "previous_tab" PreviousTab,
    "next_tab" NextTab,
    "last_tab" LastTab,
    "goto_tab" GotoTab(u64),
    "move_tab" MoveTab(i64),
    "move_tab_to_new_window" MoveTabToNewWindow,
    "toggle_tab_overview" ToggleTabOverview,
    "prompt_surface_title" PromptSurfaceTitle,
    "prompt_tab_title" PromptTabTitle,
    "prompt_window_title" PromptWindowTitle,
    "set_surface_title" SetSurfaceTitle(String),
    "set_tab_title" SetTabTitle(String),
    "set_window_title" SetWindowTitle(String),
    "new_split" NewSplit(NewSplit),
    "goto_split" GotoSplit(GotoSplit),
    "goto_window" GotoWindow(Neighbour),
    "toggle_split_zoom" ToggleSplitZoom,
    "toggle_readonly" ToggleReadonly,
    "resize_split" ResizeSplit(ResizeSplit),
    "equalize_splits" EqualizeSplits,
    "reset_window_size" ResetWindowSize,
    "inspector" Inspector(Inspector),
    "show_gtk_inspector" ShowGtkInspector,
    "show_on_screen_keyboard" ShowOnScreenKeyboard,
    "open_config" OpenConfig(OpenConfig),
    "reload_config" ReloadConfig,
    "close_surface" CloseSurface,
    "close_tab" CloseTab(CloseTab),
    "close_window" CloseWindow,
    "close_all_windows" CloseAllWindows,
    "toggle_maximize" ToggleMaximize,
    "toggle_fullscreen" ToggleFullscreen,
    "toggle_window_decorations" ToggleWindowDecorations,
    "toggle_window_float_on_top" ToggleWindowFloatOnTop,
    "toggle_secure_input" ToggleSecureInput,
    "toggle_mouse_reporting" ToggleMouseReporting,
    "toggle_command_palette" ToggleCommandPalette,
    "toggle_quick_terminal" ToggleQuickTerminal,
    "toggle_visibility" ToggleVisibility,
    "toggle_background_opacity" ToggleBackgroundOpacity,
    "check_for_updates" CheckForUpdates,
    "undo" Undo,
    "redo" Redo,
    "end_key_sequence" EndKeySequence,
    "activate_key_table" ActivateKeyTable(String),
    "activate_key_table_once" ActivateKeyTableOnce(String),
    "deactivate_key_table" DeactivateKeyTable,
    "deactivate_all_key_tables" DeactivateAllKeyTables,
    "quit" Quit,
    "crash" Crash(CrashThread),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Action {
        Action::parse(text).unwrap_or_else(|why| panic!("{text}: {why}"))
    }

    #[test]
    fn an_action_takes_what_ghosttys_does() {
        assert_eq!(read("new_window"), Action::NewWindow);
        assert_eq!(read("csi:A B"), Action::Csi("A B".into()));
        assert_eq!(read(r"text:\x15:a"), Action::Text(Text(b"\x15:a".to_vec())));
        assert_eq!(read("text:"), Action::Text(Text(Vec::new())));
        assert_eq!(read("copy_to_clipboard"), Action::Copy(CopyFormat::Mixed));
        assert_eq!(read("copy_to_clipboard:vt"), Action::Copy(CopyFormat::Styled));
        assert_eq!(read("increase_font_size:1.5"), Action::IncreaseFontSize(1.5));
        assert_eq!(read("jump_to_prompt:-1"), Action::JumpToPrompt(-1));
        assert_eq!(read("goto_split:top"), Action::GotoSplit(GotoSplit::Up));
        assert_eq!(read("new_split"), Action::NewSplit(NewSplit::Auto));
        let resize = ResizeSplit { direction: Direction::Up, by: 10 };
        assert_eq!(read("resize_split:up,10"), Action::ResizeSplit(resize));
        let file = WriteFile { then: FileUse::Open, format: TextFormat::Html };
        assert_eq!(read("write_screen_file:open,html"), Action::WriteScreen(file));
        assert_eq!(read("write_screen_file:copy").name(), "write_screen_file");
    }

    #[test]
    fn anything_else_is_refused_with_a_reason() {
        for wrong in [
            "",
            "nothing",
            "new_window:1",
            "csi",
            "increase_font_size",
            "goto_tab:-1",
            "jump_to_prompt:99999",
            "resize_split:up",
            "resize_split:up,1,2",
            "goto_split:green",
            "write_screen_file:copy,",
            "increase_font_size:nan",
            r"text:\q",
            "cursor_key:a",
        ] {
            assert!(matches!(Action::parse(wrong), Err(Reason::BadValue(_))), "{wrong}");
        }
    }
}
