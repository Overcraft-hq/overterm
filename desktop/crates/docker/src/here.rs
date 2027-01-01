//! What the rest of the app asks of the containers on this computer: which run, with the
//! ports that they publish here, one of them stopped, and the way to it on the page. An
//! engine elsewhere has nothing here, and isn't connected to for this.

use gpui::{App, Context, EntityId, Task, Window};
use overterm_docker::database::address::EngineConnection;
use overterm_docker::engine::ContainerAction;
use overterm_docker::engines::{Gate, Write};
use overterm_docker::models::{ContainerState, ContainerSummary};
use overterm_docker::stats::Usage;

use crate::Docker;
use crate::rows::Name;

/// A container that runs on this computer.
pub struct Here<'a> {
    pub container: &'a ContainerSummary,
    /// Where `compose up` ran, for one of a project.
    pub folder: Option<&'a str>,
    /// While it is read for somebody.
    pub usage: Option<&'a Usage>,
}

impl Docker {
    /// That page wants to know what runs here, and with `reads_use` what it uses; or no
    /// more. Where the engine is on another computer nothing is connected for it.
    pub fn follow_here(
        &mut self,
        page: EntityId,
        is_shown: bool,
        reads_use: bool,
        cx: &mut Context<Self>,
    ) {
        if !is_shown {
            if self.here.remove(&page).is_some() {
                self.show(page, false, cx);
            }
            return;
        }
        if self.here.insert(page, reads_use).is_some() {
            if self.shows(page) {
                self.read_use(page, reads_use);
            }
            return;
        }
        let Some(place) = self.place().cloned() else { return self.shows_here(page, cx) };
        // The files that say which engine it is.
        let wishes = self.wishes();
        let found = cx.background_executor().spawn(async move {
            place.endpoint(&wishes).is_some_and(|it| it.remote_host().is_none())
        });
        cx.spawn(async move |this, cx| {
            if found.await {
                let _ = this.update(cx, |it, cx| it.shows_here(page, cx));
            }
        })
        .detach();
    }

    fn shows_here(&mut self, page: EntityId, cx: &mut Context<Self>) {
        if let Some(reads_use) = self.here.get(&page).copied() {
            self.show(page, true, cx);
            self.read_use(page, reads_use);
        }
    }

    /// The settings lead to another engine: whether it is here is asked again.
    pub(crate) fn follow_again(&mut self, cx: &mut Context<Self>) {
        for (page, reads_use) in std::mem::take(&mut self.here) {
            self.show(page, false, cx);
            self.follow_here(page, true, reads_use, cx);
        }
    }

    /// What runs on this computer, as it was heard last; nothing of an engine elsewhere, nor
    /// of one that isn't reached.
    pub fn running_here(&self) -> impl Iterator<Item = Here<'_>> {
        let snapshot = &self.snapshot;
        let is_here = matches!(snapshot.connection, EngineConnection::Running(_))
            && snapshot.endpoint.as_ref().is_some_and(|it| it.remote_host().is_none());
        let all = snapshot.containers.iter().filter(move |_| is_here);
        all.filter(|it| it.state == ContainerState::Running.name()).map(|container| {
            let project = container.compose_project();
            let folder = snapshot.projects.iter().find(|it| Some(it.name.as_str()) == project);
            Here {
                container,
                folder: folder.and_then(|it| it.working_dir.as_deref()),
                usage: self.usages.get(&container.id),
            }
        })
    }

    fn named_here(&self, name: &str) -> Result<&ContainerSummary, String> {
        let found = self.running_here().find(|it| it.container.name() == name);
        found
            .map(|it| it.container)
            .ok_or_else(|| format!("Container “{name}” doesn’t run any more: nothing was done."))
    }

    /// Why that one isn't stopped from here, else what a question says of an engine that is
    /// production.
    pub fn may_stop_here(&self, name: &str) -> Result<Option<String>, String> {
        self.named_here(name)?;
        let guard = self.guard().ok_or("No engine is reached now.")?;
        match guard.gate(Write::of(ContainerAction::Stop)) {
            Gate::Refused(why) => Err(why),
            _ => Ok(guard.is_production().then(|| guard.question_scope())),
        }
    }

    /// Stops it, once the person was asked.
    pub fn stop_here(&self, name: &str, cx: &App) -> Task<Result<(), String>> {
        let id = match (self.may_stop_here(name), self.named_here(name)) {
            (Err(why), _) | (_, Err(why)) => return Task::ready(Err(why)),
            (Ok(_), Ok(container)) => container.id.clone(),
        };
        let Some(model) = self.model().cloned() else {
            return Task::ready(Err("No engine is reached now.".to_owned()));
        };
        cx.background_executor().spawn(async move {
            model.perform(ContainerAction::Stop, &id).map_err(|error| error.message)
        })
    }
}

/// The page, with that container chosen.
pub fn show_container(name: String, window: &mut Window, cx: &mut App) {
    crate::panel::on_page(window, cx, move |page, window, cx| {
        let containers = &page.hub.read(cx).snapshot.containers;
        let id = containers.iter().find(|it| it.name() == name).map(|it| it.id.clone());
        if let Some(id) = id {
            page.reveal(Name::Container(id), window, cx);
        }
    });
}

/// The page, with that compose project's heading chosen.
pub fn show_project(name: String, window: &mut Window, cx: &mut App) {
    crate::panel::on_page(window, cx, move |page, window, cx| {
        page.reveal(Name::Group(format!("project:{name}")), window, cx);
    });
}
