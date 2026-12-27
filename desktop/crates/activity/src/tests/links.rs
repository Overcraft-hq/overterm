//! From another view to what it is about here.

use overterm_activity::list::Scope;
use overterm_activity::sockets::Protocol;

use super::*;
use crate::links::Link;

const WEB: Option<TabId> = Some(TabId(7));

impl Stage<'_> {
    /// As a link does it, from a page that isn't there: the scope is one that
    /// the person had left it in.
    fn follow(&mut self, scope: Scope, link: Link) {
        self.page.update(self.cx, |it, cx| {
            for section in Section::ALL {
                it.go(section, cx);
                it.set_filter("name:nothing", cx);
                it.set_scope(scope.clone(), cx);
            }
            it.set_shown(false, cx);
            it.set_shown(true, cx);
            it.follow(link, cx);
        });
    }

    fn port(&mut self) -> Option<u16> {
        self.read(|it| {
            let at = it.part().listing.chosen.single()?;
            Some(it.port(at)?.port)
        })
    }

    fn scope(&mut self) -> Scope {
        self.read(|it| it.part().scope.clone())
    }
}

#[gpui::test]
fn a_tab_is_all_that_is_listed(cx: &mut TestAppContext) {
    let mut it = open(cx);
    it.follow(Scope::Checkout("/elsewhere".into()), Link::Tab(TabId(8)));
    it.until(|it| it.names().iter().any(|it| it.trim() == "claude"));
    assert!(!it.names().iter().any(|it| it.trim() == "node"));
    assert_eq!((it.read(|it| it.section), it.scope()), (Section::Processes, Scope::Tab(TabId(8))));
}

#[gpui::test]
fn a_process_is_chosen_whatever_hid_it(cx: &mut TestAppContext) {
    let mut it = open(cx);
    let id = |it: &mut Stage<'_>, pid| it.read(|it| it.census_id(pid));
    let (node, others) = (id(&mut it, 1_102), id(&mut it, 200));
    // It is folded away, and nothing is read yet when the link comes.
    it.choose("      npm");
    it.press("left");
    it.follow(Scope::AllTabs, Link::Process(node, WEB));
    it.until(|it| it.chosen() == [1_102]);
    assert_eq!(it.scope(), Scope::Tab(TabId(7)));
    // It isn't in that tab, nor this user's.
    it.press("u");
    it.follow(Scope::AllTabs, Link::Process(others, WEB));
    it.until(|it| it.chosen() == [200]);
    assert_eq!(it.scope(), Scope::Computer);
    assert!(it.read(|it| it.follows));

    let gone = Id::new(4_000, 1);
    it.follow(Scope::AllTabs, Link::Process(gone, WEB));
    it.until(|it| it.said().is_some());
    assert_eq!(it.said().unwrap(), "It has ended.");
}

#[gpui::test]
fn a_port_is_chosen_beside_those_of_its_checkout(cx: &mut TestAppContext) {
    let mut it = open(cx);
    let port = |port, tab| Link::Port { port, protocol: Protocol::Tcp, tab };
    it.follow(Scope::AllTabs, port(5_173, WEB));
    it.until(|it| it.port() == Some(5_173));
    let checkout = "/home/ann/work/shop";
    assert_eq!(it.scope(), Scope::Checkout(checkout.into()));
    // Another checkout's: wider, until it is there.
    it.follow(Scope::AllTabs, port(8_080, WEB));
    it.until(|it| it.port() == Some(8_080));
    assert_eq!(it.scope(), Scope::Computer);

    it.follow(Scope::AllTabs, port(4_000, WEB));
    it.until(|it| it.said().is_some());
    assert_eq!(it.said().unwrap(), "Nothing listens on :4000 now.");
}

/// Seen elsewhere a moment before it is in a whole reading, and awaited until
/// the person does something else.
#[gpui::test]
fn a_port_is_waited_for_until_a_key(cx: &mut TestAppContext) {
    let mut it = open(cx);
    let link = Link::Port { port: 4_000, protocol: Protocol::Tcp, tab: WEB };
    it.press("2");
    it.until(|it| it.read(|it| it.made().is_some()));
    // Its reading is as old as the link.
    let after = u64::MAX;
    it.page.update(it.cx, |it, cx| {
        it.follow(link, cx);
        it.wanted.as_mut().unwrap().after = after;
    });
    let before = it.number();
    it.until(|it| it.number() > before + 1);
    assert!(it.said().is_none() && it.read(|it| it.wanted.is_some()));
    let server = Program::new(1_103, 1_101, "deno").on(3).listens("127.0.0.1", 4_000);
    it.computer.add(server);
    it.until(|it| it.port() == Some(4_000));

    let link = Link::Port { port: 4_001, protocol: Protocol::Tcp, tab: WEB };
    it.page.update(it.cx, |it, cx| {
        it.follow(link, cx);
        it.wanted.as_mut().unwrap().after = after;
    });
    it.press("1");
    assert!(it.read(|it| it.wanted.is_none()));
}
