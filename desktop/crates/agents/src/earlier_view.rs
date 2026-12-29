//! The list of conversations drawn.

use std::ops::Range;

use gpui::accesskit::Role;
use gpui::{
    AnyElement, Context, FocusHandle, FontWeight, MouseButton, MouseDownEvent, Pixels, Render,
    Window, div, prelude::*, px, uniform_list,
};
use jiff::Timestamp;
use overterm_agents::card::flat;
use overterm_agents::conversations::{Listed, UNREAD};
use overterm_agents::told::ago;
use overterm_resource_list::{filter_box, words};
use overterm_window::{ChromeTheme, Icon, button, icon, panel_header, status, tip};

use crate::sessions::{List, SESSIONS, name_of};

/// Of one row, its name over where and when.
pub(crate) const ROW: Pixels = px(42.0);

/// When somebody wrote to it last.
pub(crate) fn since(it: &Listed) -> String {
    // A log written on a clock that is ahead of ours is of now.
    ago(Timestamp::now().duration_since(it.updated).try_into().unwrap_or_default())
}

/// What it is called: its title, else what was asked in it, else its agent's name for it.
pub(crate) fn title(it: &Listed) -> String {
    flat(it.title.as_ref().or(it.request.as_ref()).unwrap_or(&it.id))
}

impl List {
    fn rows(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let has_keyboard = self.focus.is_focused(window);
        range.filter_map(|row| self.row(row, has_keyboard, cx)).collect()
    }

    fn row(&self, row: usize, has_keyboard: bool, cx: &Context<Self>) -> Option<AnyElement> {
        let (it, theme) = (self.at(row)?, &self.theme);
        let (title, place, since) = (title(it), self.place(it), since(it));
        let runs = self.tab(row).is_some();
        let is_lead = self.lead.as_ref() == Some(&name_of(it));
        let (name, hovered) = (it.agent.name(), theme.row_hovered);
        let says = it.request.as_ref().map(|it| format!("You: {}\n", flat(it)));
        let says = format!("{}{}", says.unwrap_or_default(), it.folder);
        let spoken = format!(
            "{title}, {name}, {place}, {since}{}",
            if runs { ", running in a tab" } else { "" }
        );
        let dot = runs.then(|| {
            let dot = icon(Icon::DISC, px(6.0), overterm_window::color(status::WORKING));
            div().id("runs").flex_none().child(dot).tooltip(tip("Running in a tab", theme))
        });
        let group = format!("session {row}");
        let shows = button(("transcript", row), Icon::SPEECH, px(18.0), "Show Transcript", theme)
            .debug_selector(move || format!("transcript {row}"))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.shows(row, window, cx);
            }));
        let shows = div()
            .flex_none()
            .when(!is_lead, |it| it.invisible().group_hover(group.clone(), |it| it.visible()))
            .child(shows);
        let head = div()
            .flex()
            .items_center()
            .gap(px(5.0))
            .h(px(18.0))
            .children(dot)
            .child(div().flex_1().min_w_0().truncate().text_color(theme.text).child(title))
            .child(shows);
        let below = div()
            .flex()
            .gap(px(4.0))
            .text_size(px(10.5))
            .text_color(theme.text2)
            .child(div().flex_none().child(name))
            .child("·")
            .child(div().min_w_0().text_ellipsis_middle().whitespace_nowrap().child(place))
            .child("·")
            .child(div().flex_none().child(since));
        let row = div()
            .id(("session", row))
            .debug_selector(move || format!("session {row}"))
            .group(group)
            .role(Role::ListItem)
            .aria_label(spoken)
            .aria_selected(is_lead)
            .h(ROW)
            .mx(px(4.0))
            .px(px(8.0))
            .py(px(3.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(match is_lead && has_keyboard {
                true => theme.accent,
                false => gpui::transparent_black(),
            })
            .when(is_lead, |it| it.bg(theme.row_selected))
            .hover(move |it| it.bg(hovered))
            .child(head)
            .child(below)
            .tooltip(tip(says, theme))
            .on_click(cx.listener(move |this, _, window, cx| this.goes_on(row, false, window, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.menu(row, event.position, window, cx);
                }),
            );
        Some(row.into_any_element())
    }

    /// What is said in place of rows.
    fn empty(&self, cx: &Context<Self>) -> Option<String> {
        if !self.lists.is_on(cx) {
            return Some("Sessions are off: Settings ▸ General.".into());
        }
        if self.folder.is_none() {
            return Some("The tab in front is in no folder.".into());
        }
        let Some(read) = &self.read else { return Some("Reading the agents' logs…".into()) };
        if read.listing.conversations.is_empty() {
            return Some(read.listing.nothing(&read.name));
        }
        self.kept.is_empty().then(|| self.words.nothing())
    }
}

