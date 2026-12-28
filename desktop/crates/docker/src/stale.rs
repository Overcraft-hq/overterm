//! A compose service built from the checkout whose running image is older than
//! the code it was built from, said on its container's Overview: its image's
//! Created against the commits and uncommitted files under its build folder.
//! Read only for a container on screen, at most once a minute each, git through
//! `overterm-git`; skipped where the source is mounted in or Watch keeps it in
//! step. Memory only.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::{AppContext as _, Context};
use overterm_docker::models::ContainerSummary;
use overterm_docker::stale;
use overterm_platform::process::Cancel;

use crate::page::DockerPage;

/// How long what was found stands before it is read again.
const AGAIN: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct Stale {
    /// By project, service and image: how many changes, and when it was read.
    found: RefCell<HashMap<String, (Instant, i64)>>,
    reading: RefCell<HashSet<String>>,
}

impl DockerPage {
    /// The line for a compose service's container whose image is probably
    /// older than its code; None while that isn't known, or it isn't so.
    pub(crate) fn stale_line(
        &self,
        container: &ContainerSummary,
        cx: &Context<Self>,
    ) -> Option<String> {
        let (project_name, service) = (container.compose_project()?, container.compose_service()?);
        if container.is_one_off() {
            return None;
        }
        let snapshot = &self.hub.read(cx).snapshot;
        let project = snapshot.projects.iter().find(|it| it.name == project_name)?.clone();
        let facts = self.facts_of(&project, cx)?;
        let context = facts.contexts.get(service)?.clone();
        let binds: Vec<String> = container
            .mounts
            .iter()
            .flatten()
            .filter(|it| it.kind.as_deref() == Some("bind"))
            .filter_map(|it| it.source.clone())
            .collect();
        if stale::skipped(&context, facts.watched.iter().any(|it| it == service), &binds) {
            return None;
        }
        let image = container.image_id.clone()?;
        let key = format!("{project_name}/{service}@{image}");
        let known = self.stale.found.borrow().get(&key).copied();
        if known.is_none_or(|(at, _)| at.elapsed() >= AGAIN) {
            self.read_stale(key, PathBuf::from(context), image, cx);
        }
        stale::said(service, known?.1)
    }

    fn read_stale(&self, key: String, context: PathBuf, image: String, cx: &Context<Self>) {
        if !self.stale.reading.borrow_mut().insert(key.clone()) {
            return;
        }
        let hub = self.hub.read(cx);
        let engine = hub.engine();
        let git = hub
            .place()
            .and_then(|it| overterm_git::program::Git::new(&it.processes, &it.environment));
        let read = cx.background_spawn(async move {
            let (Some(engine), Some(git)) = (engine, git) else { return 0 };
            let path = format!("/images/{image}/json");
            let inspect: Option<serde_json::Value> =
                engine.get(&path, &BTreeMap::new(), None).await.ok();
            let created = inspect
                .as_ref()
                .and_then(|it| it["Created"].as_str())
                .and_then(|it| it.parse::<jiff::Timestamp>().ok())
                .map(|it| it.as_second());
            let Some(created) = created else { return 0 };
            let cancel = Cancel::new();
            let run = |folder: &std::path::Path, arguments: &[&str]| {
                git.run(folder, arguments, &cancel).ok().map(|it| it.text)
            };
            stale::read(&context, created, run)
        });
        cx.spawn(async move |this, cx| {
            let found = read.await;
            let _ = this.update(cx, |it, cx| {
                it.stale.reading.borrow_mut().remove(&key);
                it.stale.found.borrow_mut().insert(key, (Instant::now(), found));
                cx.notify();
            });
        })
        .detach();
    }
}
