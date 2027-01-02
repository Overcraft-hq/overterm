//! What it looks like, drawn by the system's own renderer without a window on the screen.
//! `OVERTERM_PICTURES=<folder>` keeps it for a person to look at.

use gpui::{AppContext as _, HeadlessAppContext};

use overterm_kube_detail::tab::Tab;

use super::*;

#[cfg(target_os = "macos")]
fn headless() -> Option<HeadlessAppContext> {
    use gpui_platform_apple::{AppleTextSystem, metal_renderer::MetalHeadlessRenderer};
    // A machine without a graphics card of any kind (some CI's) has none.
    MetalHeadlessRenderer::new().ok()?;
    let renderer = || Ok(Some(Box::new(MetalHeadlessRenderer::new()?) as Box<_>));
    let text = Arc::new(AppleTextSystem::new());
    Some(HeadlessAppContext::with_platform(text, Arc::new(()), renderer))
}

#[cfg(target_os = "linux")]
fn headless() -> Option<HeadlessAppContext> {
    use gpui_renderer_wgpu::{CosmicTextSystem, WgpuHeadlessRenderer};
    WgpuHeadlessRenderer::new().ok()?;
    let renderer = || Ok(Some(Box::new(WgpuHeadlessRenderer::new()?) as Box<_>));
    let text = Arc::new(CosmicTextSystem::new("DejaVu Sans Mono"));
    Some(HeadlessAppContext::with_platform(text, Arc::new(()), renderer))
}

fn theme(is_dark: bool) -> overterm_window::ChromeTheme {
    use overterm_window::Tone;
    let (dark, light) = (Tone(0.086, 0.090, 0.102), Tone(1.0, 1.0, 1.0));
    let ground = if is_dark { dark } else { light };
    overterm_window::ChromeTheme::of(ground, if is_dark { light } else { Tone(0.11, 0.11, 0.12) })
}

/// A page that is drawn as it would be in a window, with nothing else in it.
struct Drawn {
    cx: HeadlessAppContext,
    window: gpui::AnyWindowHandle,
    page: Entity<Page>,
    _fake: Fake,
}

impl Drawn {
    fn new(is_dark: bool, context: &str) -> Option<Self> {
        Self::over(is_dark, context, options(), |_| {})
    }

    fn over(
        is_dark: bool,
        context: &str,
        options: Options,
        serves: impl Fn(&Fake),
    ) -> Option<Self> {
        Self::as_wide_as(1_400., is_dark, context, options, serves)
    }

    fn as_wide_as(
        width: f32,
        is_dark: bool,
        context: &str,
        options: Options,
        serves: impl Fn(&Fake),
    ) -> Option<Self> {
        let mut cx = headless()?;
        cx.background_executor().allow_parking();
        cx.update(|cx| {
            overterm_fonts::register(|fonts| cx.text_system().add_fonts(fonts)).unwrap();
        });
        let fake = server();
        super::detail::speaks(&fake);
        serves(&fake);
        fake.list("/api/v1/secrets", |it| it.put("shop", "db", "Opaque"));
        let (clusters, _) = cx.update(|cx| made(&fake, options, cx));
        let page = Rc::new(RefCell::new(None));
        let theirs = page.clone();
        let opened = cx.open_window(size(px(width), px(860.)), move |window, cx| {
            let types: crate::Types = Rc::new(|_, _, _, _| {});
            let made = cx
                .new(|cx| Page::new(clusters, gpui::WeakEntity::new_invalid(), types, window, cx));
            made.update(cx, |it, cx| {
                it.apply(&theme(is_dark), cx);
                it.set_shown(true, cx);
            });
            theirs.replace(Some(made.clone()));
            made
        });
        let window = opened.unwrap().into();
        let page = page.borrow().clone().unwrap();
        let mut drawn = Self { cx, window, page, _fake: fake };
        drawn.until(|it, cx| it.clusters.read(cx).is_read);
        drawn.update(|it, _, cx| it.pick_context(context, cx));
        drawn.until(|it, _| !it.view.is_empty());
        Some(drawn)
    }

