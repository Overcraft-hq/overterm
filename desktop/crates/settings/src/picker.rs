//! A colour picked beside its typed `#rrggbb` (Swift's `ColorPicker` on a
//! colour setting's row and on each of the theme editor's wells): a square of
//! saturation and brightness over a strip of hues, both dragged, and a row of
//! swatches — the editor's own sixteen, else a few plain colours. Drawn here, on
//! every system alike; the system's own panel would be another window on each.
//!
//! A setting takes the colour when the drag ends or a swatch is pressed — one
//! write, not one a move —; a theme's well and its typed line follow the drag,
//! since only Save writes the file.

use std::cell::Cell;
use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{
    Bounds, Context, Div, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, SharedString,
    Stateful, canvas, div, linear_color_stop, linear_gradient, prelude::*, px,
};
use overterm_settings::value::Value;
use overterm_themes::ThemeColor;

use crate::gallery::rgb;
use crate::page::{SettingsPage, named};

const WIDE: f32 = 200.0;
const HIGH: f32 = 130.0;
const STRIP: f32 = 12.0;

/// A colour as the picker holds it: its hue kept while it is grey.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Hsv {
    /// 0 to 360.
    pub hue: f64,
    pub saturation: f64,
    pub value: f64,
}

impl Hsv {
    /// `colour` in hue, saturation and brightness; a grey keeps `hue`.
    pub(crate) fn of(colour: ThemeColor, hue: f64) -> Hsv {
        let (red, green, blue) = (colour.red, colour.green, colour.blue);
        let most = red.max(green).max(blue);
        let delta = most - red.min(green).min(blue);
        let saturation = if most <= 0.0 { 0.0 } else { delta / most };
        let hue = if delta <= 0.0 {
            hue
        } else if most == red {
            60.0 * ((green - blue) / delta).rem_euclid(6.0)
        } else if most == green {
            60.0 * ((blue - red) / delta + 2.0)
        } else {
            60.0 * ((red - green) / delta + 4.0)
        };
        Hsv { hue, saturation, value: most }
    }

    pub(crate) fn colour(self) -> ThemeColor {
        let (hue, saturation, value) = (
            self.hue.rem_euclid(360.0),
            self.saturation.clamp(0.0, 1.0),
            self.value.clamp(0.0, 1.0),
        );
        let chroma = value * saturation;
        let x = chroma * (1.0 - ((hue / 60.0).rem_euclid(2.0) - 1.0).abs());
        let (red, green, blue) = match (hue / 60.0) as u32 {
            0 => (chroma, x, 0.0),
            1 => (x, chroma, 0.0),
            2 => (0.0, chroma, x),
            3 => (0.0, x, chroma),
            4 => (x, 0.0, chroma),
            _ => (chroma, 0.0, x),
        };
        let lift = value - chroma;
        ThemeColor::new(red + lift, green + lift, blue + lift)
    }
}

/// Where the picked colour goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Setting(&'static str),
    /// One of the theme editor's wells, by its key in the file.
    Well(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Square,
    Strip,
}

/// The picker that is open.
pub(crate) struct Picking {
    pub target: Target,
    pub hsv: Hsv,
    dragging: Option<Part>,
    square: Rc<Cell<Bounds<Pixels>>>,
    strip: Rc<Cell<Bounds<Pixels>>>,
}

/// The plain colours a setting's picker offers.
pub(crate) const SWATCHES: [(&str, &str); 12] = [
    ("Red", "#ff3b30"),
    ("Orange", "#ff9500"),
    ("Yellow", "#ffcc00"),
    ("Green", "#34c759"),
    ("Teal", "#30b0c7"),
    ("Blue", "#007aff"),
    ("Indigo", "#5856d6"),
    ("Purple", "#af52de"),
    ("Pink", "#ff2d55"),
    ("Gray", "#8e8e93"),
    ("White", "#ffffff"),
    ("Black", "#000000"),
];

/// Where `at` falls in `bounds`, each 0 to 1.
fn fraction(bounds: Bounds<Pixels>, at: Point<Pixels>) -> (f64, f64) {
    let part = |at: Pixels, from: Pixels, size: Pixels| {
        let size = f32::from(size);
        if size <= 0.0 { 0.0 } else { f64::from((f32::from(at - from) / size).clamp(0.0, 1.0)) }
    };
    (
        part(at.x, bounds.origin.x, bounds.size.width),
        part(at.y, bounds.origin.y, bounds.size.height),
    )
}

impl SettingsPage {
    /// The picker for `target`, starting at `now`; pressed again, it goes.
    pub(crate) fn open_picker(
        &mut self,
        target: Target,
        now: Option<ThemeColor>,
        cx: &mut Context<Self>,
    ) {
        if self.picking.as_ref().is_some_and(|it| it.target == target) {
            self.picking = None;
            return cx.notify();
        }
        let now = now.unwrap_or(ThemeColor::new(0.5, 0.5, 0.5));
        self.picking = Some(Picking {
            target,
            hsv: Hsv::of(now, 0.0),
            dragging: None,
            square: Rc::default(),
            strip: Rc::default(),
        });
        cx.notify();
    }

