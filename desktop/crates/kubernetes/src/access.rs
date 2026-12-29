//! My Access: what the person may do in the namespaces that the page shows, kind by kind, and
//! who holds which role. It is asked when it opens and when somebody presses Refresh, and is
//! gone when it closes.

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{AnyElement, Context as Cx, Div, Entity, FontWeight, Subscription, Task, Window};
use gpui::{div, prelude::*, px};
use overterm_field::Field;
use overterm_kube::access::{Cell, Holders, Level, Rules};
use overterm_kube::{Context, Tells};
use overterm_window::{color, push, status, tip};

use crate::catalog::{Offered, Section};
use crate::changing::OFF;
use crate::page::{Over, Page};

/// So many namespaces are asked about: each is a request.
const MOST: usize = 10;
const KIND: f32 = 190.0;
const ONE: f32 = 130.0;

pub struct Access {
    pub context: Context,
    pub namespaces: Vec<String>,
    /// The page shows all of them: it is the context's own that is asked about.
    is_of_all: bool,
    left_out: usize,
    kinds: Vec<Offered>,
    pub shows_holders: bool,
    pub who: Option<String>,
    /// Of each namespace, once it is told.
    pub told: Vec<Option<Result<Rules, String>>>,
    pub is_read: bool,
    pub holders: Option<(Holders, Vec<String>)>,
    pub field: Entity<Field>,
    _hears: Subscription,
    _asks: Task<()>,
    reads: Option<Task<()>>,
}

impl Access {
    /// What is said under the table.
    pub fn notes(&self) -> Vec<String> {
        let mut notes = Vec::new();
        if self.is_of_all {
            notes.push(format!(
                "The page shows every namespace: this is {}, the context's own. Pick some to see \
                 theirs  n",
                self.namespaces[0]
            ));
        }
        for (name, told) in self.namespaces.iter().zip(&self.told) {
            match told {
                Some(Err(why)) => notes.push(format!("{name}: {why}")),
                Some(Ok(rules)) => {
                    if rules.is_incomplete {
                        notes.push(format!(
                            "The answer for {name} isn't whole: somebody else whom the cluster \
                             asks (a webhook) may allow more."
                        ));
                    }
                    notes.extend(rules.problem.iter().map(|it| format!("{name}: {it}")));
                }
                None => {}
            }
        }
        if self.left_out > 0 {
            notes.push(format!("{} more namespaces are left out: {MOST} at most.", self.left_out));
        }
        notes
    }

    fn rules(&self, at: usize) -> Option<&Rules> {
        self.told[at].as_ref()?.as_ref().ok()
    }

    /// Every kind with `typed` in its name, those in namespaces first: what may be done with
    /// it in each, or of the cluster's own in the whole. `None`: it isn't known.
    pub fn rows(&self, typed: &str) -> (Vec<Row<'_>>, Vec<Row<'_>>) {
        let typed = typed.trim().to_lowercase();
        let is_it = |it: &&Offered| {
            it.title.to_lowercase().contains(&typed) || it.kind().to_string().contains(&typed)
        };
        let (own, whole): (Vec<_>, Vec<_>) =
            self.kinds.iter().filter(is_it).partition(|it| it.kind().namespaced);
        let each = |it: &Offered| {
            let of = |at| self.rules(at).map(|rules| rules.of(it.kind()));
            (0..self.namespaces.len()).map(of).collect()
        };
        // The cluster's own kinds are given in the whole cluster alone, so any answer has them.
        let any = (0..self.namespaces.len()).find_map(|at| self.rules(at));
        let own = own.into_iter().map(|it| (it, each(it))).collect();
        let whole = whole.into_iter().map(|it| (it, vec![any.map(|all| all.of(it.kind()))]));
        (own, whole.collect())
    }
}

pub type Row<'a> = (&'a Offered, Vec<Option<Cell>>);

impl Page {
    pub fn open_access(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        let Some(looks) = &self.looks else { return };
        let context = looks.context.clone();
        let picked: Vec<_> = looks.scope.names().map(ToOwned::to_owned).collect();
        let kinds = looks.catalog.iter().filter(|it| it.section != Section::Custom);
        let kinds: Vec<_> = kinds.cloned().collect();
        let is_of_all = picked.is_empty();
        let left_out = picked.len().saturating_sub(MOST);
        let namespaces = if is_of_all {
            vec![context.opens_in().filter(|it| !it.is_empty()).unwrap_or("default").to_owned()]
        } else {
            picked.into_iter().take(MOST).collect()
        };
        let (field, _hears) = self.asks("Filter by name", window, cx);
        let mut access = Access {
            told: vec![None; namespaces.len()],
            context,
            namespaces,
            is_of_all,
            left_out,
            kinds,
            shows_holders: false,
            who: None,
            is_read: false,
            holders: None,
            field,
            _hears,
            _asks: Task::ready(()),
            reads: None,
        };
        access._asks = self.asks_access(&access, cx);
        self.over = Some(Over::Access(Box::new(access)));
        cx.notify();
    }

