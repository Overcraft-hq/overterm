//! The text that is being edited, in the window's place at the right: beside a terminal, with
//! the page away. It is the page's own, and there is one: the page shows where it is as long
//! as it stands here.

use gpui::accesskit::Role;
use gpui::{
    AnyView, App, Context as Cx, Entity, FocusHandle, Focusable as _, FontWeight, Render,
    Subscription, WeakEntity, Window, div, prelude::*, px,
};
use overterm_kube_detail::tab::Tab;
use overterm_window::{About, ChromeTheme, Front, Icon, Panel, Stands, Workspace, button, push};

use crate::page::Page;
use crate::panel::Kubernetes;
use crate::switcher::on_page;

pub static KUBERNETES_TEXT: About = About {
    id: "kubernetes-yaml",
    name: "Kubernetes YAML",
    icon: Icon::LIST,
    key: None,
    stands: Stands::Right,
    commands: &[],
};

const CLOSE: &str = "Close: what was typed stays on the page";
const NONE: &str = "Edit an object's YAML, and it may stand here beside a terminal.";

impl Page {
    /// Whether the text that is edited stands apart, and is followed for that.
    pub fn is_text_apart(&self) -> bool {
        self.has_text_apart && self.edit_here().is_some()
    }

    /// One that is to be made is written on the page alone.
    fn has_object_edited(&self) -> bool {
        self.edit.as_ref().is_some_and(|it| !it.is_new())
    }

    fn set_text_apart(&mut self, is_apart: bool, cx: &mut Cx<Self>) {
        if self.has_text_apart == is_apart {
            return;
        }
        let was_looked_at = self.is_looked_at();
        self.has_text_apart = is_apart;
        self.lent_another(was_looked_at, cx);
        cx.notify();
    }

    /// Puts it at the right of the window, or takes it back.
    pub(super) fn turn_text(&mut self, is_apart: bool, cx: &mut Cx<Self>) {
        self.set_text_apart(is_apart, cx);
        let (own, workspace) = (self.own, self.window.clone());
        cx.defer(move |cx| {
            let _ = own.update(cx, |_, window, cx| {
                let _ = workspace.update(cx, |it, cx| match is_apart {
                    true => it.show_aside(KUBERNETES_TEXT.id, window, cx),
                    false => it.close_aside(KUBERNETES_TEXT.id, window, cx),
                });
            });
        });
    }

    /// What the page has where the text would be.
    pub fn text_is_apart(&self, cx: &mut Cx<Self>) -> gpui::AnyElement {
        let theme = &self.theme;
        let here = push("Edit It Here", false, theme)
            .debug_selector(|| "edit it here".into())
            .on_click(cx.listener(|it, _, _, cx| it.turn_text(false, cx)));
        let none = div().size_full().flex().flex_col().items_center().justify_center();
        let words = div().text_color(theme.text3).child("Its text stands at the right.");
        none.gap(px(8.0)).child(words).child(here).into_any_element()
    }
}

pub struct TextApart {
    page: Entity<Page>,
    window: WeakEntity<Workspace>,
    theme: ChromeTheme,
    focus: FocusHandle,
    is_shown: bool,
    _hears: Subscription,
}

impl TextApart {
    fn close(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        let workspace = self.window.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.close_aside(KUBERNETES_TEXT.id, window, cx));
        });
    }

    fn show_page(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        on_page(window, cx, |page, _, cx| {
            page.turn_text(false, cx);
            page.show_tab(Tab::Yaml, cx);
        });
    }
}

impl Render for TextApart {
    fn render(&mut self, _: &mut Window, cx: &mut Cx<Self>) -> impl IntoElement {
        let theme = self.theme;
        let whole = div()
            .id("kubernetes yaml")
            .role(Role::Group)
            .aria_label("Kubernetes YAML")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.term)
            .text_color(theme.text)
            .text_size(px(12.0));
        let drawn = self.page.update(cx, |page, cx| {
            let edit = page.edit_here().filter(|_| page.is_text_apart())?;
            let of = &edit.place;
            let namespace = of.namespace.as_ref().map(|it| format!("{it}/")).unwrap_or_default();
            let title = format!("{} {namespace}{}", of.title, of.name);
            let (whose, says) = (edit.context.title().to_owned(), page.says.clone());
            Some((title, whose, edit.context.is_as_production(), says, page.edit_drawn(edit, cx)))
        });
        let Some((title, whose, is_production, says, body)) = drawn else {
            let none = div().size_full().flex().items_center().justify_center().p(px(24.0));
            return whole.child(none.text_color(theme.text3).child(NONE));
        };
        let whose = div().flex_1().min_w_0().truncate().child(whose);
        let ink = if is_production { theme.orange_text } else { theme.text3 };
        let head = div()
            .flex_none()
            .h(px(34.0))
            .px(px(12.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .border_b_1()
            .border_color(theme.border)
            .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(title))
            .child(whose.text_color(ink))
            .child(
                push("Show in Kubernetes", false, &theme)
                    .h(px(22.0))
                    .debug_selector(|| "text in kubernetes".into())
                    .on_click(cx.listener(|this, _, window, cx| this.show_page(window, cx))),
            )
            .child(
                button("close the text", Icon::CLOSE, px(22.0), CLOSE, &theme)
                    .debug_selector(|| "close the text".into())
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
            );
        // The page's own line isn't there to say it.
        let says = says
            .map(|it| div().flex_none().px(px(12.0)).py(px(6.0)).text_color(theme.text2).child(it));
        whole.child(head).children(says).child(div().flex_1().min_h_0().child(body))
    }
}

/// The place as a window has it.
pub struct KubernetesText(pub(crate) Entity<TextApart>);

impl KubernetesText {
    pub fn new(page: &Kubernetes, window: &mut Window, cx: &mut Cx<Workspace>) -> Self {
        let page = page.0.clone();
        Self(cx.new(|cx| {
            let it = page.read(cx);
            let (own, theme) = (it.window.clone(), it.theme);
            let _hears = cx.observe_in(&page, window, |this: &mut TextApart, page, window, cx| {
                cx.notify();
                // Nothing is edited any more: the place is given back.
                if this.is_shown && !page.read(cx).has_object_edited() {
                    this.close(window, cx);
                }
            });
            let focus = cx.focus_handle();
            TextApart { page, window: own, theme, focus, is_shown: false, _hears }
        }))
    }
}

impl Panel for KubernetesText {
    fn about(&self) -> &'static About {
        &KUBERNETES_TEXT
    }

    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        let it = self.0.read(cx);
        let page = it.page.read(cx);
        let edit = page.edit_here().filter(|_| page.is_text_apart());
        edit.map_or_else(|| it.focus.clone(), |edit| edit.pane.focus_handle(cx))
    }

    fn set_shown(&self, shown: bool, _: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| {
            it.is_shown = shown;
            it.page
                .update(cx, |page, cx| page.set_text_apart(shown && page.has_object_edited(), cx));
            cx.notify();
        });
    }

    /// It is about a cluster, whatever tab is in front.
    fn look_at(&self, _: &Front, _: &mut Window, _: &mut App) {}

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| {
            it.theme = *theme;
            cx.notify();
        });
    }

    /// There is a text in it, or nothing to press for.
    fn is_offered(&self, cx: &App) -> bool {
        self.0.read(cx).page.read(cx).has_object_edited()
    }
}
