//! A font setting's row (Swift's `SettingFontField`, SET-U10): typed in its
//! line, the installed fixed-pitch families listed under it and searched as
//! it is typed, a press on one taking it. What is typed is taken only as an
//! installed family spells itself; another is refused in words.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{Context, Div, Entity, SharedString, div, prelude::*, px};
use overterm_field::Field;
use overterm_settings::fonts;
use overterm_settings::schema::{Kind, Source, Spec};
use overterm_settings::value::Value;
use overterm_typefaces::Families;

use crate::page::{SettingsPage, named};

/// So many families are listed at once; the rest are typed for.
pub(crate) const SHOWN: usize = 8;

/// The machine, as the refusal names it.
const COMPUTER: &str = if cfg!(target_os = "macos") { "Mac" } else { "computer" };

/// The families, read once the first font row is typed in.
#[derive(Default)]
pub(crate) enum Fonts {
    #[default]
    Unread,
    Reading(#[allow(dead_code, reason = "held so the read goes on")] gpui::Task<()>),
    Read(Rc<Families>),
}

pub(crate) fn is_font(spec: &Spec) -> bool {
    matches!(spec.kind, Kind::DynamicChoice(Source::MonospacedFonts))
}

impl SettingsPage {
    /// The families read beside the interface, the first time they are wanted.
    pub(crate) fn read_fonts(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.fonts, Fonts::Unread) {
            return;
        }
        let read = self.hands.fonts(cx);
        self.fonts = Fonts::Reading(cx.spawn(async move |this, cx| {
            let families = read.await;
            let _ = this.update(cx, |this, cx| {
                this.fonts = Fonts::Read(Rc::new(families));
                cx.notify();
            });
        }));
    }

    /// What was typed for a font row, as the setting takes it: empty its
    /// default, else the family as installed, or why not.
    pub(crate) fn read_font(&self, text: &str) -> Result<Option<Value>, String> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(None);
        }
        let Fonts::Read(families) = &self.fonts else {
            return Err("The installed fonts are still being read: a moment.".to_owned());
        };
        let family = fonts::family(text, &families.all, COMPUTER)?;
        Ok(Some(Value::String(family.to_owned())))
    }

    /// The families that match what is typed, at most [`SHOWN`], and how many
    /// more there are; None while they are read.
    pub(crate) fn fonts_matching(&self, typed: &str) -> Option<(Vec<String>, usize)> {
        let Fonts::Read(families) = &self.fonts else { return None };
        let found = fonts::matching(&families.monospaced, typed);
        let more = found.len().saturating_sub(SHOWN);
        Some((found.into_iter().take(SHOWN).map(str::to_owned).collect(), more))
    }

    /// A family pressed in the list: taken.
    pub(crate) fn pick_font(
        &mut self,
        key: &'static str,
        family: &str,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        self.hands.set(key, Some(Value::String(family.to_owned())), cx);
        self.end_edit(window, cx);
    }

    /// The list under a font row's line.
    pub(crate) fn font_list(
        &self,
        key: &'static str,
        field: &Entity<Field>,
        cx: &Context<Self>,
    ) -> Div {
        let theme = self.theme;
        let typed = field.read(cx).text().to_owned();
        let Some((shown, more)) = self.fonts_matching(&typed) else {
            return div().child(self.small("Reading the installed fonts…"));
        };
        if shown.is_empty() {
            return div().child(self.small(format!("No fixed-pitch font has “{}”", typed.trim())));
        }
        let rows = shown.into_iter().map(|family| {
            let words = SharedString::from(family.clone());
            div()
                .id(named("font", &format!("{key}={family}")))
                .role(Role::ListBoxOption)
                .aria_label(words.clone())
                .px(px(8.0))
                .py(px(3.0))
                .rounded(px(4.0))
                .truncate()
                .hover(move |it| it.bg(theme.row_hovered))
                .child(words)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.pick_font(key, &family, window, cx);
                }))
        });
        let more = (more > 0).then(|| self.small(format!("{more} more: type to narrow")));
        let list = div()
            .id(named("fonts", key))
            .role(Role::ListBox)
            .aria_label("Fixed-pitch fonts")
            .flex()
            .flex_col()
            .p(px(4.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(theme.border)
            .bg(theme.menu)
            .children(rows)
            .children(more);
        div().child(list)
    }
}
