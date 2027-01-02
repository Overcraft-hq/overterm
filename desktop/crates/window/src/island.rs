//! An island in the strip: its chip, its tabs and a + of its own, on a wash of
//! its colour, so that the run is seen as one thing.

use gpui::accesskit::Role;
use gpui::{
    AnyElement, App, Context, Div, FontWeight, Hsla, KeyDownEvent, MouseButton, MouseDownEvent,
    SharedString, Stateful, div, prelude::*, px,
};
use overterm_layout::{Activity, Group, GroupId, Mark, Tab, TabId, Tile};

use crate::card::tip;
use crate::icons::{Icon, icon};
use crate::strip::{Card, INSET, NESTED, Strip};
use crate::theme::{ChromeTheme, behind, color, status};
use crate::tile;
use crate::workspace::Workspace;

const RADIUS: gpui::Pixels = px(11.0);

/// The island you are in is the brighter one: with four of them, which that is
/// has to be seen without reading a name.
fn wash(group: &Group, it: &Workspace) -> Hsla {
    let holds = it.tabs.selected().and_then(Tab::group) == Some(group.id);
    color(group.color.rgb()).opacity(if holds { 0.16 } else { 0.09 })
}

/// What a tab in it lies on, opaque.
pub(crate) fn ground(id: GroupId, it: &Workspace) -> Option<Hsla> {
    Some(it.theme.card.blend(wash(it.tabs.group(id)?, it)))
}

/// Its name's colour on its chip, and a selection's behind that.
pub(crate) fn ink(group: &Group, it: &Workspace) -> (Hsla, Hsla) {
    let chip = Chip::of(group, it);
    let text = chip.ink(chip.holds);
    let own = color(group.color.rgb());
    let ground = if chip.holds { own } else { it.theme.card.blend(wash(group, it)) };
    (text, behind(text, ground))
}

/// What it is while it follows the pointer.
pub(crate) fn likeness(id: GroupId, it: &Workspace, cx: &App) -> Option<Stateful<Div>> {
    let chip = Chip::of(it.tabs.group(id)?, it);
    let shown: Vec<&Tab> = match chip.collapsed {
        true => Vec::new(),
        false => it.tabs.in_group(id).collect(),
    };
    let tabs = shown.into_iter().map(|tab| {
        let place = it.places.get(tab.id).map(|it| it.size.width);
        let card = Card::of(tab, it, cx).draw(None).when_some(place, Styled::w);
        div().flex_none().px(px(2.0)).child(card)
    });
    let ground = ground(id, it)?;
    let island = div().id("island").flex().items_center().p(INSET).rounded(RADIUS).bg(ground);
    Some(island.child(chip.draw(None)).children(tabs))
}

impl Strip {
    pub(crate) fn island(
        &self,
        id: GroupId,
        tabs: &[TabId],
        it: &Workspace,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let group = it.tabs.group(id)?;
        let theme = it.theme;
        let tint = color(group.color.rgb());
        let (chip, takes) = (Chip::of(group, it), self.takes(id));
        let name = it.name_of(id).map(|it| it.clone().into_any_element());
        let handle = chip
            .draw(name)
            .child(self.places.note(id.into()))
            // From the name to what is under it.
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "tab" {
                    cx.stop_propagation();
                    this.tell(cx, |it, cx| it.walk_under(window, cx));
                }
            }))
            .when(it.name_of(id).is_none(), |element| {
                element.tooltip(tip(chip.says(tabs, it), &theme)).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event, window, cx| {
                        this.pressed(id.into(), event, window, cx);
                    }),
                )
            })
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.tell(cx, |it, cx| it.part_menu(id.into(), event.position, window, cx));
                }),
            );
        let new = format!("New Tab in {}", group.name);
        let new = div()
            .id("new tab in it")
            .role(Role::Button)
            .aria_label(new.clone())
            .occlude()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(px(20.0))
            .h(px(24.0))
            .rounded(px(6.0))
            .hover(move |style| style.bg(tint.opacity(0.2)))
            .child(icon(Icon::PLUS, px(12.0), chip.ink(false)))
            .tooltip(tip(new, &theme))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.tell(cx, |it, cx| it.new_tab_in(id, window, cx));
            }));
        let edge = match (takes, chip.holds) {
            (true, _) => Some((tint, px(2.0))),
            (false, true) => Some((tint.opacity(0.5), px(1.0))),
            _ => None,
        };
        let edge = edge.map(|(color, width)| {
            let edge = div().absolute().top_0().left_0().size_full().rounded(RADIUS);
            edge.border_color(color).border(width)
        });
        let island = div()
            .id(("island", id.number()))
            .role(Role::Group)
            .aria_label(group.name.clone())
            .relative()
            .flex()
            .items_center()
            .p(INSET)
            .rounded(RADIUS)
            .bg(if takes { tint.opacity(0.26) } else { wash(group, it) })
            .when(self.is_dragged(id), |it| it.opacity(0.0))
            .children(edge)
            // Under its chip, whatever is asked about it.
            .child(div().relative().child(handle).children(self.popover(id, it, cx)))
            .when(!chip.collapsed, |island| {
                island.children(tabs.iter().filter_map(|tab| self.tab(*tab, it, cx))).child(new)
            });
        Some(div().flex_none().px(px(3.0)).child(island).into_any_element())
    }
}

