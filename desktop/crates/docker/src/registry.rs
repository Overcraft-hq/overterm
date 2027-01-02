//! What the app's Docker asks the `docker` CLI, only when the person asks:
//! Docker Scout's scan of an image (`docker scout cves`), and whether each
//! tag's registry names another image now (`docker buildx imagetools
//! inspect`). Both through the person's own CLI, so its plugins and
//! credential helpers sign in and Overterm sees no password; both kept in
//! memory for the app's run, every window showing the same.
//!
//! - **Nothing runs because something shows.** A scan sends the image's
//!   packages to Docker's service; a registry counts each answer as a pull.
//! - **An isolated run reaches no real `docker`**: only
//!   `OVERTERM_DOCKER_CLI`'s, a scenario's stand-in; a test's own through
//!   [`Docker::use_cli`].

use std::path::{Path, PathBuf};
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{AppContext as _, Context};
use jiff::Timestamp;
use overterm_docker::cli::{self, Cli};
use overterm_docker::image_updates::{self, Answer, Outcome};
use overterm_docker::models::ImageSummary;
use overterm_docker::scout::Failure;
use overterm_platform::process::{Cancel, Processes};

use crate::hub::Docker;

/// How long a scan may take: a big image's first can take minutes.
pub const SCAN_TIMEOUT: Duration = Duration::from_secs(600);
/// Registries asked at once: Docker Hub counts each.
const PARALLEL: usize = 4;

impl Docker {
    /// A test's `docker`, in place of any the computer has.
    pub fn use_cli(&mut self, program: PathBuf, processes: Processes) {
        self.stand_in = Some((program, processes));
    }

    /// The `docker` to ask, told to reach the engine the page does; why not
    /// when there is none that may be run.
    pub fn cli(&self) -> Result<Cli, Failure> {
        let endpoint = self.snapshot.endpoint.as_ref();
        if let Some((program, processes)) = &self.stand_in {
            let environment = self
                .place()
                .map(|it| it.environment.clone())
                .unwrap_or_else(overterm_platform::process::Environment::empty);
            let home = self.home().map_or_else(std::env::temp_dir, Path::to_path_buf);
            return Ok(Cli::new(processes, program, endpoint, &environment, home));
        }
        let Some(place) = self.place() else { return Err(Failure::Isolated) };
        let said = |name: &str| {
            let value = place.environment.get(name)?.to_str()?.trim().to_owned();
            (!value.is_empty()).then_some(value)
        };
        let program = if place.is_isolated {
            PathBuf::from(said("OVERTERM_DOCKER_CLI").ok_or(Failure::Isolated)?)
        } else {
            let path = said("PATH");
            cli::locate("docker", &place.home, path.as_deref(), cli::is_executable)
                .ok_or(Failure::NoDocker)?
        };
        let (processes, environment) = (&place.processes, &place.environment);
        Ok(Cli::new(processes, program, endpoint, environment, place.home.clone()))
    }

    /// Whether `docker scout` is there: a stand-in has whatever it is asked.
    pub fn has_scout(&self) -> bool {
        if self.stand_in.is_some() {
            return true;
        }
        let Some(place) = self.place() else { return false };
        if place.is_isolated {
            return self.cli().is_ok();
        }
        let config = place.environment.get("DOCKER_CONFIG").and_then(|it| it.to_str());
        let config = config.map_or_else(|| place.home.join(".docker"), PathBuf::from);
        cli::has_plugin("scout", &place.home, &config, cli::is_executable)
    }

