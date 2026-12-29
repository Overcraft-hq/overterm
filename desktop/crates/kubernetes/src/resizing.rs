//! Resize in Place…: a pod's containers with what each asks for and may have, to be typed
//! over. Nothing is changed by it: what is typed is checked, and then asked about.

use futures::future::FutureExt as _;
use gpui::{AnyElement, App, Context as Cx, Div, Entity, Focusable as _, FontWeight};
use gpui::{Subscription, Window, div, prelude::*, px};
use overterm_field::Field;
use overterm_kube::change::{Act, Field as Of, Several, Sizes, Suggested, Typed, spoken};
use overterm_kube_detail::object::Place;
use overterm_window::{color, push, status};

use crate::changing::NOT_ASKED;
use crate::page::{Over, Page};

const RULES: &str = "Only CPU and memory change in place. A value can't be taken away, and the \
                     pod's QoS class stays what it is.";
const FROM_SIZING: &str = "From Sizing: this pod alone changes. The template of its workload \
                           needs it too (Copy as YAML), or the next pod it makes has the old \
                           values.";
const WIDE: f32 = 104.0;

pub struct Resize {
    pub place: Place,
    sizes: Sizes,
    rows: Vec<[Entity<Field>; 4]>,
    is_suggested: bool,
    pub why: Option<String>,
    _hears: Vec<Subscription>,
}

impl Resize {
    pub fn fields(&self) -> impl Iterator<Item = &Entity<Field>> {
        self.rows.iter().flatten()
    }

    fn typed(&self, cx: &App) -> Vec<Typed> {
        let of =
            |row: &[Entity<Field>; 4]| std::array::from_fn(|at| row[at].read(cx).text().to_owned());
        self.rows.iter().map(of).collect()
    }
}

impl Page {
    /// `R`: what is open or selected.
    pub fn open_resize(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        if let Some(places) = self.meant(Act::Resize, cx) {
            self.open_resize_of(places, Vec::new(), window, cx);
        }
    }

    /// With what is `suggested` typed over what the pod has now.
    pub fn open_resize_of(
        &mut self,
        mut places: Vec<Place>,
        suggested: Vec<Suggested>,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        if !self.may(Act::Resize, &places, cx) {
            return;
        }
        let Some(place) = places.pop() else { return };
        let ways = self.clusters.read(cx).ways().cloned();
        let (Some(looks), Some(ways)) = (&self.looks, ways) else { return };
        let context = looks.context.name.clone();
        let reads = cx.background_executor().spawn(ways.sizes(&looks.context, &place));
        self.say(format!("Reading {}…", spoken(&place)), cx);
        self.changing = Some(cx.spawn_in(window, async move |this, cx| {
            let sizes = reads.await;
            let _ = this.update_in(cx, |this, window, cx| {
                (this.changing, this.says) = (None, None);
                let sizes = match sizes {
                    Ok(sizes) => sizes,
                    Err(why) => return this.say(why, cx),
                };
                let is_there = this.is_shown
                    && this.over.is_none()
                    && this.looks.as_ref().is_some_and(|it| it.context.name == context);
                if !is_there {
                    return this.say(NOT_ASKED, cx);
                }
                this.show_resize(place, sizes, &suggested, window, cx);
            });
        }));
    }

    fn show_resize(
        &mut self,
        place: Place,
        sizes: Sizes,
        suggested: &[Suggested],
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        let (mut rows, mut _hears) = (Vec::new(), Vec::new());
        for typed in sizes.with(suggested) {
            rows.push(std::array::from_fn(|at| {
                let (field, hears) = self.asks(Of::ALL[at].title(), window, cx);
                field.update(cx, |it, cx| it.set_text(&typed[at], cx));
                _hears.push(hears);
                field
            }));
        }
        let first: Option<&Entity<Field>> = rows.iter().flatten().next();
        if let Some(first) = first {
            window.focus(&first.focus_handle(cx), cx);
            first.update(cx, |it, cx| it.select_all(cx));
        }
        let is_suggested = !suggested.is_empty();
        let resize = Resize { place, sizes, rows, is_suggested, why: None, _hears };
        self.over = Some(Over::Resize(Box::new(resize)));
        cx.notify();
    }

