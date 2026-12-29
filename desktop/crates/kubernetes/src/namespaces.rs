//! `C` on a namespace: all of it against another one, in this context or in another.
//!
//! One page of each kind's list is asked for on each side, kind after kind, and nothing of
//! it is kept but what is said here. Where either side is production it is asked first: it
//! is fourteen lists of a server that somebody else may need just then.

use gpui::accesskit::Role;
use gpui::{
    App, Context, Div, FontWeight, ScrollHandle, SharedString, Task, Window, div, prelude::*, px,
};
use overterm_kube_detail::namespaces::{Compares, Item, MOST, Part, Side, Stands, kinds, said};
use overterm_kube_detail::object::Place;
use overterm_kube_rows::slots::For;
use overterm_kube_rows::status::Status;
use overterm_window::{Confirmation, color, push, status};

use crate::compare::side;
use crate::page::{Over, Page};
use crate::picker::Picker;

const NOTE: &str = "Without status and what each cluster gives its copy. Of ConfigMaps and \
                    Secrets only the names and how many keys each has: they aren't read.";

/// A namespace of a context.
pub type Whole = (overterm_kube::Context, String);

pub struct Compared {
    here: Whole,
    there: Whole,
    pub parts: Vec<Part>,
    pub is_reading: bool,
    pub shows_same: bool,
    pub at: usize,
    scroll: ScrollHandle,
    _reads: Task<()>,
}

impl Compared {
    /// The rows that show, each with its kind's place among the parts.
    pub fn shown(&self) -> Vec<(usize, &Item)> {
        let is_shown = |it: &&Item| self.shows_same || it.stands.is_other();
        let of = |(at, part): (usize, &'_ Part)| (at, part.items.len());
        let places = self.parts.iter().enumerate().map(of);
        let items = places.flat_map(|(at, _)| self.parts[at].items.iter().map(move |it| (at, it)));
        items.filter(|(_, it)| is_shown(it)).collect()
    }

    pub fn title(&self) -> String {
        let said = |it: &Whole| side(&it.0.name, Some(&it.1));
        format!("{} ↔ {}", said(&self.here), said(&self.there))
    }
}

impl Page {
    /// Where the other one is: another context, or beside it.
    pub fn picks_namespace_elsewhere(
        &mut self,
        namespace: &str,
        cx: &mut Context<Self>,
    ) -> Option<Picker> {
        self.want_names(cx);
        let shown = self.looks.as_ref()?.context.name.clone();
        let contexts = &self.clusters.read(cx).contexts;
        Some(Picker::elsewhere(contexts, &shown, Some(namespace), &self.names().0))
    }

    pub fn compare_namespaces(
        &mut self,
        here: Whole,
        there: Whole,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if here.0.name == there.0.name && here.1 == there.1 {
            return self.say("That is the namespace itself: pick another one.", cx);
        }
        let grave = [&here, &there].into_iter().filter(|it| it.0.is_as_production());
        let grave: Vec<_> = grave.map(|it| side(&it.0.name, Some(&it.1))).collect();
        if grave.is_empty() {
            return self.read_namespaces(here, there, cx);
        }
        let lines = vec![
            format!("Seven lists on each side, the first {MOST} of each. Nothing is changed.")
                .into(),
            NOTE.into(),
        ];
        let asks = Confirmation {
            title: "Read both namespaces' lists to compare them?".into(),
            scope: Some(grave.join(", ").into()),
            is_grave: true,
            note: None,
            lines,
            agreement: None,
            typed: None,
            button: "Read and Compare".into(),
            refusal: None,
            is_destructive: false,
        };
        let page = cx.weak_entity();
        let answered = move |yes: bool, window: &mut Window, cx: &mut App| {
            if yes {
                let _ = page.update(cx, |page, cx| {
                    page.read_namespaces(here, there, cx);
                    window.focus(&page.focus, cx);
                });
            }
        };
        let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
    }

