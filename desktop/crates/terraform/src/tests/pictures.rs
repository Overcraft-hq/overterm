//! The panel, a plan and a question drawn by the system's own renderer, without a window on
//! the screen. `OVERTERM_PICTURES=<folder>` keeps them for a person to look at.

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{Context, HeadlessAppContext, Window, px, size};
use overterm_layout::Opening;
use overterm_terminal::TerminalSettings;
use overterm_terraform_run::session::PlanNow;
use overterm_window::Workspace;

use super::jobs::{MOCKED, TESTED};
use super::support::{Asked, Desk, Scripted, Views, production};
use crate::ROOTS;
use crate::jobs::Job;
use crate::plan::{PlanView, Shows};
use crate::reviewed::Section;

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

fn picture(dark: bool, wide: bool) {
    let Some(mut cx) = headless() else {
        eprintln!("no pictures: nothing here can draw");
        return;
    };
    let Some(desk) = Desk::with_terraform() else { return };
    desk.has("envs/dev/more.auto.tfvars", "size = 20\n");
    desk.has("examples/small/main.tf", "module \"net\" {\n  source = \"../../modules/net\"\n}\n");
    desk.has("envs/dev/vpc.tf", "module \"vpc\" {\n  source = \"acme/vpc/acme\"\n}\n");
    desk.has("envs/dev/tests/net.tftest.hcl", MOCKED);
    desk.says(
        "init.stdout",
        "{\"@message\":\"- Installing acme/acme v1.0.0...\",\"type\":\"log\"}\n",
    );
    desk.says("test.stdout", TESTED);
    desk.says("test.exit", "1");
    cx.allow_parking();
    cx.update(gpui_base::init);
    cx.update(|cx| overterm_fonts::register(|it| cx.text_system().add_fonts(it)).unwrap());
    let mut settings = TerminalSettings::default();
    if !dark {
        let colors = &mut settings.colors;
        std::mem::swap(&mut colors.background, &mut colors.foreground);
    }
    let app = cx.update(|cx| desk.app(Some(production("envs/dev")), cx));
    let views = Views::default();
    let reviewed = Rc::<std::cell::RefCell<Option<crate::ReviewedRoots>>>::default();
    let host = Rc::new(Scripted {
        settings: settings.clone(),
        platform: desk.platform.clone(),
        app,
        typed: Rc::default(),
        asked: Asked::default(),
        views: views.clone(),
        gh: (desk.gh(), desk.processes.clone()),
        reviewed: reviewed.clone(),
    });
    let opened =
        cx.open_window(size(px(if wide { 1_400.0 } else { 940.0 }), px(820.0)), |window, cx| {
            window.activate_window();
            gpui::AppContext::new(cx, |cx| Workspace::new(host, settings, true, window, cx))
        });
    let window = opened.unwrap();
    type Tell<'a> = &'a mut dyn FnMut(&mut Workspace, &mut Window, &mut Context<Workspace>);
    let tell = |cx: &mut HeadlessAppContext, tell: Tell| {
        cx.update_window(window.into(), |root, window, cx| {
            let root = root.downcast::<Workspace>().unwrap();
            root.update(cx, |it, cx| tell(it, window, cx));
        })
        .unwrap();
        cx.run_until_parked();
    };
    let workspace = window.root(&mut cx).unwrap();
    let top = desk.top.clone();
    tell(&mut cx, &mut |it, window, cx| {
        it.open_terminal(Some(top.clone()), Opening::Here, None, window, cx);
        if it.shown_panel().is_none_or(|panel| panel.about().id != ROOTS.id) {
            it.show_panel(ROOTS.id, window, cx);
        }
    });
    let (roots, plans, every) = views.take().unwrap();
    type Is<'a> = &'a dyn Fn(&gpui::App) -> bool;
    let until = |cx: &mut HeadlessAppContext, what: &str, is_so: Is| {
        for _ in 0..4_000 {
            cx.run_until_parked();
            if cx.update(|cx| is_so(cx)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
            cx.advance_clock(Duration::from_millis(50));
        }
        panic!("never: {what}");
    };
    until(&mut cx, "listed", &|cx| matches!(roots.read(cx).seen, crate::panel::Seen::Is(_)));
    cx.update(|cx| roots.update(cx, |it, cx| it.press("envs/dev", cx)));
    until(&mut cx, "its card", &|cx| roots.read(cx).card.is_some());
    let shoot = |cx: &mut HeadlessAppContext, name: &str| {
        for _ in 0..3 {
            cx.update_window(window.into(), |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            })
            .unwrap();
            cx.run_until_parked();
        }
        let picture = cx.capture_screenshot(window.into()).unwrap();
        if let Some(folder) = std::env::var_os("OVERTERM_PICTURES") {
            std::fs::create_dir_all(&folder).unwrap();
            let shade = if dark { "dark" } else { "light" };
            let shade = if wide { shade.to_owned() } else { format!("{shade}-narrow") };
            picture.save(Path::new(&folder).join(format!("terraform-{name}-{shade}.png"))).unwrap();
        }
        let colors: std::collections::HashSet<_> = picture.pixels().map(|it| it.0).collect();
        assert!(colors.len() > 50, "{name} is empty");
    };
    let asks = |cx: &mut HeadlessAppContext| {
        until(cx, "a question", &|cx| workspace.read(cx).confirmation(cx).is_some());
    };
    let yes = |cx: &mut HeadlessAppContext| {
        cx.update_window(window.into(), |_, window, cx| {
            window.dispatch_keystroke(gpui::Keystroke::parse("enter").unwrap(), cx);
        })
        .unwrap();
    };
    cx.update_window(window.into(), |_, window, cx| {
        roots.update(cx, |it, cx| it.plan(overterm_terraform_run::Scope::All, window, cx));
    })
    .unwrap();
    asks(&mut cx);
    shoot(&mut cx, "asks-to-plan");
    yes(&mut cx);
    until(&mut cx, "a plan", &|cx| matches!(&plans.read(cx).shows, Shows::Plan(_, Some(_))));
    cx.update(|cx| {
        plans.update(cx, |it, cx| {
            let disk = it.lines.iter().find_map(|it| match it {
                crate::lines::Line::Row { id, address, .. } if address == "acme_disk.a" => {
                    Some(*id)
                }
                _ => None,
            });
            it.press_row(disk.unwrap(), cx);
        });
    });
    shoot(&mut cx, "plan");
    cx.update_window(window.into(), |_, window, cx| {
        plans.update(cx, |it, cx| it.apply(window, cx));
    })
    .unwrap();
    asks(&mut cx);
    shoot(&mut cx, "asks-to-apply");
    cx.update_window(window.into(), |_, window, cx| {
        window.dispatch_keystroke(gpui::Keystroke::parse("escape").unwrap(), cx);
    })
    .unwrap();
    let run = |cx: &mut HeadlessAppContext, job: Job| {
        cx.update_window(window.into(), |_, window, cx| {
            roots.update(cx, |it, cx| it.run(job, window, cx));
        })
        .unwrap();
    };
    run(&mut cx, Job::Init);
    asks(&mut cx);
    shoot(&mut cx, "asks-to-init");
    yes(&mut cx);
    let over = |cx: &gpui::App| match &plans.read(cx).shows {
        Shows::Init(run, _) => run.is_over(),
        _ => false,
    };
    until(&mut cx, "an init", &over);
    shoot(&mut cx, "init");
    super::jobs::has_state(&desk);
    run(&mut cx, Job::State);
    until(&mut cx, "a state", &|cx| matches!(plans.read(cx).shows, Shows::State(..)));
    cx.update(|cx| plans.update(cx, |it, cx| it.press_object("acme_disk.a", cx)));
    shoot(&mut cx, "state");
    run(&mut cx, Job::Test(None));
    let over = |cx: &gpui::App| match &plans.read(cx).shows {
        Shows::Test(run, _) => run.is_over(),
        _ => false,
    };
    until(&mut cx, "a test", &over);
    shoot(&mut cx, "test");
    let plan = |cx: &mut HeadlessAppContext| {
        cx.update_window(window.into(), |_, window, cx| {
            roots.update(cx, |it, cx| it.plan(overterm_terraform_run::Scope::All, window, cx));
        })
        .unwrap();
        until(cx, "it is over", &|cx| match &plans.read(cx).shows {
            Shows::Plan(run, page) => {
                run.is_over() && (page.is_some() || matches!(run.now(), PlanNow::Failed(_)))
            }
            _ => false,
        });
    };
    let row = |cx: &mut HeadlessAppContext, named: &str| {
        cx.update(|cx| {
            let id = plans.read(cx).lines.iter().find_map(|it| match it {
                crate::lines::Line::Row { id, address, .. } if address == named => Some(*id),
                _ => None,
            });
            id.unwrap()
        })
    };
    // Something uses what goes, and the older plan did otherwise.
    let changed = super::support::plan().replace(
        "\"root_module\":{\"resources\":[",
        "\"root_module\":{\"resources\":[{\"address\":\"acme_rule.all\",\"mode\":\"managed\",\
         \"type\":\"acme_rule\",\"name\":\"all\",\"expressions\":{\"host\":{\"references\":\
         [\"acme_host.web.id\",\"acme_host.web\"]}}},",
    );
    assert!(changed.contains("acme_host.web.id"));
    desk.says("show.stdout", &changed.replace("\"size\":20", "\"size\":40"));
    plan(&mut cx);
    let host = row(&mut cx, "acme_host.web");
    cx.update(|cx| plans.update(cx, |it, cx| it.press_row(host, cx)));
    shoot(&mut cx, "used-by");
    cx.update_window(window.into(), |_, window, cx| {
        let at = gpui::point(px(if wide { 1_050.0 } else { 600.0 }), px(260.0));
        plans.update(cx, |it, cx| it.row_menu(host, at, window, cx));
    })
    .unwrap();
    until(&mut cx, "a menu", &|cx| workspace.read(cx).menu_labels(cx).is_some());
    shoot(&mut cx, "row-menu");
    cx.update_window(window.into(), |_, window, cx| {
        window.dispatch_keystroke(gpui::Keystroke::parse("escape").unwrap(), cx);
    })
    .unwrap();
    cx.update(|cx| plans.update(cx, |it, cx| it.compare(None, cx)));
    until(
        &mut cx,
        "they are compared",
        &|cx| matches!(&plans.read(cx).shows, Shows::Compared(it) if it.said.is_some()),
    );
    shoot(&mut cx, "compared");
    super::more::applies_badly(&desk);
    plan(&mut cx);
    cx.update_window(window.into(), |_, window, cx| {
        plans.update(cx, |it, cx| it.apply(window, cx));
    })
    .unwrap();
    asks(&mut cx);
    cx.update_window(window.into(), |_, window, cx| {
        for letter in "envs/dev".chars() {
            let key = gpui::Keystroke {
                key: letter.to_string(),
                key_char: Some(letter.to_string()),
                ..Default::default()
            };
            window.dispatch_keystroke(key, cx);
        }
    })
    .unwrap();
    yes(&mut cx);
    let over = |cx: &gpui::App| match &plans.read(cx).shows {
        Shows::Apply(run) => run.is_over(),
        _ => false,
    };
    until(&mut cx, "an apply", &over);
    shoot(&mut cx, "apply-failed");
    super::unlocking::is_locked(&desk);
    plan(&mut cx);
    shoot(&mut cx, "locked");
    typed(&mut cx, &plans);
    cx.update(|cx| plans.update(cx, |it, cx| it.show_runs(cx)));
    until(&mut cx, "they are listed", &|cx| !plans.read(cx).runs.is_empty());
    shoot(&mut cx, "runs");

    super::every::more_checkouts(&desk);
    let new = desk.top.parent().unwrap().join("shop-new");
    tell(&mut cx, &mut |it, window, cx| {
        it.open_terminal(Some(new.clone()), Opening::Here, None, window, cx);
        it.show_page(crate::EVERY.id, window, cx);
    });
    let has_all = |cx: &gpui::App| {
        let page = every.read(cx);
        page.rows.len() == 3 && page.facts.values().any(|it| it.plan.is_some())
    };
    until(&mut cx, "all are listed", &has_all);
    shoot(&mut cx, "every");
    cx.update_window(window.into(), |_, window, cx| {
        roots.update(cx, |it, cx| it.switch(crate::switcher::For::Showing, window, cx));
    })
    .unwrap();
    for _ in 0..40 {
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(25));
    }
    shoot(&mut cx, "switcher");
    cx.update_window(window.into(), |_, window, cx| {
        window.dispatch_keystroke(gpui::Keystroke::parse("escape").unwrap(), cx);
    })
    .unwrap();

    desk.says("plan.stdout", "");
    desk.says("plan.exit", "2");
    desk.git(&["init", "--quiet", "--initial-branch=fix"]);
    desk.git(&["add", "--all"]);
    desk.git(&["commit", "--quiet", "--message=one"]);
    super::reviewed::is_pull_request(&desk, &desk.git(&["rev-parse", "HEAD"]), false);
    let reviewed = reviewed.take().unwrap();
    let look = crate::Reviewed {
        root: desk.top.clone(),
        source: overterm_git::review::Source::PullRequest(4),
        changed: vec!["modules/net/main.tf".to_owned(), "envs/new/main.tf".to_owned()],
    };
    tell(&mut cx, &mut |it, window, cx| {
        it.show_page(super::support::REVIEW.id, window, cx);
        reviewed.look(Some(look.clone()), cx);
    });
    until(&mut cx, "the review is read", &|cx| reviewed.0.read(cx).found.is_some());
    shoot(&mut cx, "review");
    let does = |cx: &mut HeadlessAppContext,
                does: &dyn Fn(&mut Section, &mut Window, &mut Context<Section>)| {
        cx.update_window(window.into(), |_, window, cx| {
            reviewed.0.update(cx, |it, cx| does(it, window, cx));
        })
        .unwrap();
    };
    does(&mut cx, &|it, window, cx| it.plan("envs/dev", window, cx));
    asks(&mut cx);
    shoot(&mut cx, "asks-to-plan-a-review");
    yes(&mut cx);
    until(&mut cx, "its plan", &|cx| matches!(&plans.read(cx).shows, Shows::Plan(_, Some(_))));
    does(&mut cx, &|it, window, cx| it.post(window, cx));
    asks(&mut cx);
    shoot(&mut cx, "asks-to-post");
}

/// Two that write in a terminal, one of which nobody could place.
fn typed(cx: &mut HeadlessAppContext, plans: &gpui::Entity<PlanView>) {
    use overterm_terraform::backend::Identity;
    use overterm_terraform::command::command;
    use overterm_terraform_run::Wrote;
    let (session, place) = cx.update(|cx| {
        let it = plans.read(cx);
        match &it.shows {
            Shows::Plan(run, _) => (it.session(cx), run.place().clone()),
            _ => unreachable!(),
        }
    });
    let now = std::time::SystemTime::now();
    let whole = Wrote::Checkout(place.checkout.clone());
    session.typed(&command("make apply").unwrap(), whole, now).ends(Some(2));
    let identity = Identity { backend: "local".into(), location: "a".into() };
    let one = Wrote::State(place, identity);
    drop(session.typed(&command("terraform state rm a.b").unwrap(), one, now));
}

#[test]
fn it_looks_right_in_the_dark() {
    picture(true, true);
}

#[test]
fn it_has_room_in_a_narrow_window() {
    picture(true, false);
}

#[test]
fn and_in_both_at_once() {
    picture(false, false);
}

#[test]
fn and_in_the_light() {
    picture(false, true);
}
