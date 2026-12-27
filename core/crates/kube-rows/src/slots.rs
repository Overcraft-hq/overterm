//! How much is open at once: ways to clusters, sign-ins, watches.
//!
//! A way is what it takes to reach a cluster, a program of its own with its
//! memory and maybe a tunnel, so there are only so many: four, unless a person
//! says otherwise. What they look at always gets one. The rest have one fewer,
//! and give theirs up when a page needs it, those nobody asked for first.
//!
//! These are rules only: whoever holds the ways opens and closes them.

use std::time::Duration;

/// Who wants a way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum For {
    /// What a person looks at.
    Page,
    /// What was asked for somewhere else: by a person, or by an agent.
    Asked,
    /// A watch nobody asked for. It gives way to anybody who asks.
    Watch,
    /// The same, that isn't worth closing anything for.
    Spare,
}

/// The ways that are open, each to a `K`.
#[derive(Debug)]
pub struct Slots<K> {
    most: usize,
    idle: Duration,
    page: Option<K>,
    charts: Option<K>,
    ways: Vec<Way<K>>,
    last: u64,
}

#[derive(Debug)]
struct Way<K> {
    to: K,
    /// Another to the same cluster, after this one was closed, isn't it.
    number: u64,
    is_open: bool,
    asks: usize,
    /// How many of the asks are watches nobody asked for.
    watches: usize,
    used: Duration,
    /// Whether a page used it last.
    is_pages: bool,
}

/// One use of a way. It is handed back when that is over.
#[derive(Debug, PartialEq, Eq)]
#[must_use = "a way somebody holds is never idle"]
pub struct Hold {
    number: u64,
    is_watch: bool,
}

/// Every way is held by somebody who doesn't give way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Full {
    pub most: usize,
}

impl<K: Clone + PartialEq> Slots<K> {
    /// `most` ways at once, each closed when nobody used it for so long.
    pub fn new(most: usize, idle: Duration) -> Self {
        Self { most: most.max(1), idle, page: None, charts: None, ways: Vec::new(), last: 0 }
    }

    /// The way the charts of what a person looks at come by, a second one to
    /// the same cluster; `None` when no chart shows. A page that uses it keeps its
    /// own beside it.
    pub fn set_charts(&mut self, charts: Option<K>) {
        self.charts = charts;
    }

    pub fn charts(&self) -> Option<&K> {
        self.charts.as_ref()
    }

    pub fn is_open(&self, to: &K) -> bool {
        self.ways.iter().any(|way| way.to == *to && way.is_open)
    }

    /// Holds the way to `to`, and says which are to be closed before it is
    /// opened. It is to be opened unless it [is](Self::is_open) or somebody is
    /// at it; then [`opened`](Self::opened).
    pub fn hold(&mut self, to: &K, whose: For, now: Duration) -> Result<(Hold, Vec<K>), Full> {
        let is_page = whose == For::Page && self.charts.as_ref() != Some(to);
        let page = if is_page { Some(to) } else { self.page.as_ref() };
        let is_there = self.ways.iter().any(|way| way.to == *to);
        let closed = if is_there { Vec::new() } else { self.room(page, whose)? };
        self.page = page.cloned();
        self.ways.retain(|way| !closed.contains(&way.to));
        if !is_there {
            self.last += 1;
            self.ways.push(Way {
                to: to.clone(),
                number: self.last,
                is_open: false,
                asks: 0,
                watches: 0,
                used: now,
                is_pages: false,
            });
        }
        let is_pages = whose == For::Page || self.page.as_ref() == Some(to);
        let is_watch = matches!(whose, For::Watch | For::Spare);
        let way = self.ways.iter_mut().find(|way| way.to == *to).expect("it is there now");
        way.asks += 1;
        way.watches += usize::from(is_watch);
        (way.used, way.is_pages) = (now, is_pages);
        Ok((Hold { number: way.number, is_watch }, closed))
    }