/// Around what has the keyboard.
pub(crate) fn ring(focus: &FocusHandle, theme: &ChromeTheme, window: &Window) -> Option<gpui::Div> {
    focus.is_focused(window).then(|| {
        let ring = div().absolute().top_0().left_0().size_full();
        ring.border_1().border_color(theme.accent.opacity(0.5))
    })
}

impl Render for List {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let quiet = || div().px(px(12.0)).text_size(px(10.5)).text_color(theme.text3);
        let again = button("read again", Icon::REFRESH, px(20.0), "Reload", &theme)
            .debug_selector(|| "reload sessions".into())
            .on_click(cx.listener(|this, _, _, cx| this.look(cx)));
        let of = self.read.as_ref().map(|it| it.name.clone());
        let says = match &of {
            Some(name) => format!("The agents' conversations in {name}, the newest first"),
            None => "The agents' conversations in this repository, the newest first".into(),
        };
        let header = panel_header(SESSIONS.name, says, &theme).child(again);
        let listing = self.read.as_ref().map(|it| &it.listing);
        let has_any = listing.is_some_and(|it| !it.conversations.is_empty());
        let filter = has_any.then(|| {
            let filter = filter_box(&self.filter, Icon::SEARCH, &theme);
            div().flex_none().px(px(8.0)).pb(px(6.0)).child(filter)
        });
        let rows = match self.empty(cx) {
            Some(says) => {
                let says = div().px(px(12.0)).py(px(8.0)).text_size(px(12.0)).child(says);
                says.text_color(theme.text3).into_any_element()
            }
            None => uniform_list("sessions", self.kept.len(), cx.processor(Self::rows))
                .track_scroll(&self.scroll)
                .size_full()
                .into_any_element(),
        };
        let older = listing.filter(|it| it.has_more).map(|_| {
            let says = if self.is_reading { "Reading…" } else { "Show older" };
            let help = "The filter looks only at what is listed";
            let older = words("older", says, help, &theme).font_weight(FontWeight::MEDIUM);
            let older = older
                .debug_selector(|| "show older".into())
                .on_click(cx.listener(|this, _, _, cx| this.show_older(cx)));
            div().flex().px(px(6.0)).child(older)
        });
        let without = listing.filter(|it| has_any && it.is_without_opencode);
        let without = without.map(|_| quiet().child("opencode's couldn't be read."));
        let foot = self.read.is_some().then(|| {
            let foot = div().flex().flex_col().flex_none().gap(px(4.0)).py(px(6.0));
            foot.children(older).children(without).child(quiet().child(UNREAD))
        });
        let list = div()
            .id("the sessions")
            .role(Role::List)
            .aria_label("Sessions")
            .flex_1()
            .min_h_0()
            .on_click(cx.listener(|this, _, window, cx| window.focus(&this.focus, cx)))
            .child(rows);
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .text_size(px(12.0))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .child(header)
            .children(filter)
            .child(list)
            .children(foot)
            .children(ring(&self.focus, &theme, window))
    }
}
