//! The colours of everything around the terminal, made of the terminal's own
//! two so that the window reads as part of it.
//!
//! Three grounds, a step apart: `win` is the window itself, seen only between
//! the cards; `card` is a panel; `term` is the terminal's background.
//! Everything else is text, a hairline, or a tint over one of the three.

use gpui::{Div, Hsla, Rgba, div, prelude::*};
use overterm_settings::status_dot::Shape;
pub use overterm_settings::status_dot::StatusDotKind;

use crate::icons::{Icon, icon};

/// An opaque colour, 0 to 1 each.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tone(pub f64, pub f64, pub f64);

impl Tone {
    pub const WHITE: Self = Self(1.0, 1.0, 1.0);
    pub const BLACK: Self = Self(0.0, 0.0, 0.0);

    /// This one drawn over another.
    fn over(self, ground: Self, alpha: f64) -> Self {
        let mix = |a: f64, b: f64| a * alpha + b * (1.0 - alpha);
        Self(mix(self.0, ground.0), mix(self.1, ground.1), mix(self.2, ground.2))
    }

    /// Moved some of the way to another.
    fn mixed(self, part: f64, with: Self) -> Self {
        with.over(self, part)
    }

    fn alpha(self, alpha: f64) -> Hsla {
        let Self(r, g, b) = self;
        Rgba { r: r as f32, g: g as f32, b: b as f32, a: alpha as f32 }.into()
    }

    /// WCAG's relative luminance.
    fn luminance(self) -> f64 {
        let linear =
            |c: f64| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        0.2126 * linear(self.0) + 0.7152 * linear(self.1) + 0.0722 * linear(self.2)
    }
}

impl From<overterm_layout::Rgb> for Tone {
    fn from(color: overterm_layout::Rgb) -> Self {
        Self(color.0.into(), color.1.into(), color.2.into())
    }
}

impl From<ghostty_vt::Rgb> for Tone {
    fn from(color: ghostty_vt::Rgb) -> Self {
        let part = |one: u8| f64::from(one) / 255.0;
        Self(part(color.r), part(color.g), part(color.b))
    }
}