    fn read_namespaces(&mut self, here: Whole, there: Whole, cx: &mut Context<Self>) {
        let Some(ways) = self.clusters.read(cx).ways().cloned() else {
            return self.say("The context is gone.", cx);
        };
        let discovery = self.looks.as_ref().and_then(|it| it.discovery.as_ref());
        let all = kinds(discovery);
        let names = [&here, &there].map(|it| side(&it.0.name, Some(&it.1)));
        let (mine, theirs) = (here.clone(), there.clone());
        let _reads = cx.spawn(async move |this, cx| {
            for compares in all {
                let first = read(&ways, &mine, For::Page, &compares);
                let second = read(&ways, &theirs, For::Asked, &compares);
                let (named, kind) = (names.clone(), compares.clone());
                let both = cx.background_executor().spawn(async move {
                    let (first, second) = futures::join!(first, second);
                    kind.part(&first, &second, (&named[0], &named[1]))
                });
                let part = both.await;
                let is_there = this.update(cx, |this, cx| {
                    let it = this.compared_namespaces()?;
                    it.parts.push(part);
                    cx.notify();
                    Some(())
                });
                if !matches!(is_there, Ok(Some(()))) {
                    return;
                }
            }
            let _ = this.update(cx, |this, cx| {
                if let Some(it) = this.compared_namespaces() {
                    it.is_reading = false;
                }
                cx.notify();
            });
        });
        self.over = Some(Over::Namespaces(Box::new(Compared {
            here,
            there,
            parts: Vec::new(),
            is_reading: true,
            shows_same: false,
            at: 0,
            scroll: ScrollHandle::new(),
            _reads,
        })));
        cx.notify();
    }

