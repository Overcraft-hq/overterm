//! Clean Up… (`c`): what nothing uses, read from the engine and listed in
//! the question before anything goes (`overterm_docker::prune`), then the
//! engine's own prunes, containers first so their images and volumes are
//! unused by the time those go. And New Volume… and New Network… (`n` on
//! their sections): a name asked, checked as it is typed, made through the
//! engine.

use gpui::{App, AppContext as _, Context, SharedString, Window};
use overterm_docker::bytes;
use overterm_docker::engine::Prunable;
use overterm_docker::prune::{Choice, Plan};
use overterm_window::Confirmation;

use crate::page::DockerPage;
use crate::rows::Section;

/// At most this many names a kind, then how many more.
const NAMED: usize = 8;

fn listed(title: &str, names: Vec<String>, size: Option<i64>) -> Vec<SharedString> {
    if names.is_empty() {
        return Vec::new();
    }
    let size = size
        .filter(|it| *it > 0)
        .map(|it| format!(" — {}", bytes::string(it, false)))
        .unwrap_or_default();
    let mut lines = vec![format!("{title} ({}){size}:", names.len()).into()];
    let more = names.len().saturating_sub(NAMED);
    lines.extend(names.into_iter().take(NAMED).map(|it| format!("  {it}").into()));
    if more > 0 {
        lines.push(format!("  … and {more} more").into());
    }
    lines
}

impl DockerPage {
    /// Clean Up…: the engine's lists read now, the plan asked about.
    /// `everything`: tagged images and named volumes too.
    pub(crate) fn clean_up(
        &mut self,
        everything: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(engine) = self.hub.read(cx).engine() else {
            return self.refuse("Docker isn't running.", cx);
        };
        let choice = if everything {
            Choice { all_images: true, volumes: true, named_volumes: true, ..Choice::default() }
        } else {
            Choice::default()
        };
        let read = cx.background_spawn(async move {
            let containers = engine.containers(true).await?;
            let images = engine.images().await?;
            let usage = engine.disk_usage().await?;
            let networks = engine.networks().await?;
            let volumes = usage.volumes.clone().unwrap_or_default();
            let cache = usage.build_cache.clone().unwrap_or_default();
            Ok::<_, overterm_docker::engine::DockerError>(Plan::make(
                choice,
                &containers,
                &images,
                &volumes,
                &networks,
                &cache,
            ))
        });
        cx.spawn_in(window, async move |this, cx| {
            let plan = read.await;
            let _ = this.update_in(cx, |it, window, cx| match plan {
                Ok(plan) => it.ask_clean_up(choice, plan, window, cx),
                Err(error) => it.refuse(format!("Clean Up: {}", error.message), cx),
            });
        })
        .detach();
    }

    fn ask_clean_up(
        &mut self,
        choice: Choice,
        plan: Plan,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if plan.is_empty() {
            return self.refuse("Nothing to clean up: everything is in use.", cx);
        }
        let mut lines: Vec<SharedString> =
            vec!["What nothing uses, as the engine lists it now:".into()];
        lines.extend(listed(
            "Stopped containers",
            plan.containers.iter().map(|it| it.name()).collect(),
            None,
        ));
        let images: Vec<String> = plan
            .images
            .iter()
            .map(|it| {
                it.tags().into_iter().next().unwrap_or_else(|| format!("<none> {}", it.short_id()))
            })
            .collect();
        lines.extend(listed(
            "Unused images",
            images,
            Some(plan.images.iter().map(|it| it.size).sum()),
        ));
        let volume_size =
            plan.volumes.iter().map(|it| it.usage_data.as_ref().map_or(0, |it| it.size)).sum();
        let volumes = plan.volumes.iter().map(|it| it.short_name()).collect();
        lines.extend(listed("Unused volumes — their data is deleted", volumes, Some(volume_size)));
        lines.extend(listed(
            "Unused networks",
            plan.networks.iter().map(|it| it.name.clone()).collect(),
            None,
        ));
        if plan.build_cache > 0 {
            lines.push(
                format!("Build cache not in use — {}", bytes::string(plan.build_cache, false))
                    .into(),
            );
        }
        lines.push(format!("Up to {} freed.", bytes::string(plan.reclaimable(), false)).into());
        if !choice.volumes {
            lines.push("Volumes stay: Clean Up Everything Unused… removes those too.".into());
        }
        let asks = Confirmation {
            title: "Clean Up?".into(),
            scope: self.question_scope(cx),
            is_grave: choice.volumes,
            lines,
            button: "Clean Up".into(),
            is_destructive: true,
            ..Confirmation::default()
        };
        let page = cx.weak_entity();
        let answered = move |yes: bool, _: &mut Window, cx: &mut App| {
            if yes {
                let _ = page.update(cx, |it, cx| it.prune(choice, cx));
            }
        };
        let _ = self.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
    }