/// WCAG's contrast, 1 to 21.
fn ratio(a: Tone, b: Tone) -> f64 {
    let (a, b) = (a.luminance(), b.luminance());
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// What text must be to be read on every one of the grounds: more opaque
/// first, then moved toward white or black, whichever reads better there.
fn floored(color: Tone, alpha: f64, grounds: &[Tone], floor: f64) -> (Tone, f64) {
    const STEP: f64 = 0.02;
    let reads =
        |color: Tone, alpha| grounds.iter().all(|it| ratio(color.over(*it, alpha), *it) >= floor);
    let mut more = alpha;
    loop {
        if reads(color, more) {
            return (color, more);
        }
        if more >= 1.0 {
            break;
        }
        more = (more + STEP).min(1.0);
    }
    // By the grounds' luminance: a full blue is as bright as white by its
    // numbers and dark to the eye.
    let worst = |of: Tone| grounds.iter().map(|it| ratio(of, *it)).fold(f64::INFINITY, f64::min);
    let toward = if worst(Tone::WHITE) >= worst(Tone::BLACK) { Tone::WHITE } else { Tone::BLACK };
    let mut part = STEP;
    while part < 1.0 && !reads(color.mixed(part, toward), 1.0) {
        part += STEP;
    }
    (color.mixed(part.min(1.0), toward), 1.0)
}

/// What a selection draws behind text of this colour on this ground, both
/// opaque: away from the text, never toward it.
pub(crate) fn behind(text: Hsla, ground: Hsla) -> Hsla {
    let light = |color: Hsla| {
        let Rgba { r, g, b, .. } = color.into();
        Tone(r.into(), g.into(), b.into()).luminance()
    };
    if light(text) < light(ground) { Tone::WHITE } else { Tone::BLACK }.alpha(0.35)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChromeTheme {
    pub is_dark: bool,

    /// The window itself: the gaps between the cards.
    pub win: Hsla,
    /// The hairline just inside the window's edge, where we draw that.
    pub win_edge: Hsla,
    /// A panel: the strip, the sidebar.
    pub card: Hsla,
    pub term: Hsla,
    /// Around a card, and between its header and its body.
    pub border: Hsla,
    /// Between two panes, on the terminal's ground.
    pub divider: Hsla,
    /// What a card casts on the window; clear on a dark one, where the
    /// hairline is enough.
    pub card_shadow: Hsla,

    pub text: Hsla,
    /// A label beside what it names.
    pub text2: Hsla,
    /// What is read only when looked for.
    pub text3: Hsla,

    /// Behind a small glyph.
    pub icon: Hsla,
    pub row_selected: Hsla,
    pub row_hovered: Hsla,
    /// The selected tab, a step off the strip.
    pub tab: Hsla,
    pub tab_edge: Hsla,
    pub tab_shadow: Hsla,
    pub menu: Hsla,
    pub menu_edge: Hsla,
    /// One of a collapsed island's tabs that has nothing to say.
    pub idle: Hsla,

    /// A program that waits for you, as text.
    pub orange_text: Hsla,
    pub green_text: Hsla,
    pub accent: Hsla,
    pub accent_text: Hsla,

    /// Drawn at high contrast (`accessibility.contrast`, else the system's Increase
    /// Contrast): labels floored at 7:1 and 4.5:1, hairlines and the selection heavier.
    pub high_contrast: bool,
    /// Status dots take shapes besides their colour (`accessibility.statusShapes`, else the
    /// system's Differentiate Without Colour): [`status_dot`].
    pub shapes: bool,
}

/// Whether the chrome is drawn for more contrast, and whether colour may say a status
/// alone: the app's accessibility settings as they stand, the system's answer folded in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Access {
    pub high_contrast: bool,
    pub shapes: bool,
}

impl ChromeTheme {
    pub fn of(background: Tone, foreground: Tone) -> Self {
        Self::of_with(background, foreground, Access::default())
    }

    /// The same, drawn as `access` asks (Swift's `ChromeTheme.apply(highContrast:)`).
    pub fn of_with(background: Tone, foreground: Tone, access: Access) -> Self {
        let high = access.high_contrast;
        // A hairline's or an edge's alpha: heavier at high contrast.
        let edge = |alpha: f64| if high { (alpha * 3.0).min(1.0) } else { alpha };
        // What labels must read at on every ground (A11Y-U1).
        let (second, third) = if high { (7.0, 4.5) } else { (4.5, 3.0) };
        // As people call a colour bright: by its strongest part.
        let is_dark = background.0.max(background.1).max(background.2) < 0.5;
        let by = |dark: f64, light: f64| if is_dark { dark } else { light };
        let (white, black) = (Tone::WHITE, Tone::BLACK);
        // Reads the same over any ground.
        let veil = |alpha: f64| if is_dark { white } else { black }.alpha(alpha);
        // On a dark theme the window is a step down from the terminal and the
        // cards a step up; on a light one all is a step down from white.
        let win = background.mixed(by(0.35, 0.08), black);
        let card = match is_dark {
            true => background.mixed(0.02, white),
            false => background.mixed(0.03, black),
        };
        let grounds = [win, card, background];
        let text = |alpha, floor| {
            let (color, alpha) = floored(foreground, alpha, &grounds, floor);
            color.alpha(alpha)
        };
        let menu = match is_dark {
            true => background.mixed(0.18, white),
            false => background.mixed(0.02, black),
        };
        let tone = |dark: Tone, light: Tone| if is_dark { dark } else { light }.alpha(1.0);
        Self {
            is_dark,
            win: win.alpha(1.0),
            win_edge: veil(edge(0.10)),
            card: card.alpha(1.0),
            term: background.alpha(1.0),
            border: veil(edge(0.08)),
            divider: foreground.alpha(if high { 0.36 } else { 0.18 }),
            card_shadow: black.alpha(by(0.0, 0.10)),
            text: foreground.alpha(1.0),
            text2: text(0.62, second),
            text3: text(0.54, third),
            icon: veil(by(0.08, 0.06)),
            row_selected: veil(if high { by(0.16, 0.12) } else { by(0.08, 0.06) }),
            row_hovered: veil(by(0.05, 0.04)),
            tab: background.mixed(by(0.10, 0.0), white).alpha(1.0),
            tab_edge: veil(edge(by(0.12, 0.10))),
            tab_shadow: black.alpha(by(0.40, 0.12)),
            menu: menu.mixed(0.02, white).alpha(1.0),
            menu_edge: veil(edge(by(0.18, 0.15))),
            idle: veil(by(0.28, 0.22)),
            orange_text: tone(Tone(1.00, 0.70, 0.25), Tone(0.60, 0.29, 0.00)),
            green_text: tone(Tone(0.36, 0.84, 0.48), Tone(0.10, 0.50, 0.22)),
            accent: Tone(0.04, 0.52, 1.00).alpha(1.0),
            accent_text: tone(Tone(0.39, 0.82, 1.00), Tone(0.04, 0.38, 0.79)),
            high_contrast: high,
            shapes: access.shapes,
        }
    }

    /// A colour somebody picked, as words on a card or on a wash of itself
    /// there: as it is where it reads, darker or lighter where it doesn't.
    pub(crate) fn legible(&self, tone: impl Into<Tone>) -> Hsla {
        let tone = tone.into();
        let Rgba { r, g, b, .. } = self.card.into();
        let card = Tone(r.into(), g.into(), b.into());
        let (tone, alpha) = floored(tone, 1.0, &[card, tone.over(card, 0.20)], 3.0);
        tone.alpha(alpha)
    }

    /// Of the terminal's colours as they are configured, not as a program
    /// sets them for itself.
    pub fn of_terminal(settings: &overterm_terminal::TerminalSettings) -> Self {
        let access =
            Access { high_contrast: settings.high_contrast, shapes: settings.status_shapes };
        Self::of_with(settings.colors.background.into(), settings.colors.foreground.into(), access)
    }
}

/// Of the terminal nobody configured: what a view has before it is told.
impl Default for ChromeTheme {
    fn default() -> Self {
        Self::of_terminal(&overterm_terminal::TerminalSettings::default())
    }
}

/// A colour that is the same in every theme.
pub fn color(tone: impl Into<Tone>) -> Hsla {
    tone.into().alpha(1.0)
}

/// A status dot (Swift's `StatusDot`): a plain dot in `ink`, or — where the theme says
/// colour mustn't carry it alone — a check for good, a cross for failed, a ring for on its
/// way, still a dot at rest. What it means is its caller's to say beside it.
pub fn status_dot(kind: StatusDotKind, ink: Hsla, side: gpui::Pixels, theme: &ChromeTheme) -> Div {
    let it = div().flex_none().size(side);
    match kind.shape(theme.shapes) {
        Shape::Dot => it.rounded_full().bg(ink),
        Shape::Ring => it.rounded_full().border(side * 0.22).border_color(ink),
        Shape::Symbol(_) => {
            let picture = if kind == StatusDotKind::Failed { Icon::FAILED } else { Icon::DONE };
            // A little larger than the dot: the glyph inside has to read.
            let grown = side * (9.0 / 7.0);
            it.size(grown).child(icon(picture, grown, ink))
        }
    }
}

/// What a tab is doing, in one hue each.
pub mod status {
    use super::Tone;

    /// Overterm's yellow: look here.
    pub const SIGNAL: Tone = Tone(1.0, 0.882, 0.29);
    /// It waits for you: other news than that it is busy.
    pub const WAITING: Tone = Tone(1.0, 0.624, 0.039);
    pub const WORKING: Tone = Tone(0.039, 0.518, 1.0);
    pub const DONE: Tone = Tone(0.36, 0.78, 0.44);
    pub const FAILED: Tone = Tone(0.94, 0.36, 0.34);
}

#[cfg(test)]
mod tests {
    use super::*;

    const DARK: (Tone, Tone) = (Tone(0.086, 0.090, 0.102), Tone(0.922, 0.922, 0.941));
    const LIGHT: (Tone, Tone) = (Tone::WHITE, Tone(0.114, 0.114, 0.122));

    fn near(a: f64, b: f64, by: f64) -> bool {
        (a - b).abs() <= by
    }

    fn tone(color: Hsla) -> (Tone, f64) {
        let Rgba { r, g, b, a } = color.into();
        (Tone(r.into(), g.into(), b.into()), a.into())
    }

    #[test]
    fn the_ratio_is_wcags() {
        assert!(near(ratio(Tone::WHITE, Tone::BLACK), 21.0, 0.01));
        assert!(near(ratio(Tone::WHITE, Tone::WHITE), 1.0, 0.001));
        assert!(near(ratio(Tone(0.4627, 0.4627, 0.4627), Tone::WHITE), 4.54, 0.02));
    }

    #[test]
    fn text_that_reads_is_left_alone() {
        let kept = floored(Tone::WHITE, 0.62, &[Tone(0.1, 0.1, 0.1)], 4.5);
        assert_eq!(kept, (Tone::WHITE, 0.62));
    }

    #[test]
    fn a_pale_theme_is_raised_and_then_mixed() {
        let (ground, text) = (Tone(0.35, 0.35, 0.35), Tone(0.55, 0.55, 0.55));
        let (color, alpha) = floored(text, 0.62, &[ground], 4.5);
        assert!(alpha == 1.0 && color.0 > text.0 && ratio(color, ground) >= 4.5);
    }

    /// The grounds in their order, whichever way a theme goes.
    #[test]
    fn the_window_is_darker_than_its_cards() {
        for (background, text) in [DARK, LIGHT] {
            let theme = ChromeTheme::of(background, text);
            assert_eq!(theme.is_dark, background == DARK.0);
            let light = |color| tone(color).0.luminance();
            assert!(light(theme.win) < light(theme.card));
            assert_eq!(light(theme.card) > light(theme.term), theme.is_dark);
            // The selected tab is told from the strip.
            assert!(light(theme.tab) > light(theme.card));
        }
    }

    /// High contrast: labels floored at 7:1 and 4.5:1, hairlines three times as heavy.
    #[test]
    fn high_contrast_raises_the_labels_and_the_hairlines() {
        let high = Access { high_contrast: true, shapes: false };
        for (background, text) in [DARK, LIGHT] {
            let (standard, raised) =
                (ChromeTheme::of(background, text), ChromeTheme::of_with(background, text, high));
            assert!(raised.high_contrast && !standard.high_contrast);
            let grounds = [raised.win, raised.card, raised.term].map(|it| tone(it).0);
            for (color, floor) in [(raised.text2, 7.0), (raised.text3, 4.5)] {
                let (color, alpha) = tone(color);
                for ground in grounds {
                    let read = ratio(color.over(ground, alpha), ground);
                    assert!(read >= floor - 0.03, "{background:?}: {read} under {floor}");
                }
            }
            for (was, now) in [
                (standard.border, raised.border),
                (standard.win_edge, raised.win_edge),
                (standard.menu_edge, raised.menu_edge),
                (standard.row_selected, raised.row_selected),
            ] {
                assert!(tone(now).1 > tone(was).1, "{was:?} → {now:?}");
            }
            assert_eq!(raised.text, standard.text, "the text itself is the terminal's");
        }
    }

    #[test]
    fn the_terminals_settings_say_the_access() {
        let settings = overterm_terminal::TerminalSettings {
            high_contrast: true,
            status_shapes: true,
            ..overterm_terminal::TerminalSettings::default()
        };
        let theme = ChromeTheme::of_terminal(&settings);
        assert!(theme.high_contrast && theme.shapes);
        assert!(!ChromeTheme::default().shapes, "colour alone unless asked");
    }

    #[test]
    fn a_picked_colour_reads_on_a_wash_of_itself() {
        for (background, text) in [DARK, LIGHT] {
            let theme = ChromeTheme::of(background, text);
            let card = tone(theme.card).0;
            for picked in overterm_layout::TabColor::ALL {
                let own = Tone::from(picked.rgb());
                let (shown, _) = tone(theme.legible(picked.rgb()));
                assert!(ratio(shown, card) >= 2.98, "{picked:?} on {card:?}");
                assert!(ratio(shown, own.over(card, 0.20)) >= 2.98, "{picked:?} on its wash");
                if theme.is_dark {
                    assert!(near(shown.0, own.0, 0.01), "{picked:?} is itself on a dark theme");
                }
            }
        }
    }

    /// An island's name is typed on its colour, or in it.
    #[test]
    fn a_selection_leaves_its_text_as_legible() {
        for (background, text) in [DARK, LIGHT] {
            let theme = ChromeTheme::of(background, text);
            let card = tone(theme.card).0;
            for picked in overterm_layout::TabColor::ALL {
                let own = Tone::from(picked.rgb());
                let shown = tone(theme.legible(picked.rgb())).0;
                for (text, ground) in
                    [(Tone::BLACK, own), (Tone::WHITE, own), (shown, own.over(card, 0.20))]
                {
                    let (selection, alpha) = tone(behind(text.alpha(1.0), ground.alpha(1.0)));
                    let selected = selection.over(ground, alpha);
                    assert!(ratio(text, selected) >= ratio(text, ground), "{picked:?}, {text:?}");
                }
            }
        }
    }

    /// Every theme there is: a colour of each kind on the other.
    #[test]
    fn text_reads_whatever_the_theme() {
        let steps = [0.0, 0.2, 0.45, 0.55, 0.8, 1.0];
        let tones: Vec<Tone> = steps
            .into_iter()
            .flat_map(|r| steps.map(|g| (r, g)))
            .flat_map(|(r, g)| steps.map(|b| Tone(r, g, b)))
            .collect();
        for background in &tones {
            for text in tones.iter().step_by(7) {
                let theme = ChromeTheme::of(*background, *text);
                let grounds = [theme.win, theme.card, theme.term].map(|it| tone(it).0);
                let reachable = [Tone::WHITE, Tone::BLACK]
                    .map(|end| grounds.iter().map(|it| ratio(end, *it)).fold(f64::MAX, f64::min));
                for (color, wanted) in [(theme.text2, 4.5), (theme.text3, 3.0)] {
                    let (color, alpha) = tone(color);
                    // On a middling ground no colour reaches it: the best one.
                    let floor = f64::min(wanted, reachable[0].max(reachable[1]));
                    for ground in grounds {
                        let read = ratio(color.over(ground, alpha), ground);
                        assert!(read >= floor - 0.03, "{background:?} {text:?} {read}");
                    }
                }
            }
        }
    }
}
