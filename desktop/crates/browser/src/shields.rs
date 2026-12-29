//! Shields in the column (Swift's `BrowserShields` and `applyShields`):
//! EasyList and EasyPrivacy as WebKit content rule lists — bundled from
//! `Resources/content-rules`, inflated off this thread, compiled once into a
//! store of the support folder (an isolated run's own) by an identifier that
//! carries their pin, looked up after —, laid on each page as
//! `overterm_browser::shields::applies` says. The toolbar's shield turns
//! them off or on again for the page's site (`browser.shieldsOff`).

use std::rc::Rc;

use gpui::{AnyElement, App, AppContext as _, Context, Global, IntoElement, div, prelude::*, px};
use overterm_browser::shields;
use overterm_browser::url::Url;
use overterm_webview::{Rules, Shields};

use crate::column::Column;

/// The lists, raw-deflated as `Scripts/fetch-content-rules.sh` writes them.
const LISTS: [(&str, &[u8]); 3] = [
    ("shields-1", include_bytes!("../../../../Resources/content-rules/shields-1.json.deflate")),
    ("shields-2", include_bytes!("../../../../Resources/content-rules/shields-2.json.deflate")),
    ("shields-3", include_bytes!("../../../../Resources/content-rules/shields-3.json.deflate")),
];
/// Their pin: a new one compiles anew.
const COMMIT: &str = include_str!("../../../../Resources/content-rules/COMMIT");

/// The app's compiled lists: being made, made, or none to be had.
#[derive(Clone, Default)]
enum State {
    #[default]
    Unasked,
    Making,
    Made(Rules),
    None,
}

#[derive(Default)]
struct Compiled(State);

impl Global for Compiled {}

/// The lists' JSON, inflated.
fn inflated() -> Vec<(String, String)> {
    LISTS
        .iter()
        .filter_map(|(name, bytes)| {
            let json = miniz_oxide::inflate::decompress_to_vec(bytes).ok()?;
            Some(((*name).to_owned(), String::from_utf8(json).ok()?))
        })
        .collect()
}

/// What Shields go by, as the settings say now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Wanted {
    pub enabled: bool,
    pub off: Vec<String>,
    pub agent_hosts: Vec<String>,
}

impl Column {
    fn wanted(&self, cx: &App) -> Wanted {
        let wishes = (self.wishes)(cx);
        Wanted { enabled: wishes.shields, off: wishes.shields_off, agent_hosts: wishes.agent_hosts }
    }

    /// The lists, asked for the first time they are wanted; told to every
    /// column once compiled.
    fn rules(&mut self, cx: &mut Context<Self>) -> Option<Rules> {
        let state = cx.try_global::<Compiled>().map(|it| it.0.clone()).unwrap_or_default();
        match state {
            State::Made(rules) => return Some(rules),
            State::Making | State::None => return None,
            State::Unasked => {}
        }
        let folder = self.files.as_ref().map(|it| it.content_rules.clone())?;
        cx.set_global(Compiled(State::Making));
        let lists = cx.background_spawn(async move { inflated() });
        cx.spawn(async move |this, cx| {
            let lists = lists.await;
            let prefix =
                format!("overterm.shields.{}", COMMIT.trim().chars().take(12).collect::<String>());
            // WebKit's store is made and answers on the interface's thread.
            let compiled = cx.update(|_| Rules::compile(&folder, &prefix, lists));
            let rules = compiled.await.ok().flatten();
            cx.update(|cx| cx.set_global(Compiled(rules.map_or(State::None, State::Made))));
            let _ = this.update(cx, |this, cx| this.lay_shields(true, cx));
        })
        .detach();
        None
    }

