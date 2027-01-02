//! What is to become otherwise in the checkout that the person bound to a place, handed to an
//! agent there. Overterm writes nothing itself, neither there nor in the cluster, and the
//! agent is told the files' names, not what stands in them.

use std::path::{Path, PathBuf};

use gpui::{
    App, ClickEvent, Context as Cx, Div, SharedString, Stateful, Task, Window, div, prelude::*,
};
use overterm_git::program::Git;
use overterm_kube_detail::health::Finding;
use overterm_kube_gitops::brief::Brief;
use overterm_kube_gitops::git;
use overterm_kube_gitops::manifests::{Limits, Manifests, Named};
use overterm_kube_gitops::suggested::Fix;
use overterm_window::{ChromeTheme, push, tip};

use crate::page::Page;
use crate::rail::ask;

const FIXES: &str = "An agent is told to mend it in the manifests that name it, after you have seen \
                     what it is told. Nothing goes to the cluster. In";

/// What was read of the checkout.
pub struct There<'a> {
    pub place: &'a str,
    pub top: &'a Path,
    pub manifests: &'a Manifests,
    /// The namespace that it goes to.
    pub home: &'a str,
}

/// The button beside a finding. `top`: where it is mended.
pub fn fixes(
    id: &str,
    top: &Path,
    theme: &ChromeTheme,
    does: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let selector = format!("fix {id}");
    let help = format!("{FIXES} {}", overterm_agents::shown::line(&top.to_string_lossy()));
    // There may be one on every line.
    let all = div().id(SharedString::from(&selector)).flex_none();
    let press = push("Fix in Checkout…", false, theme).debug_selector(move || selector);
    all.child(press.tooltip(tip(help, theme)).on_click(does))
}

impl Page {
    /// The checkout that goes to a namespace of the shown context: the front tab's before
    /// another.
    pub fn checkout_of(&self, namespace: &str, cx: &App) -> Option<PathBuf> {
        let looks = self.looks.as_ref()?;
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

    /// Where it would be mended, if a manifest's edit mends it.
    pub fn mended_in(&self, finding: &Finding, cx: &App) -> Option<PathBuf> {
        finding.check.mended_by()?;
        self.checkout_of(finding.about.namespace.as_deref()?, cx)
    }

    pub fn fix_in_checkout(&mut self, finding: &Finding, cx: &mut Cx<Self>) {
        let Some((top, how)) = self.mended_in(finding, cx).zip(finding.check.mended_by()) else {
            return;
        };
        let about = &finding.about;
        let object = Named {
            group: about.group().into(),
            kind: about.kind.clone(),
            namespace: about.namespace.clone(),
            name: about.name.clone(),
        };
        let (code, sentence) = (finding.check.code(), finding.sentence.clone());
        self.mending = Some(self.tell_checkout(top, object, cx, move |object, it| {
            Fix {
                object,
                code,
                sentence: &sentence,
                how,
                place: it.place,
                top: it.top,
                manifests: it.manifests,
                home: it.home,
            }
            .brief()
        }));
    }

    /// Reads what of the checkout names `object`, and what `says` makes of that goes to an
    /// agent, for as long as the task is kept.
    pub fn tell_checkout(
        &mut self,
        top: PathBuf,
        object: Named,
        cx: &mut Cx<Self>,
        says: impl FnOnce(&Named, There) -> Result<Brief, String> + Send + 'static,
    ) -> Task<()> {
        let place = self.agents_place();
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
            says(&object, There { place: &place, top: &top, manifests: &manifests, home: &home })
        });
        self.say("Looking for its manifests…", cx);
        cx.spawn(async move |this, cx| {
            let made = made.await;
            let _ = this.update(cx, |this, cx| match made {
                Ok(brief) => {
                    this.says = None;
                    this.hand_over_in(brief, Some(folder), cx);
                }
                Err(why) => this.say(why, cx),
            });
        })
    }
}