    fn update(&mut self, change: impl FnOnce(&mut Page, &mut Window, &mut Context<Page>)) {
        let page = self.page.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                page.update(cx, |it, cx| change(it, window, cx));
            })
            .unwrap();
    }

    fn until(&mut self, mut is_so: impl FnMut(&Page, &App) -> bool) {
        let start = Instant::now();
        loop {
            self.cx.background_executor().advance_clock(Duration::from_millis(50));
            self.cx.run_until_parked();
            let page = self.page.clone();
            if self.cx.update(|cx| is_so(page.read(cx), cx)) {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "it never came");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn keep(mut self, name: &str) {
        keep(&mut self.cx, self.window, name);
    }
}

fn keep(cx: &mut HeadlessAppContext, window: gpui::AnyWindowHandle, name: &str) {
    for _ in 0..8 {
        cx.update_window(window, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        })
        .unwrap();
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(20));
        cx.background_executor().advance_clock(Duration::from_millis(100));
    }
    let picture = cx.capture_screenshot(window).unwrap();
    if let Some(folder) = std::env::var_os("OVERTERM_PICTURES") {
        std::fs::create_dir_all(&folder).unwrap();
        picture.save(Path::new(&folder).join(format!("{name}.png"))).unwrap();
    }
    let points: std::collections::HashSet<_> = picture.pixels().map(|it| it.0).collect();
    assert!(points.len() > 20, "{name} is empty");
}

#[test]
fn the_page() {
    for (name, is_dark, context, over) in [
        ("page-dark", true, "fake-dev", ""),
        ("page-light", false, "fake-prod", ""),
        ("page-picker", true, "fake-dev", "n"),
        ("page-keys", true, "fake-dev", "?"),
    ] {
        let Some(mut drawn) = Drawn::new(is_dark, context) else {
            eprintln!("no pictures: nothing here can draw");
            return;
        };
        if !over.is_empty() {
            drawn.update(|it, window, cx| {
                it.press(over, window, cx);
            });
        }
        drawn.keep(name);
    }
}

#[test]
fn an_object() {
    for (name, is_dark, kind, tab) in [
        ("detail-overview-dark", true, "deployments.apps", Tab::Overview),
        ("detail-overview-light", false, "pods", Tab::Overview),
        ("detail-log-dark", true, "pods", Tab::Logs),
        ("detail-log-light", false, "deployments.apps", Tab::Logs),
        ("detail-yaml", true, "deployments.apps", Tab::Yaml),
        ("detail-events", false, "pods", Tab::Events),
        ("detail-history", true, "deployments.apps", Tab::History),
        ("detail-secret", true, "secrets", Tab::Overview),
    ] {
        let Some(mut drawn) = Drawn::new(is_dark, "fake-dev") else { return };
        drawn.update(|it, _, cx| it.show_kind(kind, cx));
        drawn.until(|it, _| !it.view.is_empty());
        drawn.update(|it, window, cx| {
            it.tab = tab;
            overterm_resource_list::Lists::pressed(it, 0, window, cx);
        });
        drawn.until(|it, cx| {
            let is_there = it.opened_detail().unwrap().kept.read(|it| match tab {
                Tab::Events => it.events().read.is_some(),
                Tab::History => it.history().is_some_and(|it| it.entries.len() > 1),
                Tab::Overview if kind != "secrets" => {
                    it.tree().is_some_and(|it| !it.root.children.is_empty())
                }
                _ => true,
            });
            is_there && (tab != Tab::Logs || !it.log_text(cx).is_empty())
        });
        if tab == Tab::Logs {
            drawn.update(|it, window, cx| {
                it.log.filters.update(cx, |it, cx| it.set_text("till", cx));
                (it.log.is_marked, it.log.has_errors) = (true, true);
                if kind == "pods" {
                    it.pin(overterm_logs::errors::pin_text("one\ntwo"), cx);
                } else {
                    it.turn_form(window, cx);
                }
            });
        }
        if tab == Tab::History {
            drawn.update(|it, _, cx| {
                let history = it.opened_detail().unwrap();
                let id = history.kept.read(|it| {
                    let entries = &it.history().unwrap().entries;
                    entries.iter().find(|it| it.revision.is_some()).unwrap().id.clone()
                });
                it.turn_change(&id, cx);
            });
        }
        drawn.keep(name);
    }
}