    /// Shields laid on every page as the settings say now; `again` even
    /// where they say what they said.
    pub(crate) fn lay_shields(&mut self, again: bool, cx: &mut Context<Self>) {
        let wanted = self.wanted(cx);
        if !again && wanted == self.shields_wanted {
            return;
        }
        self.shields_wanted = wanted.clone();
        let rules = if wanted.enabled { self.rules(cx) } else { None };
        let shields = rules.map(|rules| {
            let applies: overterm_webview::Guard = Rc::new(move |address: &str| {
                shields::applies(
                    Url::parse(address).as_ref(),
                    true,
                    &wanted.off,
                    &wanted.agent_hosts,
                )
            });
            Shields { rules, applies }
        });
        for view in self.views.values().filter_map(|it| it.view.as_ref()) {
            view.shields(shields.clone());
        }
        cx.notify();
    }

    /// The page in sight's site turned off, or on again.
    pub(crate) fn toggle_site_shields(&mut self, cx: &mut Context<Self>) {
        let Some(write) = self.writes.clone() else { return };
        let address = self
            .pages()
            .and_then(|it| it.active())
            .map(|it| it.address.clone())
            .unwrap_or_default();
        let Some(site) = shields::site_of(Url::parse(&address).as_ref()) else { return };
        let wanted = self.wanted(cx);
        let off = !overterm_browser::agent_hosts::allows(&site, &wanted.off);
        let list = shields::toggling(&site, &wanted.off, off);
        write("browser.shieldsOff", serde_json::json!(list), cx);
        self.lay_shields(false, cx);
        // The page loads again with the lists as they are now.
        if let Some(view) = self
            .pages()
            .and_then(|it| it.active())
            .and_then(|it| self.views.get(&it.id))
            .and_then(|it| it.view.clone())
        {
            view.reload(false);
        }
    }

    /// Whether Shields are on for the page in sight's site: none where they
    /// have nothing to say (off in Settings, a local server, an agents' host).
    pub(crate) fn shields_here(&self) -> Option<bool> {
        let wanted = &self.shields_wanted;
        if !wanted.enabled {
            return None;
        }
        let url = Url::parse(&self.pages()?.active()?.address);
        let site = shields::site_of(url.as_ref())?;
        let on = shields::applies(url.as_ref(), true, &wanted.off, &wanted.agent_hosts);
        (on || overterm_browser::agent_hosts::allows(&site, &wanted.off)).then_some(on)
    }

    /// The toolbar's shield: on, off for the site, or nothing to say.
    pub(crate) fn shield_button(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let wanted = &self.shields_wanted;
        if !wanted.enabled {
            return None;
        }
        let page = self.pages()?.active()?;
        let url = Url::parse(&page.address);
        let site = shields::site_of(url.as_ref())?;
        let on = shields::applies(url.as_ref(), true, &wanted.off, &wanted.agent_hosts);
        let off_here = overterm_browser::agent_hosts::allows(&site, &wanted.off);
        if !on && !off_here {
            // A local server, or one of the agents' hosts: never shielded.
            return None;
        }
        let theme = &self.theme;
        let says =
            if on { format!("Shields on for {site}") } else { format!("Shields off for {site}") };
        let button = div()
            .id("shields")
            .debug_selector(|| "browser shields".to_owned())
            .flex_none()
            .w(px(24.0))
            .h(px(24.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(5.0))
            .hover(|it| it.bg(theme.row_hovered))
            .text_size(px(12.0))
            .when(!on, |it| it.opacity(0.4))
            .tooltip(overterm_window::tip(says, theme))
            .child("🛡")
            .on_click(cx.listener(|this, _, _, cx| this.toggle_site_shields(cx)));
        Some(button.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_bundled_lists_inflate_to_rules() {
        let lists = super::inflated();
        assert_eq!(lists.len(), 3);
        for (name, json) in lists {
            let rules: serde_json::Value = serde_json::from_str(&json).expect(&name);
            assert!(rules.as_array().is_some_and(|it| !it.is_empty()), "{name}");
        }
        assert_eq!(super::COMMIT.trim().len(), 40);
    }
}
