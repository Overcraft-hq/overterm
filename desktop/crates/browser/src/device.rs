//! Device Mode in the column (Swift's `BrowserDeviceBar` and
//! `BrowserPageContainer`): the page at a device's size, centred and scaled
//! to fit, reading its pixel ratio, saying its Safari's user agent when
//! asked; and profiles — each page in one, its own cookies and storage, the
//! one new pages open in picked by the profile chip.

use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Context, IntoElement, Pixels, SharedString, Window, div, prelude::*,
    px, rgb,
};
use overterm_browser::device::{self, ColorScheme, Mode, PRESETS};
use overterm_browser::profiles::{self, Profile};
use overterm_webview::{Appearance, Emulation, Place};
use overterm_window::{Icon, button};

use crate::column::Column;

/// The profiles there are, from the app's settings.
pub type Profiles = Rc<dyn Fn(&App) -> Vec<Profile>>;

/// Where a device's page lies in its room, and the scale it is drawn at.
pub(crate) fn device_place(mode: &Mode, bounds: Bounds<Pixels>, can_scale: bool) -> (Place, f64) {
    let (vw, vh) = mode.viewport();
    let area = (f64::from(bounds.size.width), f64::from(bounds.size.height));
    let ((x, y, width, height), scale) = device::fit((vw as f64, vh as f64), area, can_scale);
    // AppKit's y is from the bottom; GPUI's from the top.
    let top = area.1 - y - height;
    let place = Place {
        x: f64::from(bounds.origin.x) + x,
        y: f64::from(bounds.origin.y) + top,
        width,
        height,
    };
    (place, scale)
}

/// What the page is told besides its size.
pub(crate) fn emulation(mode: &Mode, scale: f64) -> Emulation {
    Emulation { scale, pixel_ratio: Some(mode.pixel_ratio as f64), print_media: mode.print_media }
}

fn appearance(scheme: ColorScheme) -> Option<Appearance> {
    match scheme {
        ColorScheme::Auto => None,
        ColorScheme::Light => Some(Appearance::Light),
        ColorScheme::Dark => Some(Appearance::Dark),
    }
}

impl Column {
    fn active_device(&self) -> Option<(u64, Option<Mode>)> {
        let page = self.pages()?.active()?;
        Some((page.id, page.device.clone()))
    }

    /// Device Mode on with its defaults, or off.
    pub(crate) fn toggle_device(&mut self, cx: &mut Context<Self>) {
        let Some((id, device)) = self.active_device() else { return };
        let next = if device.is_some() { None } else { Some(Mode::default()) };
        self.set_device(id, next, cx);
    }

    /// Device Mode set, changed or ended (none) for a page: its colour scheme
    /// and user agent here — its frame, scale and ratio are laid with it. The
    /// page loads again only when its user agent changed, so its server hears it.
    pub(crate) fn set_device(&mut self, id: u64, mode: Option<Mode>, cx: &mut Context<Self>) {
        let Some(page) = self.pages_mut().and_then(|it| it.get_mut(id)) else { return };
        page.device = mode.clone();
        if let Some(view) = self.views.get(&id).and_then(|it| it.view.clone()) {
            if mode.is_none() {
                view.emulate(None);
            }
            view.set_appearance(mode.as_ref().and_then(|it| appearance(it.color_scheme)));
            let wishes = (self.wishes)(cx);
            let fallback = device::fallback(wishes.user_agent, &wishes.user_agent_custom);
            let agent = device::effective(fallback.as_deref(), mode.as_ref(), &self.safari);
            if view.set_user_agent(agent.as_deref()) {
                view.reload(false);
            }
        }
        cx.notify();
    }

    fn change_device(&mut self, change: impl FnOnce(&mut Mode), cx: &mut Context<Self>) {
        let Some((id, Some(mut mode))) = self.active_device() else { return };
        change(&mut mode);
        self.set_device(id, Some(mode), cx);
    }

    /// A change to the Device Mode of the page in sight; none when it is off.
    pub(crate) fn press_device(
        &mut self,
        change: impl FnOnce(&mut Mode),
        cx: &mut Context<Self>,
    ) -> Option<()> {
        let (_, Some(_)) = self.active_device()? else { return None };
        self.change_device(change, cx);
        Some(())
    }

    /// The Device Mode of the page in sight.
    #[cfg(test)]
    pub(crate) fn device(&self) -> Option<Mode> {
        self.active_device().and_then(|it| it.1)
    }

