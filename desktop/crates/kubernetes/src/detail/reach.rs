//! The Network tab: who may reach a pod, and where it may reach, by the policies.

use gpui::{AnyElement, Context, Div, FontWeight, div, prelude::*, px};
use overterm_kube_detail::reach::{Line, SCOPE};
use overterm_window::push;

use super::view::{alone, bar, wrong};
use crate::page::Page;

impl Page {
    pub(super) fn reach_drawn(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let Some(opened) = self.opened_detail() else { return div().into_any_element() };
        let reach = opened.kept.read(|it| Some(it.reach()?.cloned().map_err(ToOwned::to_owned)));
        let said = reach.as_ref().and_then(|it| Some(it.as_ref().ok()?.said()));
        let count = match &reach {
            Some(Ok(it)) if it.policies == 1 => "1 NetworkPolicy".to_owned(),
            Some(Ok(it)) => format!("{} NetworkPolicies", it.policies),
            _ => String::new(),
        };
        let copy = said.map(|said| {
            push("Copy", false, theme)
                .h(px(20.0))
                .on_click(cx.listener(move |this, _, _, cx| this.copy(said.clone(), cx)))
        });
        let again = push("Refresh", false, theme)
            .h(px(20.0))
            .on_click(cx.listener(|this, _, _, cx| this.read_again(cx)));
        let words = div().flex_1().min_w_0().truncate().child(format!("Reachability  {count}"));
        let bar = bar(theme).child(words).children(copy).child(again);
        // Above all else, for without it the answer would be sure of what it can't know.
        let scope = div().text_size(px(11.0)).text_color(theme.text2).child(SCOPE);
        let line = |it: &Line| -> Div {
            let line = div().min_h(px(8.0)).child(it.words.clone());
            line.when(it.is_head, |it| it.font_weight(FontWeight::SEMIBOLD))
        };
        let body = match &reach {
            None => return self.under(bar, alone("Reading the policies…", theme)),
            Some(Err(why)) => div().child(wrong(why.clone())),
            Some(Ok(it)) => {
                div().flex().flex_col().gap(px(4.0)).children(it.lines.iter().map(line))
            }
        };
        let all = div()
            .id("reach")
            .debug_selector(|| "reach".into())
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&opened.scroll)
            .p(px(12.0))
            .flex()
            .flex_col()
            .gap(px(10.0));
        self.under(bar, all.child(scope).child(body))
    }

    fn under(&self, bar: Div, body: impl IntoElement) -> AnyElement {
        div().size_full().flex().flex_col().child(bar).child(body).into_any_element()
    }
}
