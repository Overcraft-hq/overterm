//! The treemap: the folder that Folders shows, drawn over its list as tiles by size,
//! coloured by class. It is a picture of the list: its rows, its choice, its keys.
//! The list is what says each row to who can't see it.

use gpui::accesskit::Role;
use gpui::{
    Bounds, ClickEvent, Context, Hsla, Pixels, Point, SharedString, TextAlign, TextRun, canvas,
    div, fill, point, prelude::*, px, size,
};
use overterm_disk::rows::Of;
use overterm_disk::rules::Class;
use overterm_disk::text;
use overterm_disk::treemap::{self, Direction, Rect, Tile};
use overterm_window::ChromeTheme;

use crate::folders::Folder;
use crate::making::Row;
use crate::page::DiskPage;
use crate::rows::Section;

const HIGH: Pixels = px(240.0);
const SMALL: Pixels = px(11.0);
const LINE: Pixels = px(15.0);

const ONLY_CHECKOUTS: &str = "The treemap draws a checkout: open one in Folders, and m draws it";
const NOT_CHANGES: &str = "The treemap draws the folder, not its changes: leave Changes first";
const NOT_CLASSED: &str = "Git didn’t say what is what in this folder: there is nothing to colour";

/// What comes back is warm, what doesn't is cool.
fn color(folder: &Folder, theme: &ChromeTheme) -> Hsla {
    match folder.row.class.filter(|_| folder.row.of == Of::Folder) {
        Some(Class::Build) => theme.orange_text,
        Some(Class::Dependencies) => theme.accent_text,
        Some(Class::Cache) => theme.green_text,
        Some(Class::Source | Class::State) => theme.text2,
        Some(Class::NotRecognised) | None => theme.text3,
    }
}

struct Drawn {
    name: SharedString,
    size: SharedString,
    color: Hsla,
    is_chosen: bool,
    is_rest: bool,
}