    /// Over the page while Device Mode is on: the device, its presets, turn,
    /// the device's user agent, light or dark, and Done.
    pub(crate) fn device_bar(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let (_, Some(mode)) = self.active_device()? else { return None };
        let theme = &self.theme;
        let chip = |id: SharedString, label: SharedString, on: bool| {
            div()
                .id(id)
                .flex_none()
                .px(px(7.0))
                .py(px(2.0))
                .rounded(px(5.0))
                .text_size(px(11.0))
                .when(on, |it| it.bg(theme.tab).border_1().border_color(theme.tab_edge))
                .when(!on, |it| it.text_color(theme.text2))
                .hover(|it| it.bg(theme.row_hovered))
                .child(label)
        };
        let presets = PRESETS.iter().map(|preset| {
            let on = mode.preset_id == preset.id;
            chip(format!("device {}", preset.id).into(), preset.title.into(), on).on_click(
                cx.listener(move |this, _, _, cx| this.change_device(|it| it.choose(preset), cx)),
            )
        });
        let scheme = match mode.color_scheme {
            ColorScheme::Auto => ColorScheme::Dark,
            ColorScheme::Dark => ColorScheme::Light,
            ColorScheme::Light => ColorScheme::Auto,
        };
        let says = self.device_scale.get().and_then(device::scale_text);
        let bar = div()
            .id("device bar")
            .debug_selector(|| "browser device".to_owned())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.0))
            .px(px(8.0))
            .py(px(4.0))
            .overflow_x_scroll()
            .border_b_1()
            .border_color(theme.border)
            .child(div().flex_none().text_size(px(11.0)).mr(px(4.0)).child(mode.title()))
            .children(
                says.map(|it| {
                    div().flex_none().text_size(px(11.0)).text_color(theme.text3).child(it)
                }),
            )
            .children(presets)
            .child(
                chip("device rotate".into(), "Rotate".into(), mode.landscape)
                    .on_click(cx.listener(|this, _, _, cx| this.change_device(Mode::rotate, cx))),
            )
            .child(
                chip("device agent".into(), "Device’s User Agent".into(), mode.device_user_agent)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.change_device(|it| it.device_user_agent = !it.device_user_agent, cx);
                    })),
            )
            .child(
                chip(
                    "device scheme".into(),
                    mode.color_scheme.title().into(),
                    mode.color_scheme != ColorScheme::Auto,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.change_device(|it| it.color_scheme = scheme, cx);
                })),
            )
            .child(chip("device print".into(), "Print Media".into(), mode.print_media).on_click(
                cx.listener(|this, _, _, cx| {
                    this.change_device(|it| it.print_media = !it.print_media, cx)
                }),
            ))
            .child(div().flex_1())
            .child(
                button("device done", Icon::CLOSE, px(20.0), "Device Mode Off", theme)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_device(cx))),
            );
        Some(bar.into_any_element())
    }

    /// The profiles there are now.
    pub(crate) fn profile_list(&self, cx: &App) -> Vec<Profile> {
        self.profiles.as_ref().map_or_else(|| vec![Profile::default_profile()], |it| it(cx))
    }

    /// The profile new pages open in, as known now: Default if it went.
    pub(crate) fn new_page_profile(&self, cx: &App) -> String {
        profiles::resolve(Some(&self.new_page_profile), &self.profile_list(cx))
    }

    /// New pages open in `id`; one opens in it now.
    fn choose_profile(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.new_page_profile = id;
        self.profile_menu = false;
        self.new_page(&crate::keys::NewPage, window, cx);
    }

    /// The page in sight's profile, a press listing the others: only with two or more.
    pub(crate) fn profile_chip(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let list = self.profile_list(cx);
        if !profiles::shows_profiles(&list) {
            return None;
        }
        let theme = &self.theme;
        let id = self.pages().and_then(|it| it.active()).map(|it| it.profile.clone());
        let shown = profiles::profile(Some(id.as_deref().unwrap_or(&self.new_page_profile)), &list);
        let chip = div()
            .id("profile")
            .debug_selector(|| "browser profile".to_owned())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.0))
            .h(px(24.0))
            .px(px(6.0))
            .rounded(px(5.0))
            .hover(|it| it.bg(theme.row_hovered))
            .text_size(px(11.0))
            .child(dot(&shown))
            .child(shown.name.clone())
            .on_click(cx.listener(|this, _, _, cx| {
                this.profile_menu = !this.profile_menu;
                cx.notify();
            }));
        Some(chip.into_any_element())
    }

    /// Under the toolbar while the profile chip is pressed: a new page in each.
    pub(crate) fn profile_strip(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if !self.profile_menu {
            return None;
        }
        let list = self.profile_list(cx);
        let theme = &self.theme;
        let current = self.new_page_profile(cx);
        let rows = list.into_iter().map(|profile| {
            let id = profile.id.clone();
            div()
                .id(SharedString::from(format!("profile {}", profile.id)))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(4.0))
                .px(px(8.0))
                .py(px(2.0))
                .rounded(px(5.0))
                .when(profile.id == current, |it| it.bg(theme.tab))
                .hover(|it| it.bg(theme.row_hovered))
                .text_size(px(11.0))
                .child(dot(&profile))
                .child(format!("New Page in {}", profile.name))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.choose_profile(id.clone(), window, cx)
                }))
        });
        let strip = div()
            .id("profiles")
            .flex()
            .flex_none()
            .gap(px(4.0))
            .px(px(8.0))
            .py(px(4.0))
            .overflow_x_scroll()
            .border_b_1()
            .border_color(theme.border)
            .children(rows);
        Some(strip.into_any_element())
    }
}

fn dot(profile: &Profile) -> impl IntoElement {
    let (r, g, b) = profile.color.rgb();
    let hex = ((r * 255.0).round() as u32) << 16
        | ((g * 255.0).round() as u32) << 8
        | (b * 255.0).round() as u32;
    div().flex_none().size(px(8.0)).rounded_full().bg(rgb(hex))
}
