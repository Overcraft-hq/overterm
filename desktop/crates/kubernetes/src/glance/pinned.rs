//! A card for each of the other contexts that are pinned: what is wrong there, by the first
//! page of its lists.

use gpui::accesskit::Role;
use gpui::{
    Context as Cx, Div, Entity, FontWeight, SharedString, Stateful, Subscription, Task, div,
    prelude::*, px,
};
use overterm_kube_rows::health::Tone;
use overterm_kube_rows::pinned::Health;
use overterm_window::{color, status, tip};

use super::Glance;
use crate::clusters::Clusters;
use crate::pinned::{APART, Not, begins_in, pinned, reads};

pub struct Card {
    pub context: String,
    title: String,
    place: String,
    is_production: bool,
    /// `None` while it is read for the first time.
    pub health: Option<Result<Health, String>>,
}

/// Those of the contexts that the Overview isn't of.
#[derive(Default)]
pub struct Cards {
    pub(super) of: Option<(Entity<Clusters>, String)>,
    pub cards: Vec<Card>,
    _reads: Option<Task<()>>,
    _rules: Option<Subscription>,
}

impl Glance {
    /// Whose context it is of: the others are beside it, and what is ignored is known there.
    pub fn is_of(&mut self, clusters: &Entity<Clusters>, own: String, cx: &mut Cx<Self>) {
        self.pinned._rules = Some(cx.observe(clusters, |this, _, cx| this.ignores(cx)));
        self.pinned.of = Some((clusters.clone(), own));
        self.ignores(cx);
    }

    /// Reads them now and again for as long as they show.
    pub fn look_at_pinned(&mut self, is_shown: bool, cx: &mut Cx<Self>) {
        self.pinned._reads = is_shown.then(|| {
            cx.spawn(async move |this, cx| {
                while let Ok(contexts) = this.update(cx, |this, cx| this.pinned_ones(cx)) {
                    for name in contexts {
                        let mut health = Health::default();
                        let mut unreached = None;
                        for (title, kind) in Health::kinds() {
                            let reads = this.update(cx, |this, cx| {
                                let clusters = this.pinned.of.as_ref()?.0.read(cx);
                                let context = clusters.contexts.get(&name)?;
                                let scope = begins_in(clusters, context);
                                Some(reads(clusters.ways()?, context, &kind, &scope))
                            });
                            let Ok(Some(reads)) = reads else { break };
                            match cx.background_executor().spawn(reads).await {
                                Err(Not::Reached(why)) => {
                                    unreached = Some(why);
                                    break;
                                }
                                Err(why) => health.take(title, Err(why.said())),
                                Ok(first) => health.take(title, Ok(&first)),
                            }
                        }
                        let _ = this.update(cx, |this, cx| {
                            let mut cards = this.pinned.cards.iter_mut();
                            if let Some(card) = cards.find(|it| it.context == name) {
                                card.health = Some(unreached.map_or(Ok(health), Err));
                                cx.notify();
                            }
                        });
                    }
                    cx.background_executor().timer(APART).await;
                }
            })
        });
    }

    /// The ones that are to be read, and a card for each.
    fn pinned_ones(&mut self, cx: &mut Cx<Self>) -> Vec<String> {
        let Some((clusters, own)) = &self.pinned.of else { return Vec::new() };
        let clusters = clusters.read(cx);
        let mut had = std::mem::take(&mut self.pinned.cards);
        let cards = pinned(clusters).filter(|it| it.name != *own).map(|it| {
            let before = had.iter_mut().find(|had| had.context == it.name);
            Card {
                context: it.name.clone(),
                title: it.title().to_owned(),
                place: begins_in(clusters, it).title(),
                is_production: it.is_production(),
                health: before.and_then(|it| it.health.take()),
            }
        });
        let cards: Vec<_> = cards.collect();
        self.pinned.cards = cards;
        cx.notify();
        self.pinned.cards.iter().map(|it| it.context.clone()).collect()
    }

    pub fn pinned_drawn(&self) -> Option<Div> {
        let cards: Vec<_> = self.pinned.cards.iter().map(|it| self.pinned_card(it)).collect();
        let row = div().flex().flex_wrap().gap(px(12.0)).children(cards);
        let title = div().flex().items_center().gap(px(8.0)).child(self.title("Pinned contexts"));
        let title = title.child(self.small("Read now and then while this shows"));
        let all = div().flex().flex_col().gap(px(8.0)).child(title).child(row);
        (!self.pinned.cards.is_empty()).then_some(all)
    }

    fn pinned_card(&self, card: &Card) -> Stateful<Div> {
        let hovered = self.theme.row_hovered;
        let ink = if card.is_production { color(status::FAILED) } else { self.theme.text };
        let name = div().flex_1().min_w_0().truncate().font_weight(FontWeight::MEDIUM);
        let name = name.text_color(ink).child(card.title.clone());
        let head = div().flex().items_center().gap(px(6.0)).child(name);
        let (pill, lines) = match &card.health {
            None => (None, vec!["Reading it…".to_owned()]),
            Some(Err(why)) => (Some(self.pill("not read", Tone::Done)), vec![why.clone()]),
            Some(Ok(it)) => {
                let words = match (it.many, it.is_known()) {
                    (_, false) => "not read".to_owned(),
                    (0, true) if it.unread.is_empty() => "fine".into(),
                    (0, true) => "read in part".into(),
                    (1, true) => "1 needs attention".into(),
                    (many, true) => format!("{many} need attention"),
                };
                let counts = it.counts.iter().map(|(title, count)| format!("{title} {count}"));
                let counts = counts.collect::<Vec<_>>().join(" · ");
                let more = it.many - it.wrong.len();
                let more = (more > 0).then(|| format!("and {more} more"));
                let lines = std::iter::once(counts).filter(|it| !it.is_empty());
                let lines = lines.chain(it.wrong.iter().cloned()).chain(more);
                let lines = lines.chain(it.unread.iter().cloned()).collect();
                (Some(self.pill(words, it.tone())), lines)
            }
        };
        let said = format!("{}: {}", card.title, lines.join(", "));
        let (context, id) = (card.context.clone(), format!("pinned {}", card.context));
        let lines = lines.into_iter().map(|it| self.small(it).truncate());
        self.card()
            .id(SharedString::from(id.clone()))
            .debug_selector(move || id)
            .role(Role::Button)
            .aria_label(said)
            .flex_basis(px(240.0))
            .flex_grow(1.0)
            .min_w_0()
            .p(px(12.0))
            .gap(px(4.0))
            .hover(move |it| it.bg(hovered))
            .tooltip(tip(format!("Look at {}", card.context), &self.theme))
            .on_click(self.presses(move |page, cx| page.pick_context(&context, cx)))
            .child(head.children(pill))
            .child(self.small(card.place.clone()))
            .children(lines)
    }
}