impl DiskPage {
    /// Why the folder that is shown can't be drawn.
    fn no_map(&self) -> Option<&'static str> {
        let Some(opened) = self.opened_folder() else { return Some(ONLY_CHECKOUTS) };
        if self.shows_changes {
            return Some(NOT_CHANGES);
        }
        if opened.reading.how.checkout.is_none() {
            return Some(ONLY_CHECKOUTS);
        }
        (!opened.reading.classes.is_read).then_some(NOT_CLASSED)
    }

    pub(crate) fn map_is_shown(&self) -> bool {
        self.shows_map && self.section == Section::Folders && self.no_map().is_none()
    }

    /// `m`. On a checkout in Checkouts it opens that one with it.
    pub(crate) fn toggle_map(&mut self, cx: &mut Context<Self>) {
        match self.section {
            Section::Checkouts => {
                let Some(path) = self.chosen_checkout().map(|it| it.path.clone()) else {
                    return self.refuse(ONLY_CHECKOUTS, cx);
                };
                self.shows_map = true;
                self.shows_changes = false;
                self.open_checkout(path, cx);
            }
            Section::Folders if self.shows_map => self.shows_map = false,
            Section::Folders => match self.no_map() {
                Some(why) => return self.refuse(why, cx),
                None => self.shows_map = true,
            },
            _ => return self.refuse(ONLY_CHECKOUTS, cx),
        }
        cx.notify();
    }

    fn sizes(&self) -> Vec<u64> {
        let of = |row: &Row| match row {
            Row::Folder(it) if it.row.of != Of::PassedOver => it.row.size,
            _ => 0,
        };
        self.made().map(|it| it.rows.iter().map(of).collect()).unwrap_or_default()
    }

    /// Where it was drawn last.
    fn tiles(&self) -> Vec<Tile> {
        layout(&self.sizes(), self.map_at.get())
    }

    /// ← and →, to the tile beside.
    pub(crate) fn step_tile(&mut self, is_right: bool, cx: &mut Context<Self>) {
        let of = self.part().listing.chosen.lead();
        let of = of.and_then(|it| self.made()?.places.get(it).copied());
        let direction = if is_right { Direction::Right } else { Direction::Left };
        if let Some(next) = treemap::neighbour(&self.tiles(), of, direction) {
            self.choose_tile(next, cx);
        }
    }

    fn choose_tile(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(name) = self.row(at).map(Row::at) else { return };
        self.said = None;
        let listing = &mut self.part_mut().listing;
        listing.chosen.one(name);
        listing.show(at);
        cx.notify();
    }

    fn press_tile(&mut self, event: &ClickEvent, cx: &mut Context<Self>) {
        let at = event.position() - self.map_at.get().origin;
        let tile = treemap::tile_at(&self.tiles(), at.x.into(), at.y.into());
        let Some(tile) = tile else { return };
        self.choose_tile(tile.item, cx);
        let path = match self.row(tile.item) {
            Some(Row::Folder(it)) if it.row.of == Of::Folder => it.row.path.clone(),
            _ => return,
        };
        if event.click_count() == 2 {
            self.enter(&path, cx);
        }
    }

    pub(crate) fn map(&self, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        if !self.map_is_shown() {
            return None;
        }
        let theme = self.theme;
        let chosen = &self.part().listing.chosen;
        let of = |row: &Row| {
            let Row::Folder(it) = row else { return None };
            Some(Drawn {
                name: it.row.name.clone().into(),
                size: text::at_least(it.row.size, it.row.is_at_least).into(),
                color: color(it, &theme),
                is_chosen: chosen.contains(&row.at()),
                is_rest: it.row.of == Of::Smaller,
            })
        };
        let drawn: Vec<Option<Drawn>> = self.made()?.rows.iter().map(of).collect();
        let (sizes, map_at) = (self.sizes(), self.map_at.clone());
        let paint = canvas(
            move |bounds, _, _| {
                map_at.set(bounds);
                layout(&sizes, bounds)
            },
            move |bounds, tiles, window, cx| {
                for tile in tiles {
                    let Some(Some(it)) = drawn.get(tile.item) else { continue };
                    let Rect { x, y, width, height } = tile.rect;
                    let at = bounds.origin + point(px(x as f32 + 1.0), px(y as f32 + 1.0));
                    let place = size(px(width as f32 - 2.0), px(height as f32 - 2.0));
                    if place.width < px(1.0) || place.height < px(1.0) {
                        continue;
                    }
                    let place = Bounds::new(at, place);
                    let round = px(4.0).min(place.size.width / 4.0).min(place.size.height / 4.0);
                    let ground = it.color.opacity(if it.is_rest { 0.12 } else { 0.28 });
                    let edge = if it.is_chosen { theme.accent } else { it.color.opacity(0.55) };
                    let quad = fill(place, ground).corner_radii(round).border_color(edge);
                    let wide = if it.is_chosen { px(2.5) } else { px(1.0) };
                    window.paint_quad(quad.border_widths(wide));
                    // Only where it can be read.
                    if place.size.width <= px(54.0) || place.size.height <= px(18.0) {
                        continue;
                    }
                    let mask = gpui::ContentMask { bounds: place.dilate(px(-5.0)) };
                    window.with_content_mask(Some(mask), |window| {
                        let mut line = |words: &SharedString, down: Pixels, color: Hsla| {
                            let at = place.origin + point(px(6.0), down);
                            write(words, at, color, window, cx);
                        };
                        line(&it.name, px(4.0), theme.text);
                        if place.size.height > px(38.0) {
                            line(&it.size, px(19.0), theme.text2);
                        }
                    });
                }
            },
        );
        let map = div()
            .id("treemap")
            .role(Role::Image)
            .aria_label(self.map_words())
            .size_full()
            .child(paint.size_full())
            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                window.focus(&this.focus, cx);
                this.press_tile(event, cx);
            }));
        let place = div().flex_none().h(HIGH).w_full().p(px(8.0));
        Some(place.border_b_1().border_color(theme.border).child(map))
    }

    /// The largest by name; the list has the rest.
    fn map_words(&self) -> String {
        let rows = self.made().map(|it| &it.rows[..]).unwrap_or_default();
        let one = |row: &Row| match row {
            Row::Folder(it) if matches!(it.row.of, Of::Folder | Of::File) && it.row.size > 0 => {
                Some((it.row.size, it.row.name.clone()))
            }
            _ => None,
        };
        let mut all: Vec<(u64, String)> = rows.iter().filter_map(one).collect();
        all.sort_by_key(|it| std::cmp::Reverse(it.0));
        if all.is_empty() {
            return "Treemap: nothing to draw".to_owned();
        }
        let all = all.iter().take(3).map(|(size, name)| format!("{name} {}", text::size(*size)));
        let all = all.collect::<Vec<_>>().join(", ");
        format!("Treemap, largest first: {all} — the list below has every row")
    }
}

fn layout(sizes: &[u64], bounds: Bounds<Pixels>) -> Vec<Tile> {
    let (width, height) = (bounds.size.width.into(), bounds.size.height.into());
    treemap::layout(sizes, Rect { x: 0.0, y: 0.0, width, height })
}

fn write(
    words: &SharedString,
    at: Point<Pixels>,
    color: Hsla,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) {
    // Names are the disk's, and a line is a line.
    let words: String = words.chars().map(|it| if it.is_control() { ' ' } else { it }).collect();
    let run = TextRun {
        len: words.len(),
        font: window.text_style().font(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window.text_system().shape_line(words.into(), SMALL, &[run], None);
    let _ = line.paint(at, LINE, TextAlign::Left, None, window, cx);
}