    /// The ways to close so that there is room for one more.
    fn room(&self, page: Option<&K>, whose: For) -> Result<Vec<K>, Full> {
        let full = Full { most: self.most };
        let charts = self.charts.as_ref();
        let is_page = |way: &&Way<K>| page == Some(&way.to);
        let is_charts = |way: &&Way<K>| charts == Some(&way.to);
        // The lower, the sooner it goes; those that stay have none.
        let rank = |way: &&Way<K>| {
            let is_idle = way.asks == 0;
            let is_only_watched = way.watches > 0 && way.asks == way.watches;
            match whose {
                _ if is_page(way) || !way.is_open || whose == For::Spare => None,
                _ if is_idle && !is_charts(way) => Some(u8::from(way.is_pages)),
                For::Page => Some(if is_charts(way) { 4 } else { 2 + u8::from(way.is_pages) }),
                For::Asked if is_charts(way) => is_idle.then_some(3),
                For::Asked if is_only_watched => Some(2),
                _ => None,
            }
        };
        let mut goes: Vec<_> =
            self.ways.iter().filter_map(|way| Some((rank(&way)?, way))).collect();
        goes.sort_by_key(|(rank, way)| (*rank, way.used));
        let mut goes: Vec<_> = goes.into_iter().map(|(_, way)| way).collect();
        let mut closed = Vec::new();
        let others = self.ways.iter().filter(|way| !is_page(way) && !is_charts(way)).count();
        if whose != For::Page && others + 1 >= self.most {
            let first = goes.iter().position(|way| !is_charts(way)).ok_or(full)?;
            closed.push(goes.remove(first).to.clone());
        }
        while self.ways.len() - closed.len() >= self.most {
            if goes.is_empty() {
                return Err(full);
            }
            closed.push(goes.remove(0).to.clone());
        }
        Ok(closed)
    }

    /// The way is there.
    pub fn opened(&mut self, hold: &Hold) {
        if let Some(way) = self.ways.iter_mut().find(|way| way.number == hold.number) {
            way.is_open = true;
        }
    }

    /// Whether the way is still the one that is held: one that was closed for
    /// somebody else is to be closed as soon as it is there.
    pub fn is_held(&self, hold: &Hold) -> bool {
        self.ways.iter().any(|way| way.number == hold.number)
    }

    /// Whether anybody wants the way to `to`: it is open, or somebody waits for it.
    pub fn is_wanted(&self, to: &K) -> bool {
        self.ways.iter().any(|way| way.to == *to)
    }

    /// One use is over. A way that never opened, and that nobody waits for any
    /// more, is none.
    pub fn done(&mut self, hold: Hold, now: Duration) {
        if let Some(way) = self.ways.iter_mut().find(|way| way.number == hold.number) {
            way.asks -= 1;
            way.watches -= usize::from(hold.is_watch);
            way.used = now;
        }
        self.ways.retain(|way| way.is_open || way.asks > 0);
    }

    /// These ways are gone, or lead to another cluster now.
    pub fn close(&mut self, are_gone: impl Fn(&K) -> bool) {
        self.ways.retain(|way| !are_gone(&way.to));
    }

    /// When the next one has been idle for too long.
    pub fn wakes(&self) -> Option<Duration> {
        let idle = self.ways.iter().filter(|way| way.asks == 0);
        idle.map(|way| way.used + self.idle).min()
    }

    /// Those nobody used for too long, to be closed.
    pub fn idle(&mut self, now: Duration) -> Vec<K> {
        let idle = self.idle;
        let is_idle = |way: &mut Way<K>| way.asks == 0 && way.used + idle <= now;
        self.ways.extract_if(.., is_idle).map(|way| way.to).collect()
    }
}

/// Sign-ins in a browser, one at a time: the programs that ask for one listen
/// on the same port, and nobody sees which of three pages is for what.
#[derive(Debug)]
pub struct SignIns<K> {
    running: Option<K>,
    signed_in: Vec<K>,
}

/// What somebody who needs to be signed in does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    /// Goes on: they are.
    SignedIn,
    /// Goes on, and it is the one that signs in; then [`SignIns::over`].
    SignsIn,
    /// Asks again when the one that [runs](SignIns::running) is over.
    Waits,
    /// Does without: no browser opens for what nobody asked for.
    IsntAsked,
}

impl<K> Default for SignIns<K> {
    fn default() -> Self {
        Self { running: None, signed_in: Vec::new() }
    }
}

impl<K: Clone + PartialEq> SignIns<K> {
    pub fn turn(&mut self, to: &K, whose: For) -> Turn {
        if self.signed_in.contains(to) {
            Turn::SignedIn
        } else if matches!(whose, For::Watch | For::Spare) {
            Turn::IsntAsked
        } else if self.running.is_some() {
            Turn::Waits
        } else {
            self.running = Some(to.clone());
            Turn::SignsIn
        }
    }

    pub fn running(&self) -> Option<&K> {
        self.running.as_ref()
    }

    /// The first request to `to` was answered, or wasn't.
    pub fn over(&mut self, to: &K, is_signed_in: bool) {
        if self.running.as_ref() == Some(to) {
            self.running = None;
            self.signed_in.extend(is_signed_in.then(|| to.clone()));
        }
    }

