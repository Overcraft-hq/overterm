//! Ask Why (`a`): a container that went wrong handed to an agent — what it
//! is and how it ended, its last log lines, its compose service — read once,
//! when asked, every word scrubbed of its env's secrets
//! (`overterm_docker::briefing`). The window's Ask an Agent sheet says where
//! it goes and shows what is sent; nothing is typed from here.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{AppContext as _, Context, Window};
use overterm_agents::brief::{Brief, Part};
use overterm_docker::briefing::{self, Known, Question};
use overterm_docker::compose::ComposeProject;
use overterm_docker::models::ContainerSummary;
use overterm_platform::process::Cancel;

use crate::page::DockerPage;

fn capitalized(title: &str) -> String {
    let mut letters = title.chars();
    letters.next().map(|it| it.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

impl DockerPage {
    /// Its brief read, then the window's Ask an Agent sheet over it.
    pub(crate) fn ask_why(
        &mut self,
        container: ContainerSummary,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hub = self.hub.read(cx);
        let Some(engine) = hub.engine() else {
            return self.refuse("Docker isn't answering, so its secrets can't be taken out.", cx);
        };
        let snapshot = hub.snapshot.clone();
        let cli = hub.cli().ok();
        let home = hub.home().map_or_else(std::env::temp_dir, Path::to_path_buf);
        let ours: Vec<String> = hub
            .ports
            .as_ref()
            .map(|store| {
                snapshot
                    .projects
                    .iter()
                    .flat_map(|it| it.config_files.clone())
                    .filter(|it| store.is_ours(it))
                    .collect()
            })
            .unwrap_or_default();
        self.said = Some(format!("Reading what {} said…", container.name()));
        cx.notify();
        let read = cx.background_spawn(async move {
            // The project's model as Compose reads its files, `${VAR}` as
            // written and env files unread; none when its files aren't here.
            let compose_config = |project: &ComposeProject| -> Option<Vec<u8>> {
                let cli = cli.as_ref()?;
                let files: Vec<&String> =
                    project.config_files.iter().filter(|it| !ours.contains(it)).collect();
                if files.is_empty() || !files.iter().all(|it| Path::new(it).is_file()) {
                    return None;
                }
                let mut words = vec!["compose".to_owned()];
                if let Some(folder) =
                    project.working_dir.as_ref().filter(|it| Path::new(it).is_dir())
                {
                    words.extend(["--project-directory".to_owned(), folder.clone()]);
                }
                words.extend(["-p".to_owned(), project.name.clone()]);
                for file in files {
                    words.extend(["-f".to_owned(), file.clone()]);
                }
                words.extend(["config", "--no-interpolate", "--format", "json"].map(str::to_owned));
                let output = cli
                    .compose_config(&words, Some(&home), Duration::from_secs(5), &Cancel::new())
                    .ok()?;
                let start = output.find('{')?;
                Some(output.as_bytes()[start..].to_vec())
            };
            let runtime = snapshot.runtime.name().to_owned();
            let known = Known {
                engine: &engine,
                containers: &snapshot.containers,
                projects: &snapshot.projects,
                published_host: snapshot.published_host.as_deref(),
                runtime: &runtime,
                memory_total: snapshot.info.as_ref().and_then(|it| it.mem_total),
                compose_config: &compose_config,
                cancel: &overterm_net::Cancel::new(),
            };
            futures::executor::block_on(briefing::brief(&Question::Failure(container), &known))
        });
        cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            let _ = this.update_in(cx, |it, window, cx| {
                it.said = None;
                match read {
                    Ok(told) => {
                        let brief = Brief {
                            subject: told.subject.unwrap_or_default(),
                            text: told.text,
                            parts: told
                                .parts
                                .into_iter()
                                .map(|it| Part::new(capitalized(&it.title), it.text))
                                .collect(),
                            question: told.message,
                            is_made: true,
                            folder: told.folder.map(PathBuf::from),
                            ..Brief::default()
                        };
                        let _ = it.window.update(cx, |it, cx| it.ask_agent(brief, window, cx));
                    }
                    Err(error) => it.problem = Some(format!("Ask Why: {}", error.message)),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
