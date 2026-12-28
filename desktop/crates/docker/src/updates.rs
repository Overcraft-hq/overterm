//! Check for Updates on the page: what a row's chip and an image's Registry
//! line say of where its tags stand, and the verbs — Check (`C`), Stop
//! Checking, Pull Update. A pull goes to a terminal tab, where the CLI signs
//! in as it did for the check: the page runs no `docker pull` itself.

use gpui::{App, Context, Window};
use overterm_docker::image_reference::ImageReference;
use overterm_docker::image_updates::UpdateState;
use overterm_docker::models::ImageSummary;

use crate::page::DockerPage;
use crate::panel::Typed;
use crate::rows::{Name, Section};

/// A row's chip: a newer image in its registry, or another one where this
/// one may have been built here.
pub fn badge(
    image: &ImageSummary,
    page: &DockerPage,
    cx: &App,
) -> Option<(&'static str, &'static str)> {
    let updates = &page.hub.read(cx).updates;
    let states: Vec<UpdateState> = image.tags().iter().map(|it| updates.state(it)).collect();
    if states.contains(&UpdateState::Available) {
        return Some((
            "update",
            "Its registry has a newer image under this tag — Pull Update pulls it",
        ));
    }
    states.contains(&UpdateState::Differs).then_some((
        "differs",
        "Its registry has another image under this tag. This one was built here, or pulled before it moved on — Pull Again takes the registry's",
    ))
}

/// `sha256:4c0f…` → `4c0f1a2b3c4d`.
fn short(digest: &str) -> String {
    digest.rsplit(':').next().unwrap_or(digest).chars().take(12).collect()
}

/// Where a tag stands with its registry, with its age; then the digests
/// compared — here, then the registry's.
pub fn registry_line(tag: &str, page: &DockerPage, cx: &App) -> (String, Option<String>) {
    let updates = &page.hub.read(cx).updates;
    let check = updates.check_of(tag);
    let checked =
        check.map(|(_, at)| format!(" — checked {}", crate::scout::ago(*at))).unwrap_or_default();
    let key = ImageReference::parse(tag).and_then(|it| it.key());
    let here: Vec<String> = key
        .and_then(|it| updates.local.get(&it))
        .map(|it| it.iter().map(|it| short(it)).collect())
        .unwrap_or_default();
    let here = here.join(", ");
    let there =
        check.and_then(|it| it.0.remote.as_ref()).map(|it| short(&it.digest)).unwrap_or_default();
    match updates.state(tag) {
        UpdateState::Local if updates.is_built(tag) => {
            ("Its project's files build it: no registry to ask.".into(), None)
        }
        UpdateState::Local => ("Built or tagged here: no registry to ask.".into(), None),
        UpdateState::Unchecked => {
            ("Not checked — Check for Updates asks its registry.".into(), None)
        }
        UpdateState::Checking => ("Checking…".into(), None),
        UpdateState::Current => (format!("Up to date{checked}."), Some(there)),
        UpdateState::Available => (
            format!("Newer in its registry{checked}. Pull Update replaces this one."),
            Some(format!("{here} → {there}")),
        ),
        UpdateState::Differs => (
            format!(
                "Its registry has another image under this name{checked}. This one was built here, or pulled before it moved on — this image store doesn't say which; Pull Again takes the registry's."
            ),
            Some(format!("{here} ≠ {there}")),
        ),
        UpdateState::NotInRegistry(why) => {
            (format!("Not in its registry{checked} — built or tagged here. {why}"), None)
        }
        UpdateState::Failed(why) => (format!("Couldn't check{checked}: {why}"), None),
    }
}

impl DockerPage {
    /// The images the selection holds, or every image when it holds none.
    fn chosen_images(&self, cx: &App) -> Vec<ImageSummary> {
        let images = &self.hub.read(cx).snapshot.images;
        let chosen: Vec<ImageSummary> = overterm_resource_list::chosen_names(self)
            .iter()
            .filter_map(|name| match name {
                Name::Image(id) => images.iter().find(|it| it.id == *id).cloned(),
                _ => None,
            })
            .collect();
        if chosen.is_empty() { images.clone() } else { chosen }
    }

    /// `C`: the selected images' tags (all if none) asked of their registries.
    pub(crate) fn check_updates_key(&mut self, cx: &mut Context<Self>) {
        if self.section != Section::Images {
            return self.refuse("C checks images: go to Images (2)", cx);
        }
        if self.hub.read(cx).is_checking() {
            return self.refuse("A check is running — Stop Checking for Updates stops it", cx);
        }
        let images = self.chosen_images(cx);
        self.check_images(&images, cx);
    }

    pub(crate) fn check_images(&mut self, images: &[ImageSummary], cx: &mut Context<Self>) {
        let references: Vec<String> = images.iter().flat_map(ImageSummary::tags).collect();
        self.hub.update(cx, |it, cx| it.check_updates(references, cx));
    }

    /// Pull Update: each tag whose registry names another image now, once,
    /// in a terminal tab.
    pub(crate) fn pull_updates(
        &mut self,
        images: &[ImageSummary],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hub = self.hub.read(cx);
        let mut seen = std::collections::BTreeSet::new();
        let tags: Vec<String> = images
            .iter()
            .flat_map(ImageSummary::tags)
            .filter(|tag| hub.updates.state(tag) == UpdateState::Available)
            .filter(|tag| {
                ImageReference::parse(tag).and_then(|it| it.key()).is_some_and(|it| seen.insert(it))
            })
            .collect();
        if tags.is_empty() {
            return;
        }
        let line = overterm_docker::commands::pull(&tags, hub.snapshot.endpoint.as_ref());
        self.type_line(Typed { line, folder: None }, window, cx);
    }

    /// Pull Again: the tag as its registry names it now, in a terminal tab.
    pub(crate) fn pull_again(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let endpoint = self.hub.read(cx).snapshot.endpoint.clone();
        let line = overterm_docker::commands::pull(&[name.to_owned()], endpoint.as_ref());
        self.type_line(Typed { line, folder: None }, window, cx);
    }
}