    /// These ways were closed, and who signed in with them.
    pub fn forget(&mut self, are_gone: impl Fn(&K) -> bool) {
        self.running.take_if(|running| are_gone(running));
        self.signed_in.retain(|has| !are_gone(has));
    }
}

/// How many of `watches` each of `kinds` gets: as many as the others, or one
/// each for the first ones, and none for the rest, which are listed every so
/// often ([`Follow::listed_every`](crate::follow::Follow::listed_every)).
pub fn share(watches: usize, kinds: usize) -> Vec<usize> {
    let each = watches.checked_div(kinds).unwrap_or(0);
    (0..kinds).map(|at| if each > 0 { each } else { usize::from(at < watches) }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn at(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    /// Ways as they were taken one after the other, a second apart.
    struct World {
        slots: Slots<&'static str>,
        now: u64,
    }

    impl World {
        fn new(most: usize) -> Self {
            Self { slots: Slots::new(most, at(600)), now: 0 }
        }

        fn hold(
            &mut self,
            to: &'static str,
            whose: For,
        ) -> Result<(Hold, Vec<&'static str>), Full> {
            self.now += 1;
            let held = self.slots.hold(&to, whose, at(self.now))?;
            self.slots.opened(&held.0);
            Ok(held)
        }

        /// Used and handed back.
        fn uses(&mut self, to: &'static str, whose: For) -> Result<Vec<&'static str>, Full> {
            let (hold, closed) = self.hold(to, whose)?;
            self.slots.done(hold, at(self.now));
            Ok(closed)
        }

        fn open(&self) -> Vec<&'static str> {
            self.slots.ways.iter().map(|way| way.to).collect()
        }
    }

    #[test]
    fn a_page_always_gets_a_way() {
        let mut world = World::new(4);
        let page = world.hold("page", For::Page).expect("a way");
        let asked = world.hold("asked", For::Asked).expect("a way");
        let watched = world.hold("watched", For::Watch).expect("a way");
        assert_eq!((page.1, asked.1, watched.1), (vec![], vec![], vec![]));
        // Everybody but the page has three, and one of them is only watched.
        let _more = world.hold("more", For::Asked).expect("a way");
        assert_eq!(world.hold("another", For::Watch), Err(Full { most: 4 }));
        assert_eq!(world.hold("another", For::Spare), Err(Full { most: 4 }));
        let another = world.hold("another", For::Asked).expect("a way");
        assert_eq!(another.1, ["watched"]);
        assert!(!world.slots.is_held(&watched.0) && world.slots.is_held(&asked.0));
        assert_eq!(world.hold("last", For::Asked), Err(Full { most: 4 }));
        assert_eq!(world.open(), ["page", "asked", "more", "another"]);
        // Another page: the old one's goes last of those that are held.
        assert_eq!(world.hold("second", For::Page).expect("a way").1, ["asked"]);
        assert_eq!(world.hold("third", For::Page).expect("a way").1, ["more"]);
        assert_eq!(world.hold("fourth", For::Page).expect("a way").1, ["another"]);
        assert_eq!(world.hold("fifth", For::Page).expect("a way").1, ["page"]);
        assert_eq!(world.hold("fifth", For::Page).expect("a way").1, [""; 0], "it is there");
    }

    #[test]
    fn what_is_idle_goes_first() {
        let mut world = World::new(4);
        let _busy = world.hold("busy", For::Asked).expect("a way");
        for (to, whose) in [("old page", For::Page), ("page", For::Page), ("idle", For::Asked)] {
            assert_eq!(world.uses(to, whose), Ok(vec![]), "{to}");
        }
        // One a page used is kept longer than one that was never looked at.
        assert_eq!(world.uses("new", For::Page), Ok(vec!["idle"]));
        assert_eq!(world.uses("next", For::Page), Ok(vec!["old page"]));
        // Of two that are alike, the one that wasn't used for longer.
        let mut world = World::new(3);
        for to in ["page", "a", "b"] {
            world.uses(to, For::Page).expect("a way");
        }
        world.uses("page", For::Page).expect("a way");
        assert_eq!(world.uses("c", For::Page), Ok(vec!["a"]));
        // Also of two that are held.
        let mut world = World::new(3);
        let _held = ["a", "b", "a"].map(|to| world.hold(to, For::Asked).expect("a way"));
        world.uses("page", For::Page).expect("a way");
        let _page = world.hold("page", For::Page).expect("a way");
        assert_eq!(world.uses("next", For::Page), Ok(vec!["b"]));
        // It isn't closed under who uses it, unless a page needs it.
        let mut world = World::new(2);
        let held = world.hold("a", For::Asked).expect("a way");
        assert_eq!(world.uses("b", For::Asked), Err(Full { most: 2 }));
        world.slots.done(held.0, at(9));
        assert_eq!(world.uses("b", For::Asked), Ok(vec!["a"]));
    }

    #[test]
    fn charts_keep_their_way_as_long_as_they_can() {
        let mut world = World::new(4);
        world.uses("page", For::Page).expect("a way");
        world.slots.set_charts(Some("charts"));
        world.uses("charts", For::Page).expect("a way");
        world.uses("page", For::Page).expect("a way");
        let a = world.hold("a", For::Asked).expect("a way");
        let _b = world.hold("b", For::Asked).expect("a way");
        // Not for a watch, but for somebody who asks, between two readings.
        assert_eq!(world.uses("c", For::Watch), Err(Full { most: 4 }));
        world.slots.done(a.0, at(world.now));
        assert_eq!(world.uses("c", For::Watch), Ok(vec!["a"]));
        let _c = world.hold("c", For::Asked).expect("a way");
        let mut world = World::new(4);
        world.uses("page", For::Page).expect("a way");
        world.slots.set_charts(Some("charts"));
        let reading = world.hold("charts", For::Page).expect("a way");
        world.uses("page", For::Page).expect("a way");
        let _held = ["a", "b"].map(|to| world.hold(to, For::Asked).expect("a way"));
        assert_eq!(world.uses("c", For::Asked), Err(Full { most: 4 }));
        world.slots.done(reading.0, at(world.now));
        assert_eq!(world.uses("c", For::Asked), Ok(vec!["charts"]));
        let mut world = World::new(4);
        world.slots.set_charts(Some("charts"));
        let _held = ["page", "a", "b"].map(|to| world.hold(to, For::Page).expect("a way"));
        world.uses("charts", For::Asked).expect("a way");
        assert_eq!(world.uses("c", For::Page), Ok(vec!["page"]), "a page's own, all are held");
    }

    /// They are looked at with the page, not in its place.
    #[test]
    fn charts_never_take_their_pages_way() {
        let mut world = World::new(2);
        world.uses("page", For::Page).expect("a way");
        world.slots.set_charts(Some("charts"));
        assert_eq!(world.uses("charts", For::Page), Ok(vec![]));
        assert_eq!(world.uses("a", For::Asked), Ok(vec!["charts"]), "nobody reads them now");
        assert_eq!(world.uses("charts", For::Page), Ok(vec!["a"]));
        assert_eq!(world.open(), ["page", "charts"]);
        let mut world = World::new(1);
        world.uses("page", For::Page).expect("a way");
        world.slots.set_charts(Some("charts"));
        assert_eq!(world.uses("charts", For::Page), Err(Full { most: 1 }));
    }

    #[test]
    fn a_way_that_is_being_opened_is_not_closed() {
        let mut slots = Slots::new(1, at(600));
        let (first, _) = slots.hold(&"a", For::Page, at(1)).expect("a way");
        assert!(!slots.is_open(&"a"));
        assert_eq!(slots.hold(&"b", For::Page, at(2)), Err(Full { most: 1 }));
        // Two wait for the same one, and it fails for both.
        let (second, closed) = slots.hold(&"a", For::Page, at(3)).expect("a way");
        assert!(closed.is_empty());
        slots.done(first, at(4));
        assert!(slots.is_held(&second));
        assert!(slots.is_wanted(&"a"));
        slots.done(second, at(5));
        assert!(!slots.is_wanted(&"a"));
        assert!(slots.hold(&"b", For::Page, at(6)).is_ok(), "nothing is left of it");
    }

    #[test]
    fn a_use_counts_for_its_own_way_only() {
        let mut world = World::new(4);
        let (old, _) = world.hold("a", For::Page).expect("a way");
        world.uses("b", For::Asked).expect("a way");
        world.slots.close(|to| *to == "a");
        assert_eq!(world.open(), ["b"], "the others stay");
        let (new, _) = world.hold("a", For::Page).expect("a way");
        world.slots.done(old, at(2));
        assert_eq!(world.slots.wakes(), Some(at(602)), "somebody holds the new one, but not b");
        assert_eq!(world.slots.idle(at(602)), ["b"]);
        assert_eq!(world.slots.wakes(), None);
        world.slots.done(new, at(3));
        assert_eq!(world.slots.wakes(), Some(at(603)));
    }

    #[test]
    fn a_way_nobody_uses_is_closed() {
        let mut world = World::new(4);
        assert_eq!(world.slots.wakes(), None);
        world.uses("a", For::Page).expect("a way");
        let held = world.hold("b", For::Watch).expect("a way");
        world.uses("c", For::Asked).expect("a way");
        assert_eq!(world.slots.wakes(), Some(at(601)));
        assert_eq!(world.slots.idle(at(600)), [""; 0]);
        assert_eq!(world.slots.idle(at(601)), ["a"]);
        assert_eq!(world.slots.idle(at(9000)), ["c"]);
        world.slots.done(held.0, at(9000));
        assert_eq!((world.slots.idle(at(9599)).len(), world.slots.idle(at(9600))), (0, vec!["b"]));
    }

    /// Whatever is asked for in whatever order, there are never too many, one
    /// that nobody else holds is always for the page, and nobody loses the way
    /// they look at.
    #[test]
    fn there_are_never_too_many() {
        let mut chance = crate::wire::Chance::new(7);
        let mut below = |end: u64| {
            chance.between(Duration::ZERO, Duration::from_nanos(end)).as_nanos() as u64 % end
        };
        let clusters = ["a", "b", "c", "d", "e", "f", "g"];
        for most in 1..6 {
            let mut slots = Slots::new(most, at(600));
            let mut holds: Vec<(Hold, &str)> = Vec::new();
            let mut page = "";
            for now in 0..4000 {
                if below(50) == 0 {
                    slots.set_charts([None, Some("f"), Some("g")][below(3) as usize]);
                }
                let to = clusters[below(7) as usize];
                let whose = [For::Page, For::Asked, For::Watch, For::Spare][below(4) as usize];
                if below(3) == 0 && !holds.is_empty() {
                    slots.done(holds.swap_remove(below(holds.len() as u64) as usize).0, at(now));
                    continue;
                }
                let is_charts = slots.charts() == Some(&to);
                match slots.hold(&to, whose, at(now)) {
                    Ok((hold, closed)) => {
                        slots.opened(&hold);
                        if whose == For::Page && !is_charts {
                            page = to;
                        }
                        assert!(!closed.contains(&page) && !closed.contains(&to));
                        assert!(whose != For::Spare || closed.is_empty());
                        holds.push((hold, to));
                    }
                    Err(full) => {
                        assert_eq!(full.most, most);
                        assert!(whose != For::Page || is_charts && most == 1);
                    }
                }
                assert!(slots.ways.len() <= most);
                assert_eq!(slots.page.unwrap_or(""), page);
                let others = slots.ways.iter().filter(|way| way.to != page).count();
                assert!(most == 1 || whose == For::Page || others < most, "one is the page's");
                for (hold, to) in &holds {
                    let way = slots.ways.iter().find(|way| way.number == hold.number);
                    assert!(way.is_none_or(|way| way.to == *to && way.asks > 0));
                }
            }
        }
    }

    #[test]
    fn one_signs_in_at_a_time() {
        let mut turns = SignIns::default();
        assert_eq!(turns.turn(&"a", For::Watch), Turn::IsntAsked);
        assert_eq!(turns.turn(&"a", For::Page), Turn::SignsIn);
        assert_eq!(turns.turn(&"a", For::Page), Turn::Waits, "the same person, twice");
        assert_eq!((turns.turn(&"b", For::Asked), turns.running()), (Turn::Waits, Some(&"a")));
        turns.over(&"b", true);
        assert_eq!(turns.turn(&"b", For::Asked), Turn::Waits, "it was not b's");
        turns.over(&"a", true);
        assert_eq!(
            [turns.turn(&"a", For::Spare), turns.turn(&"b", For::Asked)],
            [Turn::SignedIn, Turn::SignsIn]
        );
        turns.over(&"b", false);
        assert_eq!(turns.turn(&"b", For::Asked), Turn::SignsIn, "it failed, and is tried again");
        turns.forget(|to| *to == "b");
        turns.forget(|to| *to == "a");
        assert_eq!(
            [turns.turn(&"a", For::Watch), turns.turn(&"a", For::Page)],
            [Turn::IsntAsked, Turn::SignsIn]
        );
    }

    #[test]
    fn watches_are_shared_out() {
        assert_eq!(share(10, 4), [2, 2, 2, 2]);
        assert_eq!(share(4, 4), [1, 1, 1, 1]);
        assert_eq!(share(2, 4), [1, 1, 0, 0]);
        assert_eq!((share(0, 2), share(5, 0)), (vec![0, 0], vec![]));
    }
}