/// The island's handle: its colour, its name and, collapsed, what is in it.
struct Chip {
    id: GroupId,
    name: SharedString,
    theme: ChromeTheme,
    tone: overterm_layout::TabColor,
    collapsed: bool,
    /// The selected tab is in it.
    holds: bool,
    inside: Vec<(Option<Tile>, Activity)>,
}

impl Chip {
    fn of(group: &Group, it: &Workspace) -> Self {
        let inside = it.tabs.in_group(group.id);
        let inside = inside.map(|tab| (it.tiles(tab).into_iter().next(), tab.activity.clone()));
        Self {
            id: group.id,
            name: group.name.clone().into(),
            theme: it.theme,
            tone: group.color,
            collapsed: group.is_collapsed(),
            holds: it.tabs.selected().and_then(Tab::group) == Some(group.id),
            inside: inside.collect(),
        }
    }

    /// Its name's colour: on the chip filled with the island's, or on a wash
    /// of it.
    fn ink(&self, filled: bool) -> Hsla {
        if filled { gpui::hsla(0.0, 0.0, 0.08, 1.0) } else { self.theme.legible(self.tone.rgb()) }
    }

    fn says(&self, tabs: &[TabId], it: &Workspace) -> SharedString {
        if !self.collapsed {
            return format!("Collapse {}", self.name).into();
        }
        let inside = tabs.iter().filter_map(|id| it.tabs.get(*id));
        let inside = inside.map(|tab| format!("{}: {}", tab.title(), tab.activity.words()));
        let lines = std::iter::once(format!("Expand {}", self.name)).chain(inside);
        lines.collect::<Vec<_>>().join("\n").into()
    }

    fn draw(&self, field: Option<AnyElement>) -> Stateful<Div> {
        let tint = color(self.tone.rgb());
        let (height, radius) = NESTED;
        let state = if self.collapsed { "collapsed" } else { "open" };
        let words = format!("{}, group, {} tabs, {state}", self.name, self.inside.len());
        let name = match field {
            Some(field) => div().min_w(px(90.0)).child(field),
            None => div().whitespace_nowrap().child(self.name.clone()),
        };
        div()
            .id(("chip", self.id.number()))
            .role(Role::Button)
            .aria_label(words)
            .relative()
            .occlude()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .h(height)
            .px(px(10.0))
            .rounded(radius)
            .font_weight(FontWeight::BOLD)
            .text_color(self.ink(self.holds))
            .map(|chip| match self.holds {
                true => chip.bg(tint),
                false => {
                    let hovered = tint.opacity(0.30);
                    chip.bg(tint.opacity(0.20)).hover(move |style| style.bg(hovered))
                }
            })
            .child(name)
            .when(self.collapsed, |chip| {
                chip.child(self.stack()).children(self.news()).child(self.segments())
            })
    }

    /// The first three in it, one over another: how many, and of what sort.
    fn stack(&self) -> Div {
        let theme = &self.theme;
        div().flex().children(self.inside.iter().take(3).enumerate().map(|(at, (tile, _))| {
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(18.0))
                .when(at > 0, |it| it.ml(px(-5.0)))
                .rounded_full()
                .bg(theme.tab)
                .border(px(1.5))
                .border_color(theme.win)
                .children(tile.map(|it| tile::glyph(&it, px(9.0), theme.text2)))
        }))
    }

    /// Whether anything in it wants you, else whether anything works.
    fn news(&self) -> Option<Div> {
        let any = |of: fn(&Activity) -> bool| self.inside.iter().any(|it| of(&it.1));
        match () {
            () if any(Activity::needs_attention) => Some(tile::waiting(px(6.0))),
            () if any(Activity::is_working) => {
                Some(tile::spinner(px(11.0), color(status::WORKING)))
            }
            () => None,
        }
    }

    /// One for each tab along its foot, in the colour of how it is.
    fn segments(&self) -> Div {
        let line = div().absolute().left_0().bottom(px(3.0)).w_full().px(px(8.0));
        line.flex().gap(px(2.0)).children(self.inside.iter().map(|(_, activity)| {
            let tone = tone(activity).map_or(self.theme.idle, color);
            div().flex_1().h(px(3.0)).rounded_full().bg(tone)
        }))
    }
}

/// How a tab is, as a colour; None for one that has nothing to say.
pub(crate) fn tone(activity: &Activity) -> Option<crate::theme::Tone> {
    match activity.mark() {
        Mark::Waiting => Some(status::WAITING),
        Mark::Failed => Some(status::FAILED),
        Mark::Done => Some(status::DONE),
        Mark::None => activity.is_working().then_some(status::WORKING),
    }
}
