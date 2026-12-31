//! What an agent asks the person ([`overterm_bridge::Request`]), as a card that the
//! window lays over the agent's pane.
//!
//! A yes here lets an agent do something, so none is taken that the person may not
//! have meant:
//!
//! - The card never takes the keyboard. Nobody who types into the terminal answers it.
//! - Its buttons do nothing until it has been in sight for a moment ([`sight::Sight`]),
//!   where it is and with its window in front: a click that was meant for what was
//!   there before is no answer.
//! - What says yes stays shut until the end of the question was in sight.
//! - A name that has to be typed is compared by the bridge, letter by letter.
//!
//! The card answers nothing itself. It says what was pressed ([`CardEvent`]), and is
//! told if the bridge didn't take it ([`Card::refused`]).

mod card;
mod sight;
#[cfg(test)]
mod tests;

pub use card::{Card, CardEvent, Look, Pressed};
pub use sight::MOMENT;