    pub(crate) fn close_picker(&mut self, cx: &mut Context<Self>) {
        if self.picking.take().is_some() {
            cx.notify();
        }
    }

    /// The colour taken where it goes. A setting is written only when `done`.
    pub(crate) fn pick(&mut self, colour: ThemeColor, done: bool, cx: &mut Context<Self>) {
        let Some(picking) = &mut self.picking else { return };
        if done {
            picking.hsv = Hsv::of(colour, picking.hsv.hue);
        }
        match picking.target.clone() {
            Target::Setting(key) => {
                if done {
                    self.hands.set(key, Some(Value::String(colour.hex())), cx);
                }
            }
            Target::Well(key) => {
                let Some(edit) = &mut self.yours.editing else { return };
                edit.colours.insert(key.clone(), colour);
                edit.error = None;
                if let Some((typing, field)) = &edit.typing
                    && *typing == key
                {
                    field.update(cx, |it, cx| it.set_text(&colour.hex(), cx));
                }
            }
        }
        cx.notify();
    }

    fn drag(&mut self, part: Part, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(picking) = &mut self.picking else { return };
        if picking.dragging.is_some_and(|it| it != part) {
            return;
        }
        picking.dragging = Some(part);
        match part {
            Part::Square => {
                let (x, y) = fraction(picking.square.get(), at);
                (picking.hsv.saturation, picking.hsv.value) = (x, 1.0 - y);
            }
            Part::Strip => picking.hsv.hue = fraction(picking.strip.get(), at).0 * 359.999,
        }
        let colour = picking.hsv.colour();
        self.pick(colour, false, cx);
    }

    fn end_drag(&mut self, cx: &mut Context<Self>) {
        let Some(picking) = &mut self.picking else { return };
        if picking.dragging.take().is_some() {
            let colour = picking.hsv.colour();
            self.pick(colour, true, cx);
        }
    }

    /// A swatch of the setting's picker, or one of the editor's sixteen, by its name.
    pub(crate) fn pick_swatch(&mut self, name: &str, cx: &mut Context<Self>) -> Result<(), String> {
        let swatch = self.swatches().into_iter().find(|it| it.0.as_ref() == name);
        let (_, colour) = swatch.ok_or_else(|| format!("no swatch is {name}"))?;
        self.pick(colour, true, cx);
        Ok(())
    }

    /// The editor's sixteen for a well, else the plain colours.
    fn swatches(&self) -> Vec<(SharedString, ThemeColor)> {
        let edit = self.yours.editing.as_ref();
        match (&self.picking.as_ref().map(|it| &it.target), edit) {
            (Some(Target::Well(_)), Some(edit)) => (0..16)
                .filter_map(|at| {
                    let colour = edit.colours.get(&format!("palette {at}"))?;
                    Some((format!("palette {at}").into(), *colour))
                })
                .collect(),
            _ => SWATCHES
                .iter()
                .filter_map(|(name, hex)| Some(((*name).into(), ThemeColor::parse(hex)?)))
                .collect(),
        }
    }

