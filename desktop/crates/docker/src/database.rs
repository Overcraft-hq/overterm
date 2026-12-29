//! A database container's two ways in: its own client, signed in from its env,
//! typed into a tab (`q`), and a connection in the Database page's form,
//! filled in from its image, env and published port (`d`). Both read the
//! container's inspect first: its env says the user and the database, and
//! what Compose built under a name that says no kind.

use std::rc::Rc;

use gpui::{App, AppContext as _, Context, Window};
use overterm_docker::database::guess::{self, Guess};
use overterm_docker::database::{client, refusal::Refusal};
use overterm_docker::models::ContainerDetail;
use overterm_docker::models::{ContainerState, ContainerSummary};
use overterm_window::Workspace;

use crate::page::DockerPage;
use crate::panel::Typed;

/// Opens the Database page's form with what was found filled in, or the saved
/// connection that is the same one. None: the app has no Database page.
pub type OpensDatabase = Rc<dyn Fn(&mut Workspace, Guess, &mut Window, &mut Context<Workspace>)>;

/// Whether the list alone can't say: an image listed by its ID, or one
/// Compose built under a name that says no kind.
fn needs_inspect(container: &ContainerSummary) -> bool {
    container.lists_image_by_id() || client::is_built_unnamed(container, None)
}

/// Whether `q` is offered: its client is known, or its inspect may say.
pub(crate) fn has_client(container: &ContainerSummary) -> Option<String> {
    if let Some(kind) = client::kind_of(container, None, None) {
        return Some(format!("Open {} in a Tab", kind.program()));
    }
    needs_inspect(container).then(|| "Open Its Client in a Tab".to_owned())
}

/// Whether `d` is offered.
pub(crate) fn is_database(container: &ContainerSummary) -> bool {
    guess::kind_of(container, None, None).is_some() || needs_inspect(container)
}

impl DockerPage {
    /// Its inspect, then `then` with it, on the interface's thread.
    fn with_detail(
        &mut self,
        container: ContainerSummary,
        then: impl FnOnce(&mut DockerPage, ContainerDetail, &mut Window, &mut Context<DockerPage>)
        + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(engine) = self.hub.read(cx).engine() else {
            let name = container.name();
            return self.refuse(
                format!(
                    "Docker isn't answering, so {name} can't be read: start it, then open it again."
                ),
                cx,
            );
        };
        let id = container.id.clone();
        let read = cx.background_spawn(async move { engine.container(&id).await });
        cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            let _ = this.update_in(cx, |it, window, cx| {
                let detail = read.map_err(|it| it.message).and_then(|value| {
                    serde_json::from_value::<ContainerDetail>(value).map_err(|it| it.to_string())
                });
                match detail {
                    Ok(detail) => then(it, detail, window, cx),
                    Err(why) => it.refuse(format!("Couldn't read {}: {why}", container.name()), cx),
                }
            });
        })
        .detach();
    }

    /// `q`: `docker exec -it <name> psql …`, typed into a tab for Return.
    pub(crate) fn open_client(
        &mut self,
        container: ContainerSummary,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if container.container_state() != ContainerState::Running {
            let name = container.name();
            return self.refuse(format!("{name} isn't running: its client needs it running"), cx);
        }
        let container_again = container.clone();
        let opened = move |it: &mut DockerPage,
                           detail: ContainerDetail,
                           window: &mut Window,
                           cx: &mut Context<DockerPage>| {
            let reference = detail.config.image.clone();
            let Some(kind) = client::kind_of(&container, reference.as_deref(), Some(&detail))
            else {
                return it.refuse(format!("{} has no client Overterm knows", container.name()), cx);
            };
            let env = client::names(&detail.env());
            let endpoint = it.hub.read(cx).snapshot.endpoint.clone();
            let line = client::command(kind, &container, &env, endpoint.as_ref());
            let folder = container.compose_working_dir().map(std::path::PathBuf::from);
            it.type_line(Typed { line, folder }, window, cx);
        };
        self.with_detail(container_again, opened, window, cx);
    }

    /// `d`: the connection it gives, in the Database page's form; else why
    /// there is none, and what to do about it.
    pub(crate) fn open_in_database(
        &mut self,
        container: ContainerSummary,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.opens_database.is_none() {
            return self.refuse("The Database page is off in Settings ▸ Database.", cx);
        }
        let container_again = container.clone();
        let found = move |it: &mut DockerPage,
                          detail: ContainerDetail,
                          window: &mut Window,
                          cx: &mut Context<DockerPage>| {
            let snapshot = &it.hub.read(cx).snapshot;
            // As it is now: the list's row may be from before it stopped.
            let now = snapshot.containers.iter().find(|it| it.id == container.id);
            let now = now.cloned().unwrap_or_else(|| container.clone());
            let (endpoint, place) = (snapshot.endpoint.clone(), place(it, cx));
            let reference = detail.config.image.clone();
            let found = guess::find(
                &now,
                &detail.env(),
                endpoint.as_ref(),
                reference.as_deref(),
                Some(&detail),
            );
            match found {
                Ok(found) => {
                    let Some(opens) = it.opens_database.clone() else { return };
                    let _ =
                        it.window.update(cx, |workspace, cx| opens(workspace, found, window, cx));
                }
                Err(refusal) => it.say_refusal(&now, &refusal, &detail, &place, cx),
            }
        };
        self.with_detail(container_again, found, window, cx);
    }

    fn say_refusal(
        &mut self,
        container: &ContainerSummary,
        refusal: &Refusal,
        detail: &ContainerDetail,
        place: &str,
        cx: &mut Context<Self>,
    ) {
        let running = container.container_state() == ContainerState::Running;
        let reference = detail.config.image.as_deref();
        let client = running.then(|| client::kind_of(container, reference, Some(detail))).flatten();
        self.problem = Some(refusal.said(container, client, place, true));
        cx.notify();
    }
}

