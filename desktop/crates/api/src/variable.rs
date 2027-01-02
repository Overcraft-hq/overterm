//! A variable that another page has — a forward's address —, into the environment that a
//! checkout's collection is sent with. It is asked first, and only its own line of the file is
//! written: the rest stays as it is.

use std::path::{Path, PathBuf};

use gpui::{App, Context, Window};
use overterm_api::bru::BruFile;
use overterm_window::Confirmation;

use crate::page::{ApiPage, read_collections};

/// The environment's text with `name` in it. An error: a secret goes by that name, and its
/// value is in the system's store, where this writes nothing.
fn with(text: &str, name: &str, value: &str, environment: &str) -> Result<String, String> {
    let mut file = BruFile::parse(text);
    if file.secret_names().iter().any(|it| it == name) {
        return Err(format!("{name} is a secret of {environment}: nothing is written over it."));
    }
    file.set_value(value, name, "vars");
    Ok(file.text())
}

fn write(file: &Path, name: &str, value: &str, environment: &str) -> Result<(), String> {
    let text = std::fs::read_to_string(file).map_err(|it| it.to_string());
    let text = text.and_then(|it| with(&it, name, value, environment))?;
    std::fs::write(file, text).map_err(|it| format!("{name} couldn't be added: {it}"))
}

impl ApiPage {
    pub fn add_variable(
        &mut self,
        checkout: PathBuf,
        name: String,
        value: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.said = None;
        let of = checkout.clone();
        let reads = cx.background_executor().spawn(async move { read_collections(&of) });
        self.adding = Some(cx.spawn_in(window, async move |this, cx| {
            let collections = reads.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.adding = None;
                cx.notify();
                let hub = this.hub.read(cx);
                // The one that somebody picked an environment of, of several.
                let picked = collections.iter().find(|it| hub.environment(it).is_some());
                let Some(collection) = picked.or(collections.first()) else {
                    let folder = checkout.file_name().unwrap_or(checkout.as_os_str());
                    this.said = Some(format!(
                        "No API collection in {}: make one here, then add {name} to its \
                         environment.",
                        folder.display()
                    ));
                    return;
                };
                let picked = hub.environment(collection);
                let is_it = |it: &str| picked.as_deref().is_none_or(|picked| picked == it);
                let Some(found) = collection.environments.iter().find(|it| is_it(&it.name)) else {
                    this.said = Some(format!(
                        "{} has no environment: add one, then add {name} to it.",
                        collection.name
                    ));
                    return;
                };
                let (environment, file) = (found.name.clone(), found.path.clone());
                let place = file.strip_prefix(&collection.root).unwrap_or(&file).display();
                // Small, and read once for a question: the value it has now would go.
                let text = std::fs::read_to_string(&file).unwrap_or_default();
                let replaces = BruFile::parse(&text).value(&name, "vars").is_some();
                let replaces = replaces.then(|| {
                    format!("It goes in place of the value that {name} has there now.").into()
                });
                let mut lines = vec![
                    format!("{name} = {value}").into(),
                    format!(
                        "Written into {place} of {}, in the checkout; the rest of the file stays \
                         as it is.",
                        collection.name
                    )
                    .into(),
                ];
                lines.extend(replaces);
                let asks = Confirmation {
                    title: format!("Add {name} to the {environment} environment?").into(),
                    lines,
                    button: "Add".into(),
                    ..Confirmation::default()
                };
                let page = cx.weak_entity();
                let answered = move |yes: bool, _: &mut Window, cx: &mut App| {
                    if !yes {
                        return;
                    }
                    let _ = page.update(cx, |this, cx| {
                        this.said = Some(match write(&file, &name, &value, &environment) {
                            Ok(()) => format!("{name} is in {environment}."),
                            Err(why) => why,
                        });
                        this.read(cx);
                        cx.notify();
                    });
                };
                let _ = this.window.update(cx, |it, cx| it.confirm(asks, answered, window, cx));
            });
        }));
    }
}
