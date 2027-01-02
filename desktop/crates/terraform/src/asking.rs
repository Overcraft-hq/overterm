//! Terraform's questions as the window asks them ([`Workspace::confirm`]), and its one answer as
//! they take it.
//!
//! [`Workspace::confirm`]: overterm_window::Workspace::confirm

use gpui::SharedString;
use overterm_terraform::apply::Question;
use overterm_window::Confirmation;

/// What the person said yes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Yes {
    pub typed: String,
    pub to_the_move: bool,
}

impl Yes {
    /// The window says yes only once the name is typed and the box is ticked, where `question`
    /// has them. What it doesn't ask for isn't said.
    pub fn to(question: &Question) -> Self {
        let typed = question.typed.clone().unwrap_or_default();
        Self { typed, to_the_move: question.moves.is_some() }
    }
}

/// `note` stands over its lines: that it is asked again, and why.
pub(crate) fn confirmation(question: &Question, note: Option<&'static str>) -> Confirmation {
    let words = |it: &String| SharedString::from(it.clone());
    Confirmation {
        title: words(&question.title),
        scope: Some(&question.scope).filter(|it| !it.is_empty()).map(words),
        is_grave: question.is_production,
        note: note.map(Into::into),
        lines: question.lines.iter().map(words).collect(),
        agreement: question.moves.as_ref().map(words),
        typed: question.typed.as_ref().map(words),
        button: question.button.into(),
        is_destructive: question.is_destructive,
        refusal: None,
        ticks: Vec::new(),
    }
}