/// The Database panel's Found Here row pressed: the container's inspect,
/// then the connection it gives — else why there is none, in words. What
/// Open in Database (`d`) does, without the page.
pub fn database_of(
    hub: &gpui::Entity<crate::hub::Docker>,
    id: &str,
    cx: &mut App,
) -> gpui::Task<Result<Guess, String>> {
    let docker = hub.read(cx);
    let Some(container) = docker.snapshot.containers.iter().find(|it| it.id == id).cloned() else {
        return gpui::Task::ready(Err("That container is gone from Docker's list.".into()));
    };
    let Some(engine) = docker.engine() else {
        let name = container.name();
        return gpui::Task::ready(Err(format!(
            "Docker isn't answering, so {name} can't be read: start it, then open it again."
        )));
    };
    let endpoint = docker.snapshot.endpoint.clone();
    let place = docker.snapshot.published_host.clone().unwrap_or_else(|| "this Mac".to_owned());
    let wanted = container.id.clone();
    cx.background_spawn(async move {
        let value = engine.container(&wanted).await.map_err(|it| it.message)?;
        let detail = serde_json::from_value::<ContainerDetail>(value)
            .map_err(|it| format!("Couldn't read {}: {it}", container.name()))?;
        let reference = detail.config.image.clone();
        let found = guess::find(
            &container,
            &detail.env(),
            endpoint.as_ref(),
            reference.as_deref(),
            Some(&detail),
        );
        found.map_err(|refusal| {
            let running = container.container_state() == ContainerState::Running;
            let reference = detail.config.image.as_deref();
            let client =
                running.then(|| client::kind_of(&container, reference, Some(&detail))).flatten();
            refusal.said(&container, client, &place, false)
        })
    })
}

/// Where a published port would be: this Mac, or a remote engine's host.
fn place(page: &DockerPage, cx: &App) -> String {
    let host = page.hub.read(cx).snapshot.published_host.clone();
    host.unwrap_or_else(|| "this Mac".to_owned())
}