    /// The picker, where `target`'s is open.
    pub(crate) fn picker(&self, target: &Target, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let picking = self.picking.as_ref().filter(|it| it.target == *target)?;
        let theme = self.theme;
        let hsv = picking.hsv;
        let pure = rgb(Hsv { saturation: 1.0, value: 1.0, ..hsv }.colour());
        let (square_at, strip_at) = (picking.square.clone(), picking.strip.clone());
        let marker = div()
            .absolute()
            .left(px(hsv.saturation as f32 * WIDE - 6.0))
            .top(px((1.0 - hsv.value as f32) * HIGH - 6.0))
            .size(px(12.0))
            .rounded_full()
            .border_2()
            .border_color(gpui::white())
            .bg(rgb(hsv.colour()));
        let layer = || div().absolute().top_0().left_0().size_full().rounded(px(4.0));
        let square = div()
            .id("picker square")
            .role(Role::ColorWell)
            .aria_label("Saturation and brightness")
            .relative()
            .flex_none()
            .w(px(WIDE))
            .h(px(HIGH))
            .rounded(px(4.0))
            .bg(pure)
            .child(layer().bg(linear_gradient(
                90.0,
                linear_color_stop(gpui::white(), 0.0),
                linear_color_stop(gpui::white().opacity(0.0), 1.0),
            )))
            .child(layer().bg(linear_gradient(
                180.0,
                linear_color_stop(gpui::black().opacity(0.0), 0.0),
                linear_color_stop(gpui::black(), 1.0),
            )))
            .child(
                canvas(move |bounds, _, _| square_at.set(bounds), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(marker)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.drag(Part::Square, event.position, cx);
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    this.drag(Part::Square, event.position, cx);
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.end_drag(cx)));
        // Six spans between the hues a sixth apart: a gradient has two stops.
        let spans = (0..6).map(|at| {
            let hue = |at: usize| {
                rgb(Hsv { hue: at as f64 * 60.0, saturation: 1.0, value: 1.0 }.colour())
            };
            div().flex_1().h_full().bg(linear_gradient(
                90.0,
                linear_color_stop(hue(at), 0.0),
                linear_color_stop(hue(at + 1), 1.0),
            ))
        });
        let knob = div()
            .absolute()
            .top_0()
            .left(px(hsv.hue as f32 / 360.0 * WIDE - 3.0))
            .w(px(6.0))
            .h_full()
            .rounded(px(2.0))
            .border_2()
            .border_color(gpui::white());
        let strip = div()
            .id("picker hue")
            .role(Role::Slider)
            .aria_label("Hue")
            .relative()
            .flex()
            .flex_none()
            .w(px(WIDE))
            .h(px(STRIP))
            .rounded(px(3.0))
            .overflow_hidden()
            .children(spans)
            .child(
                canvas(move |bounds, _, _| strip_at.set(bounds), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(knob)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.drag(Part::Strip, event.position, cx);
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    this.drag(Part::Strip, event.position, cx);
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.end_drag(cx)));
        let swatches = self.swatches().into_iter().map(|(name, colour)| {
            let press = name.clone();
            div()
                .id(named("swatch", &name))
                .role(Role::Button)
                .aria_label(SharedString::from(format!("{name}: {}", colour.hex())))
                .size(px(14.0))
                .rounded(px(3.0))
                .border_1()
                .border_color(theme.border)
                .bg(rgb(colour))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let _ = this.pick_swatch(&press, cx);
                }))
        });
        let now = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                div()
                    .size(px(16.0))
                    .rounded(px(3.0))
                    .border_1()
                    .border_color(theme.border)
                    .bg(rgb(hsv.colour())),
            )
            .child(self.small(hsv.colour().hex()))
            .child(div().flex_1())
            .child(
                self.button("picker done", "Done")
                    .on_click(cx.listener(|this, _, _, cx| this.close_picker(cx))),
            );
        Some(
            div()
                .id("colour picker")
                .role(Role::Dialog)
                .aria_label("Colour")
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(8.0))
                .p(px(8.0))
                .w(px(WIDE + 18.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(theme.border)
                .bg(theme.menu)
                .child(square)
                .child(strip)
                .child(div().flex().flex_wrap().gap(px(4.0)).children(swatches))
                .child(now),
        )
    }

    /// What a scenario reads of the open picker.
    pub(crate) fn picker_node(&self) -> Option<overterm_window::Node> {
        use overterm_window::Node;
        let picking = self.picking.as_ref()?;
        let target = match &picking.target {
            Target::Setting(key) => (*key).to_owned(),
            Target::Well(key) => key.clone(),
        };
        let mut node = Node::new("dialog")
            .id("settings.picker")
            .text(&format!("{target} · {}", picking.hsv.colour().hex()));
        for (name, _) in self.swatches() {
            let id = format!("settings.picker.swatch.{name}");
            node = node.child(Node::new("button").id(&id).text(&name));
        }
        Some(node.child(Node::new("button").id("settings.picker.done").text("Done")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_goes_round_hue_saturation_and_brightness() {
        for hex in ["#ff3b30", "#34c759", "#007aff", "#123456", "#fedcba", "#808080", "#000000"] {
            let colour = ThemeColor::parse(hex).unwrap();
            assert_eq!(Hsv::of(colour, 0.0).colour().hex(), hex);
        }
        let red = Hsv::of(ThemeColor::parse("#ff0000").unwrap(), 0.0);
        assert_eq!((red.hue, red.saturation, red.value), (0.0, 1.0, 1.0));
        let blue = Hsv::of(ThemeColor::parse("#0000ff").unwrap(), 0.0);
        assert!((blue.hue - 240.0).abs() < 1e-9);
    }

    #[test]
    fn a_grey_keeps_the_hue_it_had() {
        let grey = Hsv::of(ThemeColor::parse("#777777").unwrap(), 200.0);
        assert_eq!((grey.hue, grey.saturation), (200.0, 0.0));
    }

    #[test]
    fn a_press_is_read_as_a_fraction_of_the_part() {
        let bounds = Bounds::new(Point::new(px(10.0), px(20.0)), gpui::size(px(200.0), px(100.0)));
        assert_eq!(fraction(bounds, Point::new(px(110.0), px(70.0))), (0.5, 0.5));
        assert_eq!(fraction(bounds, Point::new(px(-5.0), px(500.0))), (0.0, 1.0), "held within");
        let none = Bounds::default();
        assert_eq!(fraction(none, Point::new(px(3.0), px(3.0))), (0.0, 0.0));
    }
}
