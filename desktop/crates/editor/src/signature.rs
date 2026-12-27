//! What a call takes: its signature over the caret while its arguments are
//! typed, the one that is being typed marked in it. The language server is
//! asked again with every letter, and says when the call is over.

use std::ops::Range;

use gpui::{
    App, Context, FontWeight, HighlightStyle, Role, SharedString, StyledText, Task, UnderlineStyle,
    Window, div, prelude::*, px,
};
use overterm_lsp::{Fault, SignatureHelp};
use overterm_text::{Line, Splice};

use crate::bridge::moved;
use crate::keys;
use crate::pane::EditorPane;
use crate::picker::raised;
use crate::popup::{Child, child};
use crate::prose::{self, Block};

pub(crate) struct Signing {
    /// Where the caret was when it was first asked.
    anchor: usize,
    help: Option<SignatureHelp>,
    _asking: Task<()>,
}

impl EditorPane {
    pub(crate) fn show_signature(
        &mut self,
        _: &keys::ShowSignature,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.service.server.is_none() {
            self.say_fault(&Fault::NoServer, cx);
            return;
        }
        self.ask_signature(None, cx);
    }

    /// `typed` is in the text, or something is out of it.
    pub(crate) fn signature_hears(&mut self, typed: &str, cx: &mut Context<Self>) {
        let is_shown = self.signing.is_some();
        let mut chars = typed.chars();
        let only = chars.next().filter(|_| chars.next().is_none());
        let opens = |char: &char| {
            let server = self.service.server.as_ref();
            server.is_some_and(|server| server.opens_signature(*char, is_shown))
        };
        let opening = only.filter(opens);
        if opening.is_some() || is_shown {
            self.ask_signature(opening, cx);
        }
    }

    fn ask_signature(&mut self, typed: Option<char>, cx: &mut Context<Self>) {
        let (Some(caret), Some(server)) = (self.typed_at(cx), &self.service.server) else {
            self.dismiss_signature(cx);
            return;
        };
        let answer = server.signatures(caret, typed, self.signing.is_some());
        let asking = cx.spawn(async move |pane, cx| {
            let answer = answer.await;
            let _ = pane.update(cx, |pane, cx| pane.signature_came(answer, cx));
        });
        let shown = self.signing.take();
        let (anchor, help) = shown.map_or((caret, None), |shown| (shown.anchor, shown.help));
        self.signing = Some(Signing { anchor, help, _asking: asking });
    }

    fn signature_came(
        &mut self,
        answer: Result<Option<SignatureHelp>, Fault>,
        cx: &mut Context<Self>,
    ) {
        match answer {
            Ok(Some(help)) => {
                if let Some(signing) = &mut self.signing {
                    signing.help = Some(help);
                }
            }
            // Asked again with the next letter.
            Err(fault) if fault.is_passing() => {}
            Ok(None) | Err(_) => self.signing = None,
        }
        cx.notify();
    }

    pub(crate) fn dismiss_signature(&mut self, cx: &mut Context<Self>) {
        if self.signing.take().is_some() {
            cx.notify();
        }
    }

    pub(crate) fn signature_follows(&mut self, splices: &[Splice]) {
        if let Some(signing) = &mut self.signing {
            signing.anchor = moved(splices, signing.anchor, false);
        }
    }

    /// The caret is elsewhere: in another line, or before the call.
    pub(crate) fn signature_looks(&mut self, cx: &mut Context<Self>) {
        let Some(signing) = &self.signing else { return };
        let end = Line::at(self.text(), signing.anchor).text_end;
        let is_in = |caret| (signing.anchor..=end).contains(&caret);
        if !self.typed_at(cx).is_some_and(is_in) {
            self.dismiss_signature(cx);
        }
    }

    /// The label, with `<` and `>` around the parameter, and what is said.
    #[cfg(test)]
    pub(crate) fn signature(&self) -> Option<String> {
        let help = self.signing.as_ref()?.help.as_ref()?;
        let mut label = help.current()?.label.clone();
        if let Some(place) = help.current_parameter().and_then(|one| one.place.clone()) {
            label.insert(place.end, '>');
            label.insert(place.start, '<');
        }
        let notes = notes(help);
        Some(
            [label]
                .into_iter()
                .chain(notes.iter().map(|note| note.text().to_owned()))
                .collect::<Vec<_>>()
                .join("|"),
        )
    }

    /// The caret, and what is over it.
    pub(crate) fn signature_box(&self, cx: &App) -> Option<(usize, Child)> {
        let help = self.signing.as_ref()?.help.as_ref()?;
        let (signature, look) = (help.current()?, &self.look);
        let caret = self.typed_at(cx)?;
        let is_whole = |range: &Range<usize>| signature.label.get(range.clone()).is_some();
        let current = help.current_parameter().and_then(|one| one.place.clone());
        let current = current.filter(|range| !range.is_empty() && is_whole(range));
        let style = HighlightStyle {
            font_weight: Some(FontWeight::BOLD),
            underline: Some(UnderlineStyle { thickness: px(1.), ..Default::default() }),
            ..Default::default()
        };
        let named = current.as_ref().map(|range| &signature.label[range.clone()]);
        let notes = notes(help);
        let said = [Some(signature.label.as_str()), named].into_iter().flatten();
        let said = said.chain(notes.iter().map(Block::text)).collect::<Vec<_>>().join(", ");
        let label = StyledText::new(signature.label.clone())
            .with_highlights(current.map(|range| (range, style)));
        let shown = raised(look)
            .id("signature")
            .role(Role::Status)
            .aria_label(SharedString::from(said))
            .overflow_hidden()
            .rounded(px(6.))
            .px(px(10.))
            .py(px(5.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(div().flex().gap(px(10.)).child(div().flex_1().min_w_0().child(label)).children(
                help.counter().map(|counter| {
                    div().flex_none().text_color(look.dim).child(SharedString::from(counter))
                }),
            ))
            .when(!notes.is_empty(), |all| all.child(prose::drawn(&notes, look)));
        Some((caret, child(shown, (560., f32::MAX))))
    }
}

/// What is said of the parameter, then of the call, in short.
fn notes(help: &SignatureHelp) -> Vec<Block> {
    let of = [
        help.current_parameter().and_then(|one| one.documentation.as_deref()),
        help.current().and_then(|one| one.documentation.as_deref()),
    ];
    of.into_iter().flatten().filter_map(prose::in_short).collect()
}