    /// Scans the image by `name`, unless it is being scanned: its progress
    /// line by line, then what Scout found or why it couldn't.
    pub fn scan(&mut self, image_id: &str, name: &str, cx: &mut Context<Self>) {
        if self.scans.is_scanning(image_id) {
            return;
        }
        let cli = match self.cli() {
            Ok(cli) => cli,
            Err(failure) => {
                self.scans.refuse(image_id, name, failure, Timestamp::now());
                return cx.notify();
            }
        };
        self.scans.begin(image_id, name, Timestamp::now());
        let cancel = Cancel::new();
        self.scanning.insert(image_id.to_owned(), cancel.clone());
        let platform = self.snapshot.platforms.get(image_id).map(ToString::to_string);
        let (tells, mut told) = mpsc::unbounded::<String>();
        let (image, asked) = (name.to_owned(), cancel.clone());
        let scanned = cx.background_spawn(async move {
            let progress = move |line: String| {
                let _ = tells.unbounded_send(line);
            };
            cli.scout(&image, platform.as_deref(), SCAN_TIMEOUT, progress, &asked)
        });
        let (id, image) = (image_id.to_owned(), name.to_owned());
        cx.spawn(async move |this, cx| {
            let hearing = {
                let (this, id) = (this.clone(), id.clone());
                let mut cx = cx.clone();
                async move {
                    while let Some(line) = told.next().await {
                        let _ = this.update(&mut cx, |it, cx| {
                            if it.scans.update(&id, &line) {
                                cx.notify();
                            }
                        });
                    }
                }
            };
            let outcome = futures::future::join(scanned, hearing).await.0;
            let _ = this.update(cx, |it, cx| {
                // Cancelled: forgotten already, and its end doesn't bring it back.
                if cancel.is_cancelled() {
                    return;
                }
                it.scanning.remove(&id);
                it.scans.finish(&id, &image, outcome, Timestamp::now());
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Stops the scan — its process ended — and forgets it.
    pub fn cancel_scan(&mut self, image_id: &str, cx: &mut Context<Self>) {
        if let Some(cancel) = self.scanning.remove(image_id) {
            cancel.cancel();
        }
        self.scans.forget(image_id);
        cx.notify();
    }

    /// At quit: no Scout, no buildx outlives the app.
    pub fn stop_asking(&mut self) {
        for (_, cancel) in self.scanning.drain() {
            cancel.cancel();
        }
        self.scans.forget_running();
        if let Some(cancel) = self.checking.take() {
            cancel.cancel();
        }
    }

    /// The images listed now, when they changed: what each tag names here.
    pub(crate) fn images_changed(&mut self, before: &[ImageSummary]) {
        let images = &self.snapshot.images;
        // An empty list while the engine is away is a disconnect's.
        if images.as_slice() == before || (images.is_empty() && self.engine().is_none()) {
            return;
        }
        let containerd = self.snapshot.info.as_ref().is_some_and(|it| it.containerd_store());
        let images = images.clone();
        self.updates.set_local(&images, containerd);
    }

    pub fn is_checking(&self) -> bool {
        self.checking.is_some()
    }

    /// Asks each of `references`' registries once — a tag with several names
    /// once, one built here never — four at a time. What it came to is said
    /// in [`Docker::checked`].
    pub fn check_updates(&mut self, references: Vec<String>, cx: &mut Context<Self>) {
        if self.checking.is_some() {
            return;
        }
        let cli = match self.cli() {
            Ok(cli) => cli,
            Err(Failure::Isolated) => return self.said_checked("This run asks no registry.", cx),
            Err(_) => {
                return self.said_checked(
                    "docker isn't on this Mac: Check for Updates asks registries with docker buildx.",
                    cx,
                );
            }
        };
        let Some(engine) = self.engine() else {
            return self.said_checked("Docker isn't running.", cx);
        };
        let cancel = Cancel::new();
        self.checking = Some(cancel.clone());
        self.updates.running = true;
        self.checked = None;
        cx.notify();
        let containerd = self.snapshot.info.as_ref().is_some_and(|it| it.containerd_store());
        // What is here now, not what the list read last.
        let listed = cx.background_spawn(async move { engine.images().await });
        cx.spawn(async move |this, cx| {
            let images = listed.await;
            let begun = this.update(cx, |it, cx| match images {
                Ok(images) => {
                    it.updates.set_local(&images, containerd);
                    let begun = it.updates.begin(&references);
                    cx.notify();
                    Some(begun)
                }
                Err(error) => {
                    let said = format!("Docker didn't list its images: {}", error.message);
                    it.end_check(&Outcome { failure: Some(said), ..Outcome::default() });
                    cx.notify();
                    None
                }
            });
            let Ok(Some((targets, skipped))) = begun else { return };
            let (tells, mut told) = mpsc::unbounded();
            let asking = cancel.clone();
            let asked = cx.background_spawn(async move {
                let ask = |target: &image_updates::Target| {
                    cli.imagetools(&target.reference, &target.registry, &asking)
                };
                let heard = |target: &image_updates::Target, answer: Answer| {
                    let _ = tells.unbounded_send((target.clone(), answer));
                };
                image_updates::ask_all(targets, PARALLEL, &asking, &ask, &heard)
            });
            let hearing = {
                let (this, mut cx) = (this.clone(), cx.clone());
                async move {
                    while let Some((target, answer)) = told.next().await {
                        let _ = this.update(&mut cx, |it, cx| {
                            let now = Timestamp::now();
                            match answer {
                                Answer::Named(remote) => it.updates.answered(&target, remote, now),
                                Answer::Failed { why, absent } => {
                                    it.updates.failed(&target, &why, absent, now);
                                }
                            }
                            it.updates.done += 1;
                            cx.notify();
                        });
                    }
                }
            };
            let mut outcome = futures::future::join(asked, hearing).await.0;
            outcome.skipped = skipped;
            let _ = this.update(cx, |it, cx| {
                it.end_check(&outcome);
                cx.notify();
            });
        })
        .detach();
    }

    /// Stops the check: what was asked stays.
    pub fn cancel_check(&mut self, cx: &mut Context<Self>) {
        if let Some(cancel) = &self.checking {
            cancel.cancel();
        }
        cx.notify();
    }

    fn end_check(&mut self, outcome: &Outcome) {
        self.checking = None;
        self.updates.end(outcome, Timestamp::now());
        self.checked = if outcome.cancelled {
            None
        } else if let Some(failure) = &outcome.failure {
            Some(format!("Check for Updates: {failure}"))
        } else if outcome.asked == 0 {
            Some("Nothing to ask a registry about: built or tagged here, or not pulled yet.".into())
        } else {
            None
        };
    }

    fn said_checked(&mut self, words: &str, cx: &mut Context<Self>) {
        self.checked = Some(format!("Check for Updates: {words}"));
        cx.notify();
    }
}
