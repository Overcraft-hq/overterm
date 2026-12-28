//! A terminal whose plain `kubectl` goes to one context ([`pin`]), whatever the person's
//! current one is. What is typed there is theirs: nothing here reaches into it.

use gpui::{Context as Cx, Window};
use overterm_kube::Context;
use overterm_kube::pin::{self, Pin};
use overterm_window::{Confirmation, Corner};

use crate::page::Page;
use crate::panel::Typed;

impl Page {
    /// Opens one in `context`; where that is marked as production, once the person said yes.
    pub fn ask_for_terminal(&mut self, context: &str, window: &mut Window, cx: &mut Cx<Self>) {
        let Some(found) = self.clusters.read(cx).contexts.get(context).cloned() else {
            return self.not_opened(format!("There is no context “{context}”."), window, cx);
        };
        // Where one looks at one namespace of it, that is the one that is meant.
        let shown = self.looks.as_ref().filter(|it| it.context.name == context);
        let alone = shown.and_then(|it| {
            let mut names = it.scope.names();
            names.next().filter(|_| names.next().is_none()).map(ToOwned::to_owned)
        });
        let namespace = alone.or_else(|| found.opens_in().map(ToOwned::to_owned));
        if !found.is_production() {
            return self.open_terminal(found, namespace, window, cx);
        }
        let place = namespace.as_ref().map(|it| format!(", namespace {it}")).unwrap_or_default();
        let goes = format!(
            "A plain kubectl, helm or k9s in the new tab goes to {context}{place} — with your own \
             credentials and rights. Nothing Overterm checks reaches into a terminal."
        );
        let asks = Confirmation {
            title: "Open a terminal pinned to production?".into(),
            scope: Some(found.title().to_owned().into()),
            is_grave: true,
            lines: vec![goes.into(), "Your current context stays as it is.".into()],
            button: format!("Open Terminal in {}", found.title()).into(),
            ..Confirmation::default()
        };
        let page = cx.weak_entity();
        let answered = move |yes: bool, window: &mut Window, cx: &mut gpui::App| {
            if yes {
                let _ = page.update(cx, |it, cx| it.open_terminal(found, namespace, window, cx));
            }
        };
        let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
    }

    /// `asked`: the context as it was when the person wanted it. Another that has its name by
    /// now isn't what they said yes to.
    fn open_terminal(
        &mut self,
        asked: Context,
        namespace: Option<String>,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        let read = self.clusters.update(cx, |it, cx| it.read_now(cx));
        let clusters = self.clusters.clone();
        let platform = clusters.read(cx).platform().clone();
        let written = cx.spawn(async move |_, cx| {
            if !read.await {
                return Err("A kubeconfig is being written just now. Try it again.".into());
            }
            let context = clusters.read_with(cx, |it, _| it.contexts.as_asked(&asked).cloned());
            let context = context.ok_or_else(|| {
                format!("{} Or it is marked as another. Pick it again.", asked.moved())
            })?;
            let written = cx
                .background_executor()
                .spawn(async move { pin::write(&platform, &context, namespace.as_deref()) });
            let not = |why: String| format!("Its kubeconfig wasn’t written: {why}");
            let Pin { kubeconfig, folder } = written.await.map_err(|it| not(it.to_string()))?;
            let value = kubeconfig.into_string();
            let value = value.map_err(|_| not("a kubeconfig's path isn't a text".into()))?;
            Ok::<_, String>(Typed::Kubeconfig { value, folder })
        });
        let (types, workspace) = (self.types.clone(), self.window.clone());
        cx.spawn_in(window, async move |this, cx| {
            let written = written.await;
            let _ = this.update_in(cx, |this, window, cx| match written {
                // The tab that comes puts the page away: not while it is at work.
                Ok(typed) => window.defer(cx, move |window, cx| {
                    let _ = workspace.update(cx, |it, cx| types(it, typed, window, cx));
                }),
                Err(why) => this.not_opened(why, window, cx),
            });
        })
        .detach();
    }

    /// The page may not be on screen.
    fn not_opened(&self, words: String, window: &mut Window, cx: &mut Cx<Self>) {
        let corner = Corner { title: "Terminal".into(), words: words.into(), open: None };
        let _ = self.window.clone().update(cx, |it, cx| {
            it.show_corner(corner, |_, _, _| (), window, cx);
        });
    }
}