/// The checkout's panel, as narrow as a sidebar.
#[test]
fn the_panel_of_a_checkout() {
    use crate::rail::Rail;
    use crate::rail::reading::Place;
    use overterm_kube_gitops::binding::Binding;
    use overterm_kube_gitops::checkout::Checkout;
    use overterm_kube_gitops::manifests::{Guess, Manifests};

    for (name, bound) in [
        ("panel-unbound", None),
        ("panel-bound", Some("fake-dev")),
        ("panel-production", Some("fake-prod")),
    ] {
        let Some(mut cx) = headless() else { return };
        cx.background_executor().allow_parking();
        cx.update(|cx| {
            overterm_fonts::register(|fonts| cx.text_system().add_fonts(fonts)).unwrap();
        });
        let fake = server();
        super::rail::deployed(&fake);
        let (clusters, _) = cx.update(|cx| made(&fake, options(), cx));
        let checkout = "/work/fleet";
        let binding = bound.map(|context| Binding {
            checkout: checkout.into(),
            context: context.into(),
            namespace: if context == "fake-prod" { "payments" } else { "shop" }.into(),
            release: None,
            selector: None,
            workloads: Vec::new(),
        });
        let guess = Guess {
            namespaces: vec!["shop".into()],
            from: "1 manifest".into(),
            ..Guess::default()
        };
        let place = Place {
            name: checkout.into(),
            checkout: Checkout { root: checkout.into(), remotes: Vec::new(), branch: None },
            manifests: Manifests::default(),
            guess,
            stands: None,
            unlisted: None,
        };
        let made = Rc::new(RefCell::new(None));
        let theirs = made.clone();
        let processes = Processes::new(overterm_platform::process::warden::Guard::Nobody).unwrap();
        let window = cx.open_window(size(px(300.), px(560.)), move |window, cx| {
            let types: crate::Types = Rc::new(|_, _, _, _| {});
            let nowhere = gpui::WeakEntity::new_invalid;
            let page = cx.new(|cx| Page::new(clusters.clone(), nowhere(), types, window, cx));
            let rail = cx.new(|cx| Rail::new(page, processes, nowhere(), cx));
            rail.update(cx, |it, cx| it.stands_in(place, &theme(true), cx));
            if let Some(binding) = binding {
                clusters.update(cx, |it, cx| it.bindings_are(binding, cx));
            }
            theirs.replace(Some(rail.clone()));
            rail
        });
        let (window, rail) = (window.unwrap().into(), made.borrow().clone().unwrap());
        let start = Instant::now();
        loop {
            cx.background_executor().advance_clock(Duration::from_millis(50));
            cx.run_until_parked();
            let is_there = |it: &Rail, cx: &App| match bound {
                Some(_) => !it.lines.workloads.is_empty() && !it.deploys.lines.is_empty(),
                None => it.clusters.read(cx).is_read,
            };
            if cx.update(|cx| is_there(rail.read(cx), cx)) {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "it never came");
            std::thread::sleep(Duration::from_millis(2));
        }
        keep(&mut cx, window, name);
    }
}

/// Everything that charts are made of.
#[test]
fn what_deploys() {
    for (name, is_dark) in [("deploys-dark", true), ("deploys-light", false)] {
        let link = RefCell::new(None);
        let serves = |fake: &Fake| {
            link.replace(Some(super::gitops::deploys(fake)));
        };
        let Some(mut drawn) = Drawn::over(is_dark, "fake-dev", options(), serves) else { return };
        let link = link.take().unwrap();
        drawn.update(|it, _, cx| it.follow_link(&link, cx));
        drawn.until(|it, _| {
            let header = it.opened_detail().unwrap().kept.read(|it| it.deploys(clusters::wall()));
            header.is_some_and(|it| it.cause.is_some())
        });
        drawn.keep(name);
    }
}

#[test]
fn the_runs() {
    let link = RefCell::new(None);
    let serves = |fake: &Fake| {
        link.replace(Some(super::runs::runs(fake)));
    };
    let Some(mut drawn) = Drawn::over(true, "fake-dev", options(), serves) else { return };
    let link = link.take().unwrap();
    drawn.update(|it, _, cx| {
        it.tab = Tab::Runs;
        it.follow_link(&link, cx);
    });
    drawn.until(|it, _| it.opened_detail().unwrap().kept.read(|it| it.runs().is_some()));
    drawn.keep("runs-dark");
}

#[test]
fn the_changes() {
    let link = RefCell::new(None);
    let serves = |fake: &Fake| {
        link.replace(Some(super::changes::changes(fake)));
    };
    let Some(mut drawn) = Drawn::over(false, "fake-dev", options(), serves) else { return };
    let link = link.take().unwrap();
    drawn.update(|it, _, cx| {
        it.tab = Tab::History;
        it.follow_link(&link, cx);
    });
    drawn.until(|it, _| it.opened_detail().unwrap().kept.read(|it| it.changes().is_some()));
    drawn.keep("changes-light");
}

