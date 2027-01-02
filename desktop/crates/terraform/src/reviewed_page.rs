//! How the roots that a review touches are drawn.

use gpui::accesskit::Role;
use gpui::{AnyElement, Context, Div, FontWeight, MouseButton, Window, div, prelude::*, px};
use overterm_terraform::said::escaped;
use overterm_terraform_run::session::{PlanNow, PlanRun};
use overterm_window::{push, tip};

use crate::card::{badge, small};
use crate::page::ago;
use crate::reading::name;
use crate::reviewed::{Found, Section, Touched};

/// More of them scroll.
const HIGHEST: f32 = 200.0;

impl Section {
    fn head(&self, found: &Found, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let count = found.roots.len();
        let s = if count == 1 { "" } else { "s" };
        let fold = if self.is_folded { "▸" } else { "▾" };
        let title = div()
            .id("fold terraform")
            .debug_selector(|| "review fold".into())
            .role(Role::Button)
            .aria_label(if self.is_folded { "Show the roots" } else { "Hide the roots" })
            .flex_none()
            .cursor_pointer()
            .font_weight(FontWeight::SEMIBOLD)
            .child(format!("{fold} Terraform · {count} root{s} touched"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.is_folded = !this.is_folded;
                cx.notify();
            }));
        let place = match &found.head {
            Some(head) if head.behind.is_none() => {
                let folder = head.tree.folder.to_string_lossy();
                format!("planned in {} ({})", head.tree.name(), escaped(&folder))
            }
            Some(_) => "the roots as they are in this checkout".to_owned(),
            None => {
                "its head isn’t checked out here: the roots as they are in this checkout".to_owned()
            }
        };
        let post = (found.pull.is_some() && found.is_here()).then(|| {
            let is_free = self.posting.is_none();
            push("Post to Pull Request…", false, theme)
                .debug_selector(|| "review post".into())
                .flex_none()
                .when(!is_free, |it| it.opacity(0.5))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if is_free {
                        this.post(window, cx);
                    }
                }))
        });
        div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .px(px(14.0))
            .py(px(5.0))
            .child(title)
            .child(small(theme).flex_1().min_w_0().truncate().child(place))
            .children(post)
    }

    fn root(&self, root: &Touched, found: &Found, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let run = self.last(root, cx);
        let plan = run.as_ref().map(|run| {
            let mut words = plan_words(run);
            if self.is_of_another(run, found, cx) {
                words.push_str(" · of another commit");
            }
            let sign = format!("review plan of {}: {words}", root.path);
            small(theme).flex_none().debug_selector(move || sign).child(words)
        });
        let can = root.place.is_some() && found.is_here();
        let is_new = root.place.is_none().then(|| {
            let words = if found.is_here() { "gone" } else { "new in this review" };
            small(theme).flex_none().child(words)
        });
        let button = |words: &'static str, sign: &str| {
            let sign = format!("{sign} {}", root.path);
            let id = gpui::SharedString::from(sign.clone());
            push(words, false, theme).id(id).debug_selector(move || sign).flex_none()
        };
        let buttons = can.then(|| {
            let (init, plan) = (root.path.clone(), root.path.clone());
            let says = "Asked first, with all that it gets from elsewhere";
            let init = button("Init…", "review init")
                .tooltip(tip(says, theme))
                .on_click(cx.listener(move |this, _, window, cx| this.init(&init, window, cx)));
            let words = if run.is_some() { "Plan Again…" } else { "Plan…" };
            let says = "Asked first, with all that its code runs and reads";
            let plan = button(words, "review plan")
                .tooltip(tip(says, theme))
                .on_click(cx.listener(move |this, _, window, cx| this.plan(&plan, window, cx)));
            div().flex().flex_none().gap(px(6.0)).child(init).child(plan)
        });
        let sign = format!("review root {}", root.path);
        div()
            .debug_selector(move || sign)
            .flex()
            .items_center()
            .gap(px(8.0))
            .px(px(14.0))
            .py(px(2.0))
            .children(root.badge.map(|it| badge(it, theme)))
            .child(div().flex_none().child(name(&root.path)))
            .child(small(theme).flex_1().min_w_0().truncate().child(root.why.clone()))
            .children(is_new)
            .children(plan)
            .children(buttons)
            .into_any_element()
    }
}

/// How the last plan of a root went, in a few words.
fn plan_words(run: &PlanRun) -> String {
    match run.now() {
        PlanNow::Waiting(_) => "waits for its turn".to_owned(),
        PlanNow::Running(_) => "planning…".to_owned(),
        PlanNow::Planned(shown) => {
            let age = run.began().elapsed().map(ago).unwrap_or_default();
            format!("{} · {age}", shown.plan.counts().bar())
        }
        PlanNow::Failed(_) => "the plan failed".to_owned(),
        PlanNow::Stopped | PlanNow::LetGo => "stopped".to_owned(),
    }
}

impl Render for Section {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // One that touches no root says nothing of Terraform.
        let Some(found) = self.found.clone() else { return div() };
        let theme = self.theme;
        let warn = |words: String| {
            div().px(px(14.0)).py(px(2.0)).text_color(theme.orange_text).child(words)
        };
        let behind = found.head.as_ref().and_then(|it| it.behind.clone());
        let roots = (!self.is_folded).then(|| {
            div()
                .id("review roots")
                .flex()
                .flex_col()
                .max_h(px(HIGHEST))
                .overflow_y_scroll()
                .pb(px(5.0))
                .children(found.roots.iter().map(|it| self.root(it, &found, cx)))
        });
        let says = self.says.clone().map(|it| {
            let sign = it.clone();
            div()
                .debug_selector(move || format!("review says {sign}"))
                .px(px(14.0))
                .pb(px(5.0))
                .text_color(theme.text2)
                .child(it)
        });
        div()
            .debug_selector(|| "review terraform".into())
            .w_full()
            .flex()
            .flex_none()
            .flex_col()
            .border_b_1()
            .border_color(theme.divider)
            .text_size(px(12.0))
            .text_color(theme.text)
            // The keyboard stays with the review.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .child(self.head(&found, cx))
            .children(found.problem.clone().map(warn))
            .children(behind.map(warn))
            .children(roots)
            .children(says)
    }
}