    fn asks_access(&mut self, access: &Access, cx: &mut Cx<Self>) -> Task<()> {
        let Some(ways) = self.clusters.read(cx).ways().cloned() else {
            self.say(OFF, cx);
            return Task::ready(());
        };
        let (tells, mut told) = mpsc::unbounded();
        let asks = ways.tells_access(&access.context, access.namespaces.clone(), tells);
        let asks = cx.background_executor().spawn(asks);
        cx.spawn(async move |this, cx| {
            // Given up with this.
            let _asks = asks;
            let mut on = async |told: Option<Tells>| {
                this.update(cx, |this, cx| {
                    let Some(Over::Access(it)) = &mut this.over else { return };
                    match told {
                        Some(Tells::Who(who)) => it.who = Some(who),
                        Some(Tells::Rules(at, rules)) => it.told[at] = Some(rules),
                        None => it.is_read = true,
                    }
                    cx.notify();
                })
            };
            while let Some(it) = told.next().await {
                if on(Some(it)).await.is_err() {
                    return;
                }
            }
            let _ = on(None).await;
        })
    }

    /// Who holds a role is read once somebody looks at it.
    pub fn show_holders(&mut self, is_shown: bool, cx: &mut Cx<Self>) {
        let ways = self.clusters.read(cx).ways().cloned();
        let Some(Over::Access(access)) = &mut self.over else { return };
        access.shows_holders = is_shown;
        cx.notify();
        let (Some(ways), true, true) = (ways, is_shown, access.reads.is_none()) else { return };
        let of = if access.is_of_all { &[][..] } else { &access.namespaces[..] };
        let reads = cx.background_executor().spawn(ways.holders(&access.context, of));
        access.reads = Some(cx.spawn(async move |this, cx| {
            let read = reads.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(Over::Access(it)) = &mut this.over {
                    it.holders = Some(read);
                    cx.notify();
                }
            });
        }));
    }

    pub fn refresh_access(&mut self, cx: &mut Cx<Self>) {
        let Some(Over::Access(mut access)) = self.over.take() else { return };
        access.told = vec![None; access.namespaces.len()];
        (access.is_read, access.holders, access.reads) = (false, None, None);
        access._asks = self.asks_access(&access, cx);
        let shows = access.shows_holders;
        self.over = Some(Over::Access(access));
        self.show_holders(shows, cx);
        cx.notify();
    }

    pub fn access_drawn(&self, access: &Access, cx: &mut Cx<Self>) -> Div {
        let theme = self.theme;
        let small = || div().flex_none().px(px(14.0)).text_size(px(11.0)).text_color(theme.text3);
        let tab = |words: &'static str, is_holders: bool| {
            let is_on = access.shows_holders == is_holders;
            push(words, is_on, &theme)
                .debug_selector(move || if is_holders { "holders" } else { "may" }.into())
                .on_click(cx.listener(move |this, _, _, cx| this.show_holders(is_holders, cx)))
        };
        let refresh = push("Refresh", false, &theme)
            .on_click(cx.listener(|this, _, _, cx| this.refresh_access(cx)));
        let title = div().flex_1().font_weight(FontWeight::SEMIBOLD).child("My Access");
        let head = div().flex_none().flex().items_center().gap(px(8.0)).px(px(14.0)).pt(px(10.0));
        let head = head.child(title).child(tab("What I May Do", false));
        let head = head.child(tab("Who Holds Which Role", true)).child(refresh);
        let who = access.who.as_ref().map(|it| format!(" · signed in as {it}")).unwrap_or_default();
        let place = small().truncate().child(format!("{}{who}", access.context.title()));
        let place = match access.context.is_as_production() {
            true => place.text_color(color(status::FAILED)),
            false => place,
        };
        let typed = access.field.read(cx).text().to_owned();
        let (body, notes, foot) = if access.shows_holders {
            let place = if access.is_of_all { "the whole cluster" } else { "the namespaces shown" };
            let foot = format!(
                "The bindings of the cluster and of {place}, read once. Tab: what you may do."
            );
            let notes = access.holders.as_ref().map(|it| it.1.clone()).unwrap_or_default();
            (self.holders_drawn(access, &typed), notes, foot)
        } else {
            let foot = "As the cluster's own rules say. Each change is reviewed for itself before \
                        it is sent. Tab: who holds which role.";
            (self.rows_drawn(access, &typed), access.notes(), foot.to_owned())
        };
        let field = div().flex_none().px(px(14.0)).py(px(6.0)).child(access.field.clone());
        let notes = notes.into_iter().map(|it| small().child(it));
        div()
            .debug_selector(|| "access".into())
            .flex()
            .flex_col()
            .min_h_0()
            .gap(px(4.0))
            .pb(px(10.0))
            .child(head)
            .child(place)
            .child(field)
            .child(body)
            .children(notes)
            .child(small().child(foot))
    }

    fn rows_drawn(&self, access: &Access, typed: &str) -> AnyElement {
        let theme = self.theme;
        let line = || div().flex_none().flex().gap(px(8.0)).px(px(14.0)).text_size(px(11.0));
        let head = |words: &[&str]| {
            let cells = words.iter().enumerate().map(|(at, words)| {
                let wide = if at == 0 { KIND } else { ONE };
                div().flex_none().w(px(wide)).truncate().child((*words).to_owned())
            });
            let line = line().pt(px(6.0)).text_color(theme.text2);
            line.font_weight(FontWeight::SEMIBOLD).children(cells)
        };
        let row = |(kind, cells): Row| {
            let name = div().flex_none().w(px(KIND)).truncate().text_color(theme.text);
            let id = kind.kind().to_string();
            let cells = cells.into_iter().enumerate().map(|(at, cell)| {
                let words = match cell {
                    Some(cell) => cell.said(),
                    None if access.is_read => "?".into(),
                    None => "…".into(),
                };
                let ink = match cell.map(Cell::level) {
                    None | Some(Level::Nothing) => theme.text3,
                    Some(Level::Named | Level::Reads) => theme.text2,
                    Some(Level::Writes) => theme.orange_text,
                    Some(Level::All) => color(status::FAILED),
                };
                let drawn = div().id((gpui::SharedString::from(id.clone()), at));
                let drawn = drawn.flex_none().w(px(ONE)).truncate().text_color(ink).child(words);
                drawn.when_some(cell, |it, cell| it.tooltip(tip(cell.exactly(), &theme)))
            });
            line().py(px(2.0)).child(name.child(kind.title.clone())).children(cells)
        };
        let (own, whole) = access.rows(typed);
        let named: Vec<_> = access.namespaces.iter().map(|it| &**it).collect();
        let names = [&["Kind"], &named[..]].concat();
        let all = div().id("may do").min_h_0().overflow_scroll().flex().flex_col();
        all.when(!own.is_empty(), |it| it.child(head(&names)).children(own.into_iter().map(row)))
            .when(!whole.is_empty(), |it| {
                it.child(head(&["The cluster's own"])).children(whole.into_iter().map(row))
            })
            .into_any_element()
    }

    fn holders_drawn(&self, access: &Access, typed: &str) -> AnyElement {
        let theme = self.theme;
        let small = |words: String| {
            let small = div().flex_none().text_size(px(11.0)).text_color(theme.text2);
            small.child(words)
        };
        let all = div().id("holders").min_h_0().overflow_y_scroll().flex().flex_col();
        let all = all.gap(px(6.0)).px(px(14.0)).py(px(4.0));
        let Some((holders, _)) = &access.holders else {
            return all.child(small("Reading the bindings…".into())).into_any_element();
        };
        let (roles, more) = holders.named(typed);
        if roles.is_empty() {
            let words = match holders.is_empty() {
                true => "No binding was read.",
                false => "No role, binding or subject has that name.",
            };
            return all.child(small(words.into())).into_any_element();
        }
        let more = (more > 0).then(|| small(format!("{more} more roles: type a name.")));
        let roles = roles.into_iter().map(|(role, of)| {
            let name = div().text_color(theme.text).font_weight(FontWeight::MEDIUM);
            let block = div().flex_none().flex().flex_col().child(name.child(role.said()));
            block.children(of.iter().map(|it| small(it.said())))
        });
        all.children(roles).children(more).into_any_element()
    }
}