fn measured(fake: &Fake) {
    use super::metrics::{measures, node, queried, scaler, served};
    fake.serves(served(true));
    scaler(fake);
    measures(fake);
    queried(fake);
    node(fake);
}

#[test]
fn the_metrics() {
    for (name, is_dark, kind, has_prometheus) in [
        ("metrics-pod-live", true, "pods", false),
        ("metrics-pod", false, "pods", true),
        ("metrics-workload", true, "deployments.apps", true),
        ("metrics-node", false, "nodes", true),
    ] {
        let options = if has_prometheus { super::metrics::with_prometheus() } else { options() };
        let Some(mut drawn) = Drawn::over(is_dark, "fake-dev", options, measured) else { return };
        drawn.update(|it, _, cx| it.show_kind(kind, cx));
        drawn.until(|it, _| !it.view.is_empty());
        drawn.update(|it, window, cx| {
            it.tab = Tab::Metrics;
            overterm_resource_list::Lists::pressed(it, 0, window, cx);
        });
        drawn.until(|it, _| !it.opened_detail().unwrap().drawn_panels().is_empty());
        if has_prometheus {
            drawn.update(|it, _, cx| it.pick_range(overterm_kube_prometheus::span::Range::Day, cx));
            drawn.until(|it, _| it.opened_detail().unwrap().drawn_panels().len() > 1);
        } else {
            // Its samples come one by one, and no request may wait for longer than it does.
            for _ in 0..240 {
                drawn.cx.background_executor().advance_clock(Duration::from_secs(1));
                drawn.cx.run_until_parked();
                std::thread::sleep(Duration::from_millis(3));
            }
        }
        drawn.keep(name);
    }
}

#[test]
fn the_overview() {
    // As wide as a window is, and in half of a small one.
    for (name, is_dark, width, has_prometheus) in [
        ("overview-dark", true, 1_400., true),
        ("overview-light", false, 1_400., false),
        ("overview-narrow-dark", true, 720., true),
        ("overview-narrow-light", false, 720., false),
    ] {
        let options = if has_prometheus { super::metrics::with_prometheus() } else { options() };
        let busy = super::glance::busy;
        let drawn = Drawn::as_wide_as(width, is_dark, "fake-dev", options, busy);
        let Some(mut drawn) = drawn else { return };
        drawn.update(|it, window, cx| {
            it.press("1", window, cx);
        });
        let panels = if has_prometheus { 3 } else { 2 };
        drawn.until(|it, cx| {
            let glance = it.looks.as_ref().and_then(|it| it.glance.as_ref());
            glance.is_some_and(|it| {
                let it = it.read(cx);
                it.is_whole && !it.hot().is_empty() && (panels == 3 || it.panels().len() == panels)
            })
        });
        if has_prometheus {
            drawn.update(|it, _, cx| {
                let glance = it.looks.as_ref().unwrap().glance.clone().unwrap();
                glance.update(cx, |it, cx| {
                    it.pick_range(overterm_kube_prometheus::span::Range::SixHours, cx);
                });
            });
            drawn.until(|it, cx| {
                let glance = it.looks.as_ref().unwrap().glance.as_ref().unwrap();
                glance.read(cx).panels().len() == panels
            });
        }
        drawn.keep(name);
    }
}

#[test]
fn the_releases() {
    let Some(mut drawn) = Drawn::over(true, "fake-dev", options(), super::helm::releases) else {
        return;
    };
    drawn.update(|it, _, cx| it.show_section(crate::catalog::Section::Helm, cx));
    drawn.until(|it, _| it.looks.as_ref().unwrap().helm.found.is_some());
    drawn.update(|it, _, cx| {
        it.helm_key("end", cx);
        it.helm_key("enter", cx);
    });
    drawn.keep("helm-dark");
    let serves = |fake: &Fake| {
        super::helm::releases(fake);
        super::helm::records(fake);
    };
    let Some(mut drawn) = Drawn::over(true, "fake-dev", options(), serves) else { return };
    drawn.update(|it, _, cx| it.show_section(crate::catalog::Section::Helm, cx));
    drawn.until(|it, _| it.looks.as_ref().unwrap().helm.found.is_some());
    drawn.update(|it, window, cx| {
        it.helm_key("end", cx);
        it.helm_key("enter", cx);
        it.show_part(crate::helm::Part::Manifest, window, cx);
    });
    drawn.until(|it, _| super::helm::record(it).is_some());
    drawn.keep("helm-manifest-dark");
}

