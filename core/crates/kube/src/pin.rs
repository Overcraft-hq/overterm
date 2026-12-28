//! A terminal whose plain `kubectl` goes to one context, whatever the person's current one
//! is: its `KUBECONFIG` begins with a small file of Overterm's.
//!
//! `kubectl` takes the first `current-context` that its files name, and a context whole
//! from the first file that has it. So this one names the context, with its cluster, its
//! user and a namespace. The server and the credentials stay in the person's own files,
//! which come after it. Who types `kubectl config use-context` there changes Overterm's
//! file, and no other terminal.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use overterm_platform::process::ProcessId;
use overterm_platform::{Folder, Platform, kept};
use serde_json::json;

use crate::Context;
use crate::files::full;

const FOLDER: &str = "Kubernetes/Contexts";

/// What a terminal is to be opened with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pin {
    /// Its `KUBECONFIG`.
    pub kubeconfig: OsString,
    /// Where the person wants the context's terminals to open, if that is there.
    pub folder: Option<PathBuf>,
}

/// Writes the file for one more terminal. Each has a file
/// of its own, which stays for as long as this app runs: without it the terminal would go
/// to the person's current context.
///
/// Blocks.
pub fn write(platform: &Platform, context: &Context, namespace: Option<&str>) -> io::Result<Pin> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let folder = platform.folders().path(Folder::Support).join(FOLDER);
    sweep(&folder);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let file = folder.join(format!("{}-{number}.yaml", ProcessId::current()));
    // Every YAML has this in it, and nothing in a name can end its quotes.
    let mut names = json!({"cluster": context.cluster, "user": context.user});
    if let Some(namespace) = namespace {
        names["namespace"] = namespace.into();
    }
    let config = json!({
        "apiVersion": "v1",
        "kind": "Config",
        "current-context": context.name,
        "contexts": [{"name": context.name, "context": names}],
    });
    kept::write(&file, &serde_json::to_vec_pretty(&config)?)?;
    let files = std::iter::once(&*file).chain(context.files());
    let kubeconfig = std::env::join_paths(files)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    let folder = context.settings.terminal_directory.as_ref();
    let folder = folder.and_then(|it| full(Path::new(it), platform.folders().path(Folder::Home)));
    Ok(Pin { kubeconfig, folder: folder.filter(|it| it.is_dir()) })
}

/// Takes the files of apps that are gone. Another that runs beside this one keeps its own,
/// and what isn't named as one of these is left alone.
fn sweep(folder: &Path) {
    let Ok(files) = std::fs::read_dir(folder) else { return };
    for file in files.flatten() {
        let name = file.file_name();
        let owner = name.to_str().and_then(|name| name.strip_suffix(".yaml")?.rsplit_once('-'));
        let owner = owner.and_then(|(owner, _)| owner.parse::<ProcessId>().ok());
        if owner.is_some_and(|it| ProcessId::of(it.pid()) != Some(it)) {
            let _ = std::fs::remove_file(file.path());
        }
    }
}
