//! The view at the right, as a window has it, and the gauge that its button is in the strip.

use std::path::Path;

use gpui::{
    AnyView, App, Context, Entity, EntityId, FocusHandle, KeyDownEvent, Render, ScrollHandle,
    SharedString, Subscription, WeakEntity, Window, div, prelude::*, px,
};
use jiff::Timestamp;
use overterm_usage::quota::Level;
use overterm_usage::totals::{Cut, Period};
use overterm_window::{
    About, ChromeTheme, Front, Gauge, Icon, Panel, Stands, Workspace, button, color, panel_header,
    status,
};

use crate::known::Usage;

pub static USAGE: About = About {
    id: "usage",
    name: "Usage",
    icon: Icon::GAUGE,
    key: Some(("alt-cmd-u", "ctrl-shift-x u")),
    stands: Stands::Right,
    commands: &[],
};

/// The view as a window has it.
pub struct Page(pub(crate) Entity<View>);

impl Page {
    pub fn new(usage: Entity<Usage>, home: &Path, cx: &mut Context<Workspace>) -> Self {
        // The strip has the gauge.
        cx.observe(&usage, |_, _, cx| cx.notify()).detach();
        let (workspace, home) = (cx.weak_entity(), home.to_string_lossy().into_owned());
        Self(cx.new(|cx| View {
            _leaving: cx.on_release(|this: &mut View, cx| {
                // A window that closes doesn't say first that nobody sees its page.
                let page = this.page;
                this.usage.update(cx, |it, cx| it.set_shown(page, false, cx));
            }),
            page: cx.entity_id(),
            _following: cx.observe(&usage, |_, _, cx| cx.notify()),
            usage,
            workspace,
            home,
            theme: ChromeTheme::default(),
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            cut: Cut::Project,
        }))
    }
}

pub(crate) fn ink(level: Level, theme: &ChromeTheme) -> gpui::Hsla {
    match level {
        Level::Easy => theme.accent_text,
        Level::Close => theme.orange_text,
        Level::Spent => color(status::FAILED),
    }
}

impl Panel for Page {
    fn about(&self) -> &'static About {
        &USAGE
    }

    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.read(cx).focus.clone()
    }

    fn set_shown(&self, shown: bool, _: &mut Window, cx: &mut App) {
        let page = self.0.entity_id();
        let usage = self.0.read(cx).usage.clone();
        usage.update(cx, |it, cx| it.set_shown(page, shown, cx));
    }

    fn look_at(&self, _: &Front, _: &mut Window, _: &mut App) {}

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| {
            it.theme = *theme;
            cx.notify();
        });
    }

    fn gauge(&self, cx: &App) -> Option<Gauge> {
        let view = self.0.read(cx);
        let (usage, theme) = (view.usage.read(cx), &view.theme);
        if !usage.options(cx).gauge_in_strip || usage.limits.as_ref()?.is_empty() {
            return None;
        }
        let now = Timestamp::now();
        let Some((agent, meter)) = usage.tightest(now) else {
            let says = match usage.limits.iter().flatten().all(|it| it.quotas.is_empty()) {
                true => "Usage: no agent has written its limits down",
                false => "Usage: every limit’s time has begun anew since it was written down",
            };
            return Some(Gauge { words: "—".into(), ink: theme.text3, says: says.into() });
        };
        let ink = match meter.level(now) {
            Level::Easy => theme.text2,
            level => ink(level, theme),
        };
        let says = format!("Usage: {} {}: {}", agent.name(), meter.name, meter.spoken(now));
        Some(Gauge { words: meter.reading(now).into(), ink, says: says.into() })
    }
}

pub(crate) struct View {
    pub usage: Entity<Usage>,
    workspace: WeakEntity<Workspace>,
    pub home: String,
    pub theme: ChromeTheme,
    focus: FocusHandle,
    scroll: ScrollHandle,
    cut: Cut,
    page: EntityId,
    _following: Subscription,
    _leaving: Subscription,
}

impl View {
    /// The one that is chosen, or the first where a day alone is shown.
    pub fn cut(&self, period: Period) -> Cut {
        if period.cuts().contains(&self.cut) { self.cut } else { Cut::Project }
    }

    pub fn set_cut(&mut self, cut: Cut, cx: &mut Context<Self>) {
        self.cut = cut;
        cx.notify();
    }

    pub fn set_period(&self, period: Period, cx: &mut Context<Self>) {
        self.usage.update(cx, |it, cx| it.set_period(period, cx));
    }

    fn close(&self, window: &mut Window, cx: &mut Context<Self>) {
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.close_aside(USAGE.id, window, cx));
        });
    }

    fn scrolls(&self, by: f32) {
        let mut at = self.scroll.offset();
        at.y = (at.y - px(by)).clamp(-self.scroll.max_offset().y, px(0.0));
        self.scroll.set_offset(at);
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let page = f32::from(self.scroll.bounds().size.height) * 0.9;
        let period = self.usage.read(cx).period;
        match event.keystroke.key.as_str() {
            "up" | "k" => self.scrolls(-40.0),
            "down" | "j" => self.scrolls(40.0),
            "pageup" => self.scrolls(-page),
            "pagedown" => self.scrolls(page),
            "home" => self.scrolls(f32::MIN),
            "end" => self.scrolls(f32::MAX),
            "r" => self.usage.update(cx, |it, cx| it.asks_again(cx)),
            "1" => self.set_period(Period::Today, cx),
            "2" => self.set_period(Period::Week, cx),
            "3" => self.set_period(Period::Month, cx),
            "c" => {
                let (cuts, now) = (period.cuts(), self.cut(period));
                let at = cuts.iter().position(|it| *it == now).unwrap_or_default();
                self.set_cut(cuts[(at + 1) % cuts.len()], cx);
            }
            "escape" => self.close(window, cx),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let again =
            button("read again", Icon::REFRESH, px(20.0), "Ask the agents again  r", &theme)
                .debug_selector(|| "ask again".into())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.usage.update(cx, |it, cx| it.asks_again(cx));
                }));
        let close = button("close the usage", Icon::CLOSE, px(20.0), "Close", &theme)
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let is_reading = self.usage.read(cx).is_reading();
        let reading = is_reading.then(|| {
            div().flex_none().text_size(px(10.5)).text_color(theme.text3).child("Reading…")
        });
        let says: SharedString = "What is left of the agents’ limits, and what they used".into();
        let header = panel_header(USAGE.name, says, &theme).children(reading).child(again);
        let ring = self.focus.is_focused(window) && window.last_input_was_keyboard();
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .text_size(px(12.0))
            .text_color(theme.text)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .child(header.child(close))
            .child(
                div()
                    .id("usage")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(self.body(cx)),
            )
            .when(ring, |it| {
                let ring = div().absolute().inset_0().border_1().border_color(theme.accent);
                it.child(ring.rounded(px(8.0)))
            })
    }
}