#[test]
fn what_deploys_here() {
    let all: [(_, _, fn(&Fake)); 3] = [
        ("gitops-dark", true, super::gitops::flux),
        ("gitops-light", false, super::gitops::flux),
        ("gitops-marks-dark", true, super::gitops::marked),
    ];
    for (name, is_dark, serves) in all {
        let Some(mut drawn) = Drawn::over(is_dark, "fake-dev", options(), serves) else { return };
        drawn.update(|it, _, cx| it.show_section(crate::catalog::Section::GitOps, cx));
        drawn.until(|it, cx| {
            it.gitops().is_some_and(|it| {
                let it = it.read(cx);
                !it.lines().is_empty() && !it.made.is_reading
            })
        });
        if name == "gitops-marks-dark" {
            drawn.update(|it, _, cx| {
                let gitops = it.gitops().unwrap().clone();
                gitops.update(cx, |it, cx| {
                    let row = it.made.row(0).unwrap().of.clone();
                    it.open_app(row.app().unwrap().clone(), cx);
                });
            });
            drawn.until(|it, cx| it.gitops().unwrap().read(cx).app_lines().len() == 3);
        }
        if name == "gitops-light" {
            drawn.update(|it, window, cx| {
                it.press("G", window, cx);
            });
        }
        drawn.keep(name);
    }
}

#[test]
fn the_reach() {
    let link = RefCell::new(None);
    let serves = |fake: &Fake| {
        link.replace(Some(super::reach::closed(fake)));
    };
    let Some(mut drawn) = Drawn::over(true, "fake-dev", options(), serves) else { return };
    let link = link.take().unwrap();
    drawn.update(|it, _, cx| {
        it.tab = Tab::Network;
        it.follow_link(&link, cx);
    });
    drawn.until(|it, _| it.opened_detail().unwrap().kept.read(|it| it.reach().is_some()));
    drawn.keep("reach-dark");
}

#[test]
fn the_switcher() {
    let Some(mut drawn) = Drawn::new(true, "fake-dev") else { return };
    drawn.update(|it, _, cx| it.hold(true, cx));
    drawn.until(|it, _| it.names().0.len() == 3);
    let page = drawn.page.clone();
    let opened = drawn.cx.open_window(size(px(1_000.), px(560.)), move |window, cx| {
        let nobody = gpui::WeakEntity::new_invalid();
        cx.new(|cx| crate::switcher::Switcher::new(page, nobody, theme(true), false, window, cx))
    });
    drawn.window = opened.unwrap().into();
    drawn.keep("contexts-dark");
}

#[test]
fn the_card() {
    let serves = |fake: &Fake| super::quick::falls(fake);
    let Some(mut drawn) = Drawn::over(true, "fake-dev", options(), serves) else { return };
    drawn.until(|it, _| it.view.len() == 2);
    drawn.update(|it, _, cx| it.open_quick(1, std::time::Duration::ZERO, cx));
    drawn.until(|it, _| super::quick::card(it).is_some_and(|it| it.1));
    drawn.keep("quick-dark");
}

#[test]
fn two_compared() {
    let serves = |fake: &Fake| super::compare::carts(fake);
    let Some(mut drawn) = Drawn::over(true, "fake-dev", options(), serves) else { return };
    drawn.update(|it, _, cx| it.show_kind("deployments.apps", cx));
    drawn.until(|it, _| it.view.len() == 1);
    drawn.update(|it, window, cx| {
        let cart = overterm_resource_list::Lists::name(it, 0).unwrap();
        it.listing.chosen.one(cart);
        it.compare(None, Some("payments".into()), window, cx);
    });
    drawn.until(|it, _| super::compare::compared(it).is_some());
    drawn.keep("compared-dark");
}

#[test]
fn a_number_of_replicas_to_type() {
    for (name, is_dark) in [("change-dark", true), ("change-light", false)] {
        let serves = |fake: &Fake| {
            super::changing::has(fake, "u-1", "41", 3);
        };
        let Some(mut drawn) = Drawn::over(is_dark, "fake-dev", options(), serves) else { return };
        drawn.update(|it, _, cx| it.show_kind("deployments.apps", cx));
        drawn.until(|it, _| it.row(0, |row, _| row.id().name == "cart") == Some(true));
        drawn.update(|it, window, cx| {
            let place = it.row(0, |row, _| row.id().to_owned()).unwrap();
            let place = it.place_of_row(&place).unwrap();
            it.open_place(place, crate::detail::From::List, cx);
            it.press("=", window, cx);
        });
        drawn.until(|it, _| matches!(it.over, Some(Over::Scale { .. })));
        drawn.keep(name);
    }
}