    /// Tab, from one number to the next.
    pub fn next_size(&mut self, is_back: bool, window: &mut Window, cx: &mut Cx<Self>) {
        let Some(Over::Resize(it)) = &self.over else { return };
        let fields: Vec<_> = it.fields().cloned().collect();
        let has = fields.iter().position(|it| it.focus_handle(cx).is_focused(window));
        let by = if is_back { fields.len() - 1 } else { 1 };
        let next = has.map_or(0, |at| (at + by) % fields.len());
        window.focus(&fields[next].focus_handle(cx), cx);
        fields[next].update(cx, |it, cx| it.select_all(cx));
    }

    /// What is typed goes on to the question, if it can be.
    pub fn resize_typed(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        let Some(Over::Resize(it)) = &mut self.over else { return };
        let typed = it.typed(cx);
        it.why = it.sizes.plan(&typed).err();
        if it.why.is_some() {
            return cx.notify();
        }
        let (place, sizes) = (it.place.clone(), it.sizes.clone());
        self.close_over(window, cx);
        if !self.may(Act::Resize, std::slice::from_ref(&place), cx) {
            return;
        }
        let ways = self.clusters.read(cx).ways().cloned();
        let (Some(looks), Some(ways)) = (&self.looks, ways) else { return };
        let Some(served) = self.served(&place) else { return };
        let asks = ways.asks_to_resize(&looks.context, served, &place, sizes, typed);
        let asks = asks.map(|it| it.map(|it| Several { asked: vec![it], gone: Vec::new() }));
        self.asks_after(format!("Checking… {}", spoken(&place)), asks, window, cx);
    }

    pub fn resize_drawn(&self, it: &Resize, cx: &mut Cx<Self>) -> Div {
        let theme = self.theme;
        let small = || div().flex_none().text_size(px(11.0));
        let line = || div().flex_none().flex().items_center().gap(px(6.0));
        let name = || div().flex_1().min_w_0().truncate().text_color(theme.text);
        let heads = Of::ALL.map(|of| {
            small().w(px(WIDE)).text_color(theme.text3).child(of.title()).into_any_element()
        });
        let rows = it.sizes.containers.iter().zip(&it.rows).map(|(size, row)| {
            let fields = row.iter().map(|it| div().flex_none().w(px(WIDE)).child(it.clone()));
            line().child(name().child(size.container.clone())).children(fields)
        });
        let rows: Vec<AnyElement> = rows.map(IntoElement::into_any_element).collect();
        let rows = div().id("sizes").min_h_0().overflow_y_scroll().flex().flex_col().children(rows);
        let title = div().flex_none().font_weight(FontWeight::SEMIBOLD);
        let resize = push("Resize…", true, &theme)
            .debug_selector(|| "resize it".into())
            .on_click(cx.listener(|this, _, window, cx| this.resize_typed(window, cx)));
        let note =
            it.is_suggested.then(|| small().text_color(theme.orange_text).child(FROM_SIZING));
        let why = it.why.clone();
        let why = why.map(|why| small().text_color(color(status::FAILED)).child(why));
        let rules = small().flex_1().min_w_0().text_color(theme.text3).child(RULES);
        div()
            .debug_selector(|| "resize".into())
            .flex()
            .flex_col()
            .min_h_0()
            .gap(px(8.0))
            .p(px(14.0))
            .child(title.child(format!("Resize {} in place", spoken(&it.place))))
            .children(note)
            .child(line().child(name()).children(heads))
            .child(rows.gap(px(6.0)))
            .children(why)
            .child(line().child(rules).child(resize))
    }
}

#[cfg(test)]
impl Page {
    /// What is typed for each container, and what is wrong with it.
    pub fn resizes(&self, cx: &App) -> Option<(Vec<Typed>, Option<String>)> {
        let Some(Over::Resize(it)) = &self.over else { return None };
        Some((it.typed(cx), it.why.clone()))
    }
}
