//! The fonts inside the app, so that a terminal looks the same on a system
//! that has none of them: the files Ghostty has inside it, as their authors
//! made them (docs/rust.md, The fonts inside the app). Nothing is installed:
//! they are there for this program alone, while it runs.

#[cfg(target_os = "macos")]
mod macos;

pub mod outline;

use std::borrow::Cow;
use std::fmt::Display;

/// The family of [`TEXT_UPRIGHT`] and [`TEXT_ITALIC`].
pub const TEXT: &str = "JetBrains Mono";
/// The family of [`SYMBOL`].
pub const SYMBOLS: &str = "Symbols Nerd Font";

/// Every weight from 100 to 800.
pub const TEXT_UPRIGHT: &[u8] = include_bytes!("../files/JetBrainsMono[wght].ttf");
pub const TEXT_ITALIC: &[u8] = include_bytes!("../files/JetBrainsMono-Italic[wght].ttf");
/// Weight 700 alone, for Linux: GPUI draws a file only at the weight it opens
/// with there.
#[cfg(target_os = "linux")]
pub const TEXT_BOLD: &[u8] = include_bytes!("../files/JetBrainsMono-Bold.ttf");
#[cfg(target_os = "linux")]
pub const TEXT_BOLD_ITALIC: &[u8] = include_bytes!("../files/JetBrainsMono-BoldItalic.ttf");
/// Icons and nothing else, most of them in the private use areas.
pub const SYMBOL: &[u8] = include_bytes!("../files/SymbolsNerdFont-Regular.ttf");

/// The family of [`EMOJI_ASKS`].
pub const EMOJI: &str = "Overterm Emoji";
/// Ours, by `Scripts/make-emoji-asks.py`: an empty "m" and no emoji, of a
/// weight no other font has. GPUI takes no colour font by name on Linux, but
/// what is written in this one is looked for in the system's fonts with "Emoji"
/// in their names first (docs/rust.md, Emoji on Linux).
#[cfg(target_os = "linux")]
pub const EMOJI_ASKS: &[u8] = include_bytes!("../files/OvertermEmoji.ttf");

/// Makes the fonts known to what draws text, before the first of it is drawn:
/// regular and bold, upright and italic, and the symbols.
///
/// On macOS they go to the system, for this process: of a font GPUI is given
/// from memory it takes the weight the file opens with and no other, and it
/// can't have it stand in for another font. Of the system's it can do both.
///
/// `add` is GPUI's `add_fonts`, for the other systems.
pub fn register<E: Display>(
    add: impl FnOnce(Vec<Cow<'static, [u8]>>) -> Result<(), E>,
) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let _ = add;
        macos::register(TEXT_UPRIGHT, &[700])?;
        macos::register(TEXT_ITALIC, &[700])?;
        macos::register(SYMBOL, &[])
    }
    #[cfg(not(target_os = "macos"))]
    {
        let fonts = [
            TEXT_UPRIGHT,
            TEXT_ITALIC,
            #[cfg(target_os = "linux")]
            TEXT_BOLD,
            #[cfg(target_os = "linux")]
            TEXT_BOLD_ITALIC,
            #[cfg(target_os = "linux")]
            EMOJI_ASKS,
            SYMBOL,
        ];
        add(fonts.map(Cow::Borrowed).into()).map_err(|error| format!("{error:#}"))
    }
}