#[test]
fn those_that_werent_deleted() {
    let Some(mut drawn) = Drawn::new(true, "fake-dev") else { return };
    drawn.update(|it, _, cx| {
        let lines = (1..5).map(|it| {
            format!("fake-dev refused it — you may not delete pod shop/p{it}: no such role")
        });
        let title = "Deleted 2 of 6 pods in fake-dev.".into();
        it.over = Some(Over::Left { title, lines: lines.collect() });
        cx.notify();
    });
    drawn.keep("left-dark");
}

/// Its text, then under it what somebody else changed, then what the server makes of it.
#[test]
fn a_text_that_is_edited() {
    use overterm_kube_detail::yaml::edit::Now;

    const CART: &str = "/apis/apps/v1/namespaces/shop/deployments/cart";
    let serves = |fake: &Fake| {
        fake.says(CART, Some(super::editing::cart("41", 3)));
        super::changing::allows(fake, true);
        fake.takes("PATCH", CART, |_| Some(super::editing::cart("41", 5)));
    };
    let Some(mut drawn) = Drawn::over(true, "fake-dev", options(), serves) else { return };
    drawn.cx.update(overterm_editor::init);
    drawn.update(|it, _, cx| {
        let kind = overterm_kube_rows::kind::Kind::new("apps", "v1", "deployments", true);
        let id = overterm_kube_rows::row::Id { namespace: Some("shop"), name: "cart" }.to_owned();
        it.open_kind(&kind, &id, None, cx);
        it.edit_chosen(cx);
    });
    drawn.until(|it, _| it.edit.is_some());
    keep(&mut drawn.cx, drawn.window, "edit-text");
    drawn.update(|it, window, cx| {
        let pane = it.edit.as_ref().unwrap().pane.clone();
        pane.update(cx, |it, cx| {
            let text = it.text().to_string().replace("replicas: 3", "replicas: 5");
            it.set_text(text, window, cx);
        });
    });
    drawn.update(|it, _, cx| {
        it.edit.as_mut().unwrap().buffer.now = Now::Moved("replicas: 4".into());
        cx.notify();
    });
    keep(&mut drawn.cx, drawn.window, "edit-moved");
    drawn.update(|it, window, cx| {
        it.edit.as_mut().unwrap().buffer.now = Now::Same;
        it.try_edit(false, window, cx);
    });
    drawn.until(|it, _| it.edit.as_ref().unwrap().tried.is_some());
    keep(&mut drawn.cx, drawn.window, "edit-tried");
}

#[test]
fn a_port_and_those_that_are_forwarded() {
    let Some(mut drawn) = Drawn::over(true, "fake-dev", options(), super::forwards::serves) else {
        return;
    };
    drawn.until(|it, _| it.view.len() == 2);
    drawn.update(|it, window, cx| {
        let first = overterm_resource_list::Lists::name(it, 0).unwrap();
        it.listing.chosen.one(first);
        it.press("f", window, cx);
    });
    drawn.until(|it, _| matches!(it.over, Some(Over::Forward { .. })));
    drawn.keep("forward-card-dark");
    for is_dark in [true, false] {
        let Some(mut drawn) = Drawn::over(is_dark, "fake-dev", options(), super::forwards::serves)
        else {
            return;
        };
        drawn.until(|it, _| it.view.len() == 2);
        drawn.update(|it, window, cx| {
            let first = overterm_resource_list::Lists::name(it, 0).unwrap();
            it.listing.chosen.one(first);
            it.press("F", window, cx);
        });
        drawn.until(|it, cx| it.clusters.read(cx).forwards().iter().any(|it| it.pid.is_some()));
        drawn.update(|it, _, cx| {
            let (first, prod) = {
                let clusters = it.clusters.read(cx);
                let first = clusters.forwards()[0].wanted().unwrap();
                (first, clusters.contexts.get("fake-prod").unwrap().clone())
            };
            let mut gone = first.clone();
            gone.context = prod;
            gone.goes.target.name = "gone".into();
            it.clusters.update(cx, |it, cx| it.start_forward(gone, cx));
            it.show_section(crate::catalog::Section::Forwards, cx);
        });
        drawn.until(|it, cx| it.clusters.read(cx).forwards()[1].state.is_stopped());
        drawn.keep(if is_dark { "forwards-dark" } else { "forwards-light" });
    }
}