    /// It shows, or lies under one of its objects.
    fn compared_namespaces(&mut self) -> Option<&mut Compared> {
        match &mut self.over {
            Some(Over::Namespaces(it)) => Some(it),
            Some(Over::Compared(it)) => match it.under.as_deref_mut() {
                Some(Over::Namespaces(it)) => Some(it),
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether it had a use for the key. Nothing under it is to have one.
    pub fn namespaces_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(Over::Namespaces(it)) = &mut self.over else { return false };
        let last = it.shown().len().saturating_sub(1);
        match key {
            "escape" => self.over = None,
            "down" | "j" => it.at = (it.at + 1).min(last),
            "up" | "k" => it.at = it.at.saturating_sub(1),
            "s" => (it.shows_same, it.at) = (!it.shows_same, 0),
            "enter" => {
                let at = it.at;
                self.open_compared(at, cx);
            }
            _ => {}
        }
        if let Some(Over::Namespaces(it)) = &self.over {
            // The kinds' own lines stand between the rows.
            let kinds = it.shown().iter().take(it.at + 1).fold((0, None), |(count, last), row| {
                (count + usize::from(last != Some(row.0)), Some(row.0))
            });
            it.scroll.scroll_to_item(it.at + kinds.0);
        }
        cx.notify();
        true
    }

    /// The two of a row, line by line.
    fn open_compared(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(Over::Namespaces(it)) = &self.over else { return };
        let Some((part, item)) = it.shown().get(at).map(|(part, it)| (*part, (*it).clone())) else {
            return;
        };
        let Compares { kind, title, .. } = &it.parts[part].compares;
        if !it.parts[part].compares.is_read() {
            return self.say(format!("{title} aren't read, so there is nothing more to show."), cx);
        }
        if matches!(item.stands, Stands::OnlyHere | Stands::OnlyThere) {
            return self.say(format!("{} is {}.", item.name, item.stands.said()), cx);
        }
        let singular = title.trim_end_matches('s');
        let place = Place::new(kind.clone(), singular, Some(&it.here.1), &item.name);
        let (here, there) = (it.here.clone(), it.there.clone());
        self.compare_at(place, &here.0, &there.0, Some(there.1), cx);
    }

    pub fn namespaces_drawn(&self, it: &Compared, cx: &mut Context<Self>) -> Div {
        let theme = self.theme;
        let small = || div().text_size(px(11.0)).text_color(theme.text3);
        let shown = it.shown();
        let mut lines: Vec<gpui::AnyElement> = Vec::new();
        let mut rows = shown.iter().enumerate().peekable();
        for (part, of) in it.parts.iter().enumerate() {
            let count = of.items.iter().filter(|it| it.stands.is_other()).count();
            let has_rows = rows.peek().is_some_and(|(_, row)| row.0 == part);
            // The rows are counted with the kinds' lines: what is to be said of a kind is
            // said in its line.
            if !has_rows && of.notes.is_empty() {
                continue;
            }
            let words = match (count, of.items.len()) {
                (0, 0) => String::new(),
                (0, all) => format!("{all}, no difference"),
                (count, all) => format!("{count} of {all} differ"),
            };
            let head = div().flex().flex_none().items_center().gap(px(8.0)).px(px(14.0));
            let title = div().font_weight(FontWeight::SEMIBOLD).child(of.compares.title);
            let notes = of.notes.join(" ");
            let notes = small().min_w_0().truncate().text_color(theme.orange_text).child(notes);
            let head = head.pt(px(8.0)).pb(px(3.0)).child(title).child(small().child(words));
            lines.push(head.child(notes).into_any_element());
            while let Some((at, (_, item))) = rows.next_if(|(_, row)| row.0 == part) {
                lines.push(self.namespace_row(at, at == it.at, item, cx));
            }
        }
        let words = match (it.is_reading, it.parts.is_empty()) {
            (true, true) => "Reading both…".to_owned(),
            (true, false) => format!("{} · reading…", said(&it.parts)),
            (false, _) => said(&it.parts),
        };
        let button = if it.shows_same { "Only What Differs" } else { "Show All" };
        let button = push(button, false, &theme).on_click(cx.listener(|this, _, window, cx| {
            this.namespaces_key("s", cx);
            window.focus(&this.focus, cx);
        }));
        let title = div().flex_1().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD);
        let head = div().flex().flex_none().items_center().gap(px(8.0)).px(px(14.0)).pt(px(10.0));
        let head = head.child(title.child(it.title())).child(small().child(words)).child(button);
        let list = div().id("compared rows").min_h_0().overflow_y_scroll().track_scroll(&it.scroll);
        div()
            .debug_selector(|| "namespaces compared".into())
            .flex()
            .flex_col()
            .min_h_0()
            .gap(px(4.0))
            .pb(px(8.0))
            .child(head)
            .child(small().flex_none().px(px(14.0)).child(NOTE))
            .child(list.children(lines))
            .child(small().flex_none().px(px(14.0)).child("↩ line by line · s all of them · Esc"))
    }

    fn namespace_row(
        &self,
        at: usize,
        is_chosen: bool,
        item: &Item,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let theme = self.theme;
        let ink = match item.stands {
            Stands::Differs => theme.orange_text,
            Stands::OnlyHere => color(status::DONE),
            Stands::OnlyThere => color(status::FAILED),
            Stands::AsFar | Stands::Same => theme.text3,
        };
        let small = || div().flex_none().text_size(px(11.0));
        let said: SharedString = format!("{}, {}", item.name, item.stands.said()).into();
        let detail = item.detail.clone().map(|it| small().text_color(theme.text3).child(it));
        div()
            .id(("compared row", at))
            .role(Role::ListBoxOption)
            .aria_selected(is_chosen)
            .aria_label(said)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .h(px(24.0))
            .px(px(22.0))
            .when(is_chosen, |it| it.bg(theme.row_selected))
            .child(div().flex_1().min_w_0().truncate().child(item.name.clone()))
            .children(detail)
            .child(small().text_color(ink).child(item.stands.said()))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Over::Namespaces(it)) = &mut this.over {
                    it.at = at;
                }
                this.open_compared(at, cx);
                cx.notify();
            }))
            .into_any_element()
    }
}

fn read(
    ways: &overterm_kube::Ways,
    of: &Whole,
    whose: For,
    compares: &Compares,
) -> impl Future<Output = Side> + Send + 'static {
    let gets = ways.get(&of.0, whose, compares.ask(&of.1));
    let (compares, context, namespace) = (compares.clone(), of.0.name.clone(), of.1.clone());
    async move {
        match gets.await {
            Ok(it) if (200..300).contains(&it.code) => compares.read(&namespace, &it.body),
            Ok(it) => refused(&compares, &it),
            Err(why) => Side::refused(why.said(&context)),
        }
    }
}

fn refused(compares: &Compares, it: &overterm_kube::Answer) -> Side {
    if it.code == 404 {
        return Side::refused(format!("serves no {}", compares.kind));
    }
    Side::refused(Status::of_answer(it.code, it.retry_after.as_deref(), &it.body).message)
}