    /// The engine's prunes, in the order that frees most.
    fn prune(&mut self, choice: Choice, cx: &mut Context<Self>) {
        let Some(engine) = self.hub.read(cx).engine() else { return };
        self.said = Some("Cleaning up…".into());
        cx.notify();
        let done = cx.background_spawn(async move {
            let (mut freed, mut removed) = (0_i64, 0_usize);
            if choice.containers {
                let report = engine.prune(Prunable::Containers, false).await?;
                removed += report.containers_deleted.map_or(0, |it| it.len());
            }
            if choice.images {
                let report = engine.prune(Prunable::Images, choice.all_images).await?;
                freed += report.space_reclaimed.unwrap_or(0);
                removed += report
                    .images_deleted
                    .map_or(0, |it| it.iter().filter(|it| it.deleted.is_some()).count());
            }
            if choice.volumes {
                let report = engine.prune(Prunable::Volumes, choice.named_volumes).await?;
                freed += report.space_reclaimed.unwrap_or(0);
                removed += report.volumes_deleted.map_or(0, |it| it.len());
            }
            if choice.networks {
                let report = engine.prune(Prunable::Networks, false).await?;
                removed += report.networks_deleted.map_or(0, |it| it.len());
            }
            if choice.build_cache {
                freed +=
                    engine.prune(Prunable::BuildCache, false).await?.space_reclaimed.unwrap_or(0);
            }
            Ok::<_, overterm_docker::engine::DockerError>((removed, freed))
        });
        cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |it, cx| {
                match done {
                    Ok((removed, freed)) => {
                        it.said = Some(format!(
                            "Removed {removed}, freed {}.",
                            bytes::string(freed, false)
                        ));
                    }
                    Err(error) => {
                        it.said = None;
                        it.problem = Some(format!("Clean Up: {}", error.message));
                    }
                }
                if let Some(model) = it.hub.read(cx).model() {
                    model.reload();
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// New Volume… or New Network…, by the section shown.
    pub(crate) fn ask_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let kind = match self.section {
            Section::Volumes => "volume",
            Section::Networks => "network",
            _ => {
                return self.refuse(
                    "n makes a volume or a network: go to Volumes (3) or Networks (4)",
                    cx,
                );
            }
        };
        self.new_sheet(kind, window, cx);
    }

    /// The name typed: made through the engine, its section read again.
    pub(crate) fn make_new(&mut self, kind: &'static str, name: String, cx: &mut Context<Self>) {
        let Some(engine) = self.hub.read(cx).engine() else { return };
        let asked = name.clone();
        let done = cx.background_spawn(async move {
            if kind == "volume" {
                engine.create_volume(&asked).await
            } else {
                engine.create_network(&asked).await
            }
        });
        cx.spawn(async move |this, cx| {
            let done = done.await;
            let _ = this.update(cx, |it, cx| match done {
                Ok(()) => {
                    it.close_sheet(cx);
                    it.refuse(format!("Made the {kind} “{name}”."), cx);
                    if let Some(model) = it.hub.read(cx).model() {
                        model.reload();
                    }
                }
                Err(error) => {
                    if let Some(asked) = &it.asked {
                        asked.sheet.update(cx, |it, cx| {
                            it.problem = Some(format!("New {kind} {name}: {}", error.message));
                            cx.notify();
                        });
                    }
                }
            });
        })
        .detach();
    }

    /// What is taken already, for the sheet.
    pub(crate) fn taken_names(&self, kind: &str, cx: &App) -> Vec<String> {
        let snapshot = &self.hub.read(cx).snapshot;
        if kind == "volume" {
            snapshot.volumes.iter().map(|it| it.name.clone()).collect()
        } else {
            snapshot.networks.iter().map(|it| it.name.clone()).collect()
        }
    }
}
