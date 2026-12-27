//! The commit that last changed the caret's line, over the pane's foot: all that it
//! says, who made it and when, its hash to copy and its page on GitHub. It has the
//! keyboard while it is there, and gives it back to the text.

use gpui::{
    AnyElement, App, ClipboardItem, Context, FocusHandle, Focusable as _, FontWeight, MouseButton,
    Role, ScrollHandle, SharedString, Subscription, Task, Window, div, prelude::*, px, relative,
};
use overterm_git::refs::Remote;

use crate::blame::Commit;
use crate::pane::{EditorEvent, EditorPane};
use crate::picker::raised;

/// All of a commit that is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Told {
    pub author: String,
    /// By the clock of this computer.
    pub when: String,
    pub message: String,
}

impl Told {
    /// What git is asked to print, and how it is read.
    pub const FORMAT: &str = "--format=%an%x00%ad%x00%B";

    pub fn read(printed: &str) -> Option<Self> {
        let mut parts = printed.splitn(3, '\0');
        let mut next = || parts.next().map(|it| it.trim().to_owned());
        Some(Self { author: next()?, when: next()?, message: next()? })
    }
}

/// Where a commit can be looked at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    /// Whose it is, and its address.
    At(SharedString, SharedString),
    /// No branch of a remote has it, as far as was last heard.
    NotPushed,
    /// There is no remote whose pages are known here.
    None,
}

impl Page {
    /// `there` is a remote's branch that has the commit: `origin/main`.
    pub fn of(id: &str, remotes: &[Remote], there: Option<&str>) -> Self {
        let page = |remote: &Remote| {
            let repository = remote.repository()?;
            let host = repository.host;
            // Its own, and what companies have of it.
            let is_github = host == "github.com" || host.starts_with("github.");
            let is_plain = |it: &str| {
                let is_one = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
                !it.is_empty() && it != "." && it != ".." && it.chars().all(is_one)
            };
            let parts: Vec<&str> = repository.path.split('/').collect();
            let is_one = is_github && parts.len() == 2 && parts.iter().all(|it| is_plain(it));
            let name = if host == "github.com" { "GitHub".into() } else { host.clone().into() };
            let address = format!("https://{host}/{}/commit/{id}", repository.path);
            is_one.then(|| Self::At(name, address.into()))
        };
        let Some(there) = there else {
            let is_known = remotes.iter().any(|it| page(it).is_some());
            return if is_known { Self::NotPushed } else { Self::None };
        };
        let has_it =
            |it: &&Remote| there.strip_prefix(&*it.name).is_some_and(|it| it.starts_with('/'));
        remotes.iter().find(has_it).and_then(page).unwrap_or(Self::None)
    }
}

pub(crate) struct Card {
    commit: Commit,
    /// None until git has said it. An error is that it couldn't.
    told: Option<Result<Told, ()>>,
    page: Option<Page>,
    is_copied: bool,
    focus: FocusHandle,
    scroll: ScrollHandle,
    _reading: [Task<()>; 2],
    _left: Subscription,
}

impl EditorPane {
    /// Whether git has told of a commit that last changed the caret's line.
    pub(crate) fn has_commit(&self, cx: &App) -> bool {
        self.commit_here(cx).is_some()
    }

