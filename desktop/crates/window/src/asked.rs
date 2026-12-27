//! A question of an agent's, drawn outside its pane: what it is about, and its
//! choices. A yes allows all of what it is about, so it is there once all of that
//! was in sight ([`Sight`]), and a list scrolls. The list of what waits and the
//! pictures of the tabs both draw it by this.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{App, Div, Font, FontFeatures, Hsla, Stateful, canvas, div, font, prelude::*, px};
use overterm_agents::question::{Choice, Question};

use crate::theme::{ChromeTheme, color, status};

/// Of one question: for each of its lines whether its upper and its lower end were
/// in sight. One that is broken over many rows may never be whole at once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sight(Vec<[bool; 2]>);

impl Sight {
    /// The line at `at` was drawn from `top` to `bottom`, where from `first` to
    /// `last` can be seen. Whether that is news.
    pub fn see(&mut self, at: usize, (top, bottom): (f32, f32), (first, last): (f32, f32)) -> bool {
        /// Less than a point is no line that is cut.
        const NEAR: f32 = 0.5;
        if self.0.len() <= at {
            self.0.resize(at + 1, [false; 2]);
        }
        let is_there = |edge: f32| edge >= first - NEAR && edge <= last + NEAR && first < last;
        let before = self.0[at];
        let ends = &mut self.0[at];
        ends[0] |= is_there(top);
        ends[1] |= is_there(bottom);
        *ends != before
    }

    /// So many lines from the first on, without one missing between.
    pub fn count(&self) -> usize {
        self.0.iter().take_while(|it| **it == [true; 2]).count()
    }
}

/// Each sign as it was written: `->` is no arrow to who has to read a command.
pub fn plain() -> Font {
    Font { features: FontFeatures::disable_ligatures(), ..font(overterm_fonts::TEXT) }
}

/// The first `shown` lines of what a question is about, each whole, over as many
/// rows as it takes: one that is cut hides what is allowed with it. `sight` hears
/// which of them can be seen, and `news` is called when that is more.
pub fn about(
    question: &Question,
    shown: usize,
    sight: &Rc<RefCell<Sight>>,
    theme: &ChromeTheme,
    news: impl Fn(&mut App) + Clone + 'static,
) -> Div {
    let lines = question.about.iter().take(shown).enumerate().map(|(at, line)| {
        let (sight, news) = (sight.clone(), news.clone());
        let seen = canvas(
            move |bounds, window, cx| {
                let ends =
                    |it: gpui::Bounds<gpui::Pixels>| (f32::from(it.top()), f32::from(it.bottom()));
                let mask = window.content_mask().bounds;
                if sight.borrow_mut().see(at, ends(bounds), ends(mask)) {
                    cx.defer(move |cx| news(cx));
                }
            },
            |_, (), _, _| (),
        );
        // A change has the number of its line before the sign.
        let sign = line.trim_start_matches(|it: char| it.is_ascii_digit() || it == ' ');
        let ink = match sign.chars().next() {
            Some('+') => theme.green_text,
            Some('-') => color(status::FAILED),
            _ => theme.text2,
        };
        let text = if line.is_empty() { " ".to_owned() } else { line.clone() };
        div().relative().text_color(ink).child(text).child(seen.absolute().inset_0())
    });
    div().font(plain()).children(lines.collect::<Vec<_>>())
}

/// A choice as a button, all of it: what is cut may say what is allowed. `can`:
/// it may be taken by now.
pub fn choice(
    it: &Choice,
    key: Option<&'static str>,
    can: bool,
    theme: &ChromeTheme,
) -> Stateful<Div> {
    let (hovered, ring) = (theme.row_hovered, theme.accent);
    let is_first = it.is_marked && can;
    let ink: Hsla = match (can, is_first) {
        (false, _) => theme.text3,
        (_, true) => gpui::white(),
        _ => theme.text,
    };
    let key = key.map(|key| div().flex_none().opacity(0.7).child(key));
    div()
        .id(("choice", usize::from(it.number)))
        .role(Role::Button)
        .aria_label(match can {
            true => it.label.clone(),
            false => format!("{}, not to be taken yet", it.label),
        })
        .tab_index(0)
        .flex()
        .gap(px(8.0))
        .px(px(10.0))
        .py(px(5.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(gpui::transparent_black())
        .focus_visible(move |style| style.border_color(ring))
        .bg(if is_first { theme.accent } else { theme.icon })
        .when(can && !is_first, |it| it.hover(move |style| style.bg(hovered)))
        .text_color(ink)
        .child(div().flex_none().child(format!("{}.", it.number)))
        // All of it: what is cut may say what is allowed.
        .child(div().flex_1().min_w_0().child(it.label.clone()))
        .children(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_counts_once_both_its_ends_were_there() {
        let mut sight = Sight::default();
        let lines = |sight: &mut Sight, scrolled: f32| {
            let line =
                |at: usize| (at as f32 * 10.0 - scrolled, at as f32 * 10.0 + 10.0 - scrolled);
            for at in 0..10 {
                sight.see(at, line(at), (0.0, 45.0));
            }
            sight.count()
        };
        // The fifth is cut in the middle.
        assert_eq!(lines(&mut sight, 0.0), 4);
        assert_eq!(lines(&mut sight, 0.0), 4);
        // Scrolled past some: what is between wasn't there.
        assert_eq!(lines(&mut sight, 55.0), 4);
        assert_eq!(lines(&mut sight, 20.0), 10);
        // One that is higher than the list, seen from end to end.
        let mut long = Sight::default();
        assert!(long.see(0, (0.0, 100.0), (0.0, 45.0)));
        assert_eq!(long.count(), 0);
        assert!(!long.see(0, (-30.0, 70.0), (0.0, 45.0)));
        assert!(long.see(0, (-60.0, 40.0), (0.0, 45.0)));
        assert_eq!(long.count(), 1);
        // Where nothing can be seen nothing was.
        let mut hidden = Sight::default();
        assert!(!hidden.see(0, (0.0, 0.0), (0.0, 0.0)));
        assert_eq!(hidden.count(), 0);
    }
}
