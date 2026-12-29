//! A finding of the health checks, as a line: of the whole cluster's or of one object's.

use gpui::accesskit::Role;
use gpui::{App, ClickEvent, Div, SharedString, Stateful, Window, div, prelude::*, px};
use overterm_kube_detail::health::{Finding, Severity};
use overterm_window::{ChromeTheme, Icon, button, color, status, tip};

type Opens = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// How bad it is.
pub fn mark(severity: Severity, theme: &ChromeTheme) -> Div {
    let (ink, sign) = match severity {
        Severity::Error => (color(status::FAILED), "▲"),
        Severity::Warning => (theme.orange_text, "●"),
    };
    div().flex_none().w(px(14.0)).text_center().text_size(px(9.0)).text_color(ink).child(sign)
}

/// Its code and what it says; with the object it is about, where a press `opens` that.
/// `fixes`: the button that has it mended. `ignores` asks whether it is to be left out.
pub fn finding(
    id: String,
    it: &Finding,
    opens: Option<Opens>,
    fixes: Option<Stateful<Div>>,
    ignores: Opens,
    theme: &ChromeTheme,
) -> Div {
    let mono = || div().flex_none().font_family(overterm_fonts::TEXT);
    let code = mono().text_size(px(11.0)).text_color(theme.text3).child(it.check.code());
    let object = opens.map(|opens| {
        let place = it.about.namespace.iter().map(|it| format!("{it}/")).collect::<String>();
        let name = SharedString::from(format!("finding {id}"));
        mono()
            .id(name.clone())
            .debug_selector(move || name.to_string())
            .role(Role::Link)
            .max_w(px(300.0))
            .truncate()
            .text_color(theme.accent_text)
            .cursor_pointer()
            .underline()
            .tooltip(tip("Open its detail", theme))
            .on_click(opens)
            .child(format!("{place}{}", it.object()))
    });
    let more = SharedString::from(format!("ignore {id}"));
    let more = button(more.clone(), Icon::MORE, px(18.0), "Ignore this check…", theme)
        .debug_selector(move || more.to_string())
        .on_click(ignores);
    let says = div().flex_1().min_w_0().text_color(theme.text2).child(it.sentence.clone());
    // The baseline of words on several lines is their last one's, which isn't where it begins.
    let line = div().flex().items_start().gap(px(8.0)).text_size(px(12.0)).line_height(px(18.0));
    line.child(mark(it.check.severity(), theme))
        .child(code)
        .children(object)
        .child(says)
        .children(fixes)
        .child(more)
}