    /// Shows it, or puts it away.
    pub(crate) fn show_commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.card.is_some() {
            return self.close_card(window, cx);
        }
        let Some(commit) = self.commit_here(cx).map(|it| (**it).clone()) else { return };
        let (Some(files), Some(file)) = (self.options.files.clone(), self.file()) else { return };
        let (file, id) = (file.to_owned(), commit.id.clone());
        let told = cx.background_executor().spawn({
            let (files, file, id) = (files.clone(), file.clone(), id.clone());
            async move { files.commit(&file, &id).await }
        });
        let told = cx.spawn(async move |pane, cx| {
            let told = told.await.ok_or(());
            let _ = pane.update(cx, |pane, cx| {
                if let Some(card) = &mut pane.card {
                    card.told = Some(told);
                    cx.notify();
                }
            });
        });
        // In a large repository this takes a while longer.
        let page = cx.background_executor().spawn(async move { files.page(&file, &id).await });
        let page = cx.spawn(async move |pane, cx| {
            let page = page.await;
            let _ = pane.update(cx, |pane, cx| {
                if let Some(card) = &mut pane.card {
                    card.page = Some(page);
                    cx.notify();
                }
            });
        });
        let focus = cx.focus_handle();
        let left = cx.on_focus_out(&focus, window, |pane, _, window, cx| {
            pane.close_card(window, cx);
        });
        window.focus(&focus, cx);
        self.card = Some(Card {
            commit,
            told: None,
            page: None,
            is_copied: false,
            focus,
            scroll: ScrollHandle::new(),
            _reading: [told, page],
            _left: left,
        });
        cx.notify();
    }

    pub(crate) fn close_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.card.take() else { return };
        // Unless it went elsewhere already.
        if card.focus.is_focused(window) {
            window.focus(&self.focus_handle(cx), cx);
        }
        cx.notify();
    }

    pub(crate) fn commit_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let card = self.card.as_ref()?;
        let look = &self.look;
        let Commit { author, summary, .. } = &card.commit;
        // What is known already is shown while git is asked for the rest.
        let (message, about) = match &card.told {
            Some(Ok(told)) => (told.message.clone(), format!("{} · {}", told.author, told.when)),
            _ => (summary.clone(), author.clone()),
        };
        let (title, rest) = message.split_once('\n').unwrap_or((&message, ""));
        let (title, rest) = (title.to_owned(), rest.trim().to_owned());
        let is_unread = matches!(card.told, Some(Err(())));
        let copied = if card.is_copied { "Copied" } else { "Copy Hash" };
        let copy = self
            .button("copy the hash", copied, "Copy the Commit’s Hash")
            .debug_selector(|| "copy the hash".into())
            .on_click(cx.listener(|pane, _, _, cx| {
                if let Some(card) = &mut pane.card {
                    cx.write_to_clipboard(ClipboardItem::new_string(card.commit.id.clone()));
                    card.is_copied = true;
                    cx.notify();
                }
            }));
        let open = match &card.page {
            Some(Page::At(name, address)) => {
                let address = address.clone();
                let open = self
                    .button("open the commit", format!("Open on {name}"), "Open the Commit’s Page")
                    .debug_selector(|| "open the commit".into())
                    .on_click(cx.listener(move |pane, _, window, cx| {
                        cx.emit(EditorEvent::Link(address.clone()));
                        pane.close_card(window, cx);
                    }));
                Some(open.into_any_element())
            }
            Some(Page::NotPushed) => {
                Some(div().text_color(look.dim).child("Not pushed yet").into_any_element())
            }
            Some(Page::None) | None => None,
        };
        let whole = format!("{title}. {about}. {rest}");
        let words = div()
            .id("message")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&card.scroll)
            .child(div().font_weight(FontWeight::SEMIBOLD).child(SharedString::from(title)))
            .when(!rest.is_empty(), |it| it.child(div().pt(px(6.)).child(SharedString::from(rest))))
            .when(is_unread, |it| {
                it.child(div().pt(px(6.)).text_color(look.dim).child("Git couldn’t say the rest"))
            });
        let hash = SharedString::from(card.commit.short().to_owned());
        let foot = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .pt(px(8.))
            .child(div().flex_1().min_w_0().truncate().text_color(look.dim).child(hash))
            .child(copy)
            .children(open);
        let shown = raised(look)
            .id("commit")
            .debug_selector(|| "commit".into())
            .role(Role::Dialog)
            .aria_label(SharedString::from(whole))
            .track_focus(&card.focus)
            .absolute()
            .bottom(px(28.))
            .left(px(12.))
            .w(relative(0.8))
            .max_w(px(560.))
            .max_h(relative(0.6))
            .flex()
            .flex_col()
            .px(px(14.))
            .py(px(12.))
            .text_color(look.text)
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_mouse_down_out(cx.listener(|pane, _, window, cx| {
                pane.close_card(window, cx);
                pane.blamed.card_went = true;
                let this = cx.weak_entity();
                cx.defer(move |cx| {
                    let _ = this.update(cx, |pane, _| pane.blamed.card_went = false);
                });
            }))
            .on_key_down(cx.listener(|pane, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    pane.close_card(window, cx);
                }
            }))
            .child(words)
            .child(
                div().flex_none().pt(px(8.)).text_color(look.dim).child(SharedString::from(about)),
            )
            .child(foot);
        Some(shown.into_any_element())
    }

    #[cfg(test)]
    pub(crate) fn carded(&self) -> Option<(Option<Told>, Option<Page>)> {
        let told = |it: &Card| it.told.clone().and_then(Result::ok);
        self.card.as_ref().map(|it| (told(it), it.page.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_a_commit_can_be_looked_at() {
        let of = |url: &str, there: Option<&str>| {
            Page::of("3f2a9c1e", &[Remote::new("origin", url), Remote::new("a/b", "x")], there)
        };
        let at =
            |name: &str, address: &str| Page::At(name.to_owned().into(), address.to_owned().into());
        let page = at("GitHub", "https://github.com/acme/shop/commit/3f2a9c1e");
        for url in [
            "git@github.com:acme/shop.git",
            "https://bot:made-up@github.com/acme/shop.git",
            "ssh://git@github.com/acme/shop",
        ] {
            assert_eq!(of(url, Some("origin/main")), page, "{url}");
            assert_eq!(of(url, None), Page::NotPushed);
        }
        let own = of("https://github.acme.example/acme/shop", Some("origin/x/y"));
        let address = "https://github.acme.example/acme/shop/commit/3f2a9c1e";
        assert_eq!(own, at("github.acme.example", address));
        // Whose pages nobody here knows, and names that are none.
        for url in [
            "git@gitlab.com:acme/shop.git",
            "/work/shop.git",
            "https://github.com/acme/shop/../../x",
            "https://github.com/acme",
            "https://notgithub.com/acme/shop",
        ] {
            assert_eq!(of(url, Some("origin/main")), Page::None, "{url}");
            assert_eq!(of(url, None), Page::None, "{url}");
        }
        // Another remote has it, whose name begins the same.
        let other = "https://github.com/acme/shop";
        assert_eq!(of(other, Some("origin2/main")), Page::None);
        assert_eq!(of(other, Some("a/b/main")), Page::None);
    }

    #[test]
    fn all_that_it_says() {
        let told =
            Told::read("Ada Byte\u{0}2026-12-27 14:05\u{0}Fix the redirect\n\nTwo\nlines.\n");
        let told = told.unwrap();
        assert_eq!((&*told.author, &*told.when), ("Ada Byte", "2026-12-27 14:05"));
        assert_eq!(told.message, "Fix the redirect\n\nTwo\nlines.");
        assert_eq!(Told::read("fatal: bad object"), None);
    }
}
