//! What Sizing suggests, handed to an agent that writes it into the checkout that the person
//! bound to this place. Overterm writes nothing itself, neither there nor in the cluster.

use std::path::{Path, PathBuf};

use gpui::{App, Context as Cx};
use overterm_git::program::Git;
use overterm_kube_gitops::git;
use overterm_kube_gitops::manifests::{Limits, Manifests, Named};
use overterm_kube_gitops::suggested::Suggested;

use crate::page::Page;
use crate::rail::ask;

impl Page {
    /// The checkout that goes to where the open object is: the front tab's before another.
    pub(super) fn checkout_of_shown(&self, cx: &App) -> Option<PathBuf> {
        let looks = self.looks.as_ref()?;
        let namespace = self.opened_detail()?.place.namespace.as_deref()?;
        let clusters = self.clusters.read(cx);
        let front = self.window.upgrade().and_then(|it| {
            let window = it.read(cx);
            window.folder_of(window.front_terminal()?).map(Path::to_owned)
        });
        let bindings = &clusters.bindings;
        let bound = bindings
            .on(&looks.context.name)
            .filter(|top| bindings.of(top).is_some_and(|binding| binding.namespace == namespace));
        let bound: Vec<&Path> = bound.map(Path::new).collect();
        let is_front = |top: &&&Path| front.as_ref().is_some_and(|it| it.starts_with(top));
        bound.iter().find(is_front).or(bound.first()).map(|it| (*it).to_owned())
    }

    /// Reads which files name the workload, and tells an agent of them in the window's sheet.
    pub(super) fn write_to_checkout(&mut self, values: String, reasons: String, cx: &mut Cx<Self>) {
        let Some(top) = self.checkout_of_shown(cx) else { return };
        let place = self.agents_place();
        let Some(opened) = self.opened_detail() else { return };
        let of = &opened.place;
        let object = Named {
            group: of.kind.group.clone(),
            kind: of.title.clone(),
            namespace: of.namespace.clone(),
            name: of.name.clone(),
        };
        let clusters = self.clusters.read(cx);
        let (platform, processes) = (clusters.platform().clone(), clusters.processes.clone());
        let folder = top.clone();
        let made = cx.background_executor().spawn(async move {
            let git = processes.and_then(|it| Git::new(&it, &platform.environment()));
            let git = git.ok_or("git isn't installed.")?;
            let listed = ask(&git, &top, git::manifests())
                .map_err(|why| format!("The checkout's files couldn't be listed: {why}"))?;
            let manifests = Manifests::read(&top, git::files(&listed), Limits::default());
            // It is bound to this very namespace.
            let home = object.namespace.clone().unwrap_or_default();
            let suggested = Suggested {
                object: &object,
                values: &values,
                reasons: &reasons,
                place: &place,
                top: &top,
                manifests: &manifests,
                home: &home,
            };
            suggested.brief()
        });
        self.say("Looking for its manifests…", cx);
        let hands = cx.spawn(async move |this, cx| {
            let made = made.await;
            let _ = this.update(cx, |this, cx| match made {
                Ok(brief) => {
                    this.says = None;
                    this.hand_over_in(brief, Some(folder), cx);
                }
                Err(why) => this.say(why, cx),
            });
        });
        // Another object's, or a card that is closed, wants none of it.
        if let Some(sizing) = self.charts_mut().and_then(|it| it.sizing.as_mut()) {
            sizing.writes = Some(hands);
        }
    }
}
