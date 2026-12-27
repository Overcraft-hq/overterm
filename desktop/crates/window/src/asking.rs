//! What the app asks in the window's corner. It stands until somebody answers:
//! no time takes it away, nor a notice, which lies beside it. Like a notice it
//! never has the keyboard, and lies over nothing that somebody types into.

use std::cell::Cell;
use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{
    BoxShadow, Context, FontWeight, IntoElement, SharedString, Window, anchored, black, canvas,
    deferred, div, point, prelude::*, px,
};
use overterm_layout::{Rect, corner};

use crate::card::button;
use crate::corner::deaf;
use crate::icons::{Icon, icon};
use crate::splits::rect;
use crate::theme::{color, status};
use crate::workspace::Workspace;

const WIDE: f32 = 340.0;
/// Until it was drawn once.
const HIGH: f32 = 150.0;

type Answered =
    Box<dyn FnOnce(&mut Workspace, Option<usize>, &mut Window, &mut Context<Workspace>)>;

/// All of its words are shown, however many: whoever asks keeps them few.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub title: SharedString,
    pub words: SharedString,
    pub answers: Vec<SharedString>,
}

pub(crate) struct Asked {
    question: Question,
    answered: Answered,
    /// Where it lies, in the window.
    place: Option<Rect>,
    high: Rc<Cell<f32>>,
}

impl Asked {
    pub(crate) fn place(&self) -> Option<Rect> {
        self.place
    }
}

impl Workspace {
    /// Asks in the corner, in the place of a question that stands there, whose
    /// asker hears no more of it. `answered` has which answer was given, or none
    /// for one that was set aside.
    pub fn ask_corner(
        &mut self,
        question: Question,
        answered: impl FnOnce(&mut Self, Option<usize>, &mut Window, &mut Context<Self>) + 'static,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let place = self.asked.take().and_then(|it| it.place);
        let (answered, high) = (Box::new(answered), Rc::new(Cell::new(HIGH)));
        self.asked = Some(Asked { question, answered, place, high });
        cx.notify();
    }

    /// Nobody has to answer any more.
    pub fn take_question_back(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.asked.take().is_some() {
            cx.notify();
        }
    }

    /// What is asked there now.
    pub fn question(&self) -> Option<&Question> {
        self.asked.as_ref().map(|it| &it.question)
    }

    /// As a press on one of its buttons.
    pub fn answer(&mut self, answer: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(asked) = self.asked.take() {
            (asked.answered)(self, answer, window, cx);
            cx.notify();
        }
    }

    pub(crate) fn asked_shown(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        self.asked.as_ref()?;
        let area = self.corner_area(window, cx);
        let typed = self.typing_places(cx);
        let asked = self.asked.as_mut()?;
        let size = [WIDE, asked.high.get()];
        let place = corner(area, crate::splits::BAR.into(), size, &typed, asked.place);
        asked.place = Some(place);
        let (theme, high) = (self.theme, asked.high.clone());
        let Question { title, words, answers } = asked.question.clone();
        let signal = color(status::SIGNAL);
        let shadow = BoxShadow::new(px(0.), px(4.), black().opacity(0.3)).blur_radius(px(12.));
        let ground = if theme.is_dark { signal } else { theme.orange_text };
        let answers = answers.into_iter().enumerate().map(|(at, name)| {
            let hovered = theme.row_hovered;
            div()
                .id(("an answer", at))
                .role(Role::Button)
                .aria_label(name.clone())
                .flex_none()
                .px(px(9.0))
                .py(px(3.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(theme.border)
                .bg(theme.tab)
                .hover(move |it| it.bg(hovered))
                .debug_selector(|| name.to_string())
                .child(name)
                .on_click(cx.listener(move |this, _, window, cx| this.answer(Some(at), window, cx)))
        });
        let said = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title.clone()))
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(theme.text2)
                    .line_height(px(17.0))
                    .child(words.clone()),
            )
            .child(div().pt(px(4.0)).flex().flex_wrap().gap(px(8.0)).children(answers));
        let aside = button("set the question aside", Icon::CLOSE, px(18.0), "Later", &theme)
            .on_click(cx.listener(|this, _, window, cx| this.answer(None, window, cx)));
        let id = cx.entity_id();
        let measured = canvas(
            move |bounds, _, cx| {
                let now = f32::from(bounds.size.height);
                if (high.replace(now) - now).abs() > 0.5 {
                    cx.notify(id);
                }
            },
            |_, (), _, _| (),
        );
        let question = div()
            .id("question")
            .role(Role::Alert)
            .aria_label(format!("{title}. {words}"))
            .occlude()
            .relative()
            .w(px(place.width))
            .flex()
            .items_start()
            .gap(px(10.0))
            .px(px(12.0))
            .py(px(10.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(signal.opacity(0.6))
            .bg(theme.menu)
            .shadow(vec![shadow])
            .text_size(crate::card::TEXT)
            .text_color(theme.text)
            .map(deaf)
            .child(div().pt(px(1.0)).child(icon(Icon::BELL, px(14.0), ground)))
            .child(said)
            .child(aside)
            .child(measured.absolute().inset_0());
        let at = point(px(place.x), px(place.y));
        Some(deferred(anchored().position(at).child(question)).with_priority(1))
    }
}
