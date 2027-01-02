//! New requests as drafts (Swift's `newDraft`/`saveDraft`/`discardDraft`):
//! a new request opens at once, unnamed and ready to send — a file in
//! Overterm's own folder, never the checkout's — and lands in the folder it
//! was started from, named, when it is saved; closed unsaved, it is gone,
//! as Postman's tab is. While it is a draft it is sent as if it were in
//! that folder: its collection's and folders' variables, auth and scripts.

use std::io;
use std::path::{Path, PathBuf};

use gpui::Context;
use overterm_api::bru::BruFile;
use overterm_api::collection::Collection;
use overterm_platform::Folder;

use crate::hub::Apis;

/// What a new request is (Swift's `BruFile.RequestKind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Draft {
    Http,
    GraphQl,
    Grpc,
    WebSocket,
}

impl Draft {
    pub const ALL: [Draft; 4] = [Draft::Http, Draft::GraphQl, Draft::Grpc, Draft::WebSocket];

    /// Its name, and its line in the tree's menu.
    pub fn name(self) -> &'static str {
        match self {
            Draft::Http => "New Request",
            Draft::GraphQl => "New GraphQL Request",
            Draft::Grpc => "New gRPC Request",
            Draft::WebSocket => "New WebSocket Request",
        }
    }

    /// Its address to start from, in a collection with a `baseUrl` or none.
    pub fn url(self, personal: bool) -> &'static str {
        match (self, personal) {
            (Draft::Grpc | Draft::WebSocket, _) | (_, true) => "",
            _ => "{{baseUrl}}/",
        }
    }

    fn file(self, url: &str) -> BruFile {
        let name = self.name();
        match self {
            Draft::Http => BruFile::new_request(name, "get", url, 1),
            Draft::GraphQl => BruFile::new_graphql_request(name, url, 1),
            Draft::Grpc => BruFile::new_grpc_request(name, url, 1),
            Draft::WebSocket => BruFile::new_websocket_request(name, url, 1),
        }
    }
}

impl Apis {
    /// Where drafts are kept: Overterm's folder (an isolated run's own).
    pub fn drafts_folder(&self) -> PathBuf {
        self.platform.folders().path(Folder::Support).join("api-drafts")
    }

    /// My Requests: Overterm's folder, an isolated run's own.
    pub fn personal_root(&self) -> PathBuf {
        self.platform.folders().path(Folder::Support).join("api/My Requests")
    }

    pub fn is_draft(&self, path: &Path) -> bool {
        self.drafts.contains_key(path)
    }

    /// The folder a draft lands in when saved.
    pub fn draft_folder(&self, path: &Path) -> Option<&Path> {
        self.drafts.get(path).map(PathBuf::as_path)
    }

    /// Where a request is sent from: a draft's folder, else its own place.
    pub fn place(&self, path: &Path) -> PathBuf {
        match (self.drafts.get(path), path.file_name()) {
            (Some(folder), Some(name)) => folder.join(name),
            _ => path.to_owned(),
        }
    }

    /// A new request of that kind, unnamed and unsaved, ready to send. Its
    /// file.
    pub fn new_draft(&mut self, folder: &Path, url: &str, kind: Draft) -> io::Result<PathBuf> {
        let drafts = self.drafts_folder();
        std::fs::create_dir_all(&drafts)?;
        let path = crate::files::unique(&drafts.join(format!("{}.bru", kind.name())), false);
        std::fs::write(&path, kind.file(url).text())?;
        self.drafts.insert(path.clone(), folder.to_owned());
        Ok(path)
    }

    /// A draft closed without saving: gone.
    pub fn discard_draft(&mut self, path: &Path) {
        if self.drafts.remove(path).is_some() {
            let _ = std::fs::remove_file(path);
        }
    }

    /// Saves the draft at `path`, its text `text`, as `name` in the folder
    /// it was started from, after the last request there — its results
    /// following it. The request's file there.
    pub fn save_draft(
        &mut self,
        path: &Path,
        text: &str,
        name: &str,
        collection: Option<&Collection>,
        cx: &mut Context<Self>,
    ) -> io::Result<PathBuf> {
        let Some(folder) = self.drafts.get(path).cloned() else {
            return Err(io::Error::other("It isn't a draft any more."));
        };
        let mut file = BruFile::parse(text);
        file.set_name(name);
        let last = collection
            .and_then(|it| it.item(&folder))
            .and_then(|it| it.children.as_ref()?.iter().filter_map(|it| it.seq).max());
        file.set_seq(Some(last.unwrap_or(0) + 1));
        let place = folder.join(format!("{}.bru", crate::files::file_name(name)));
        let target = crate::files::unique(&place, false);
        std::fs::write(&target, file.text())?;
        self.discard_draft(path);
        if let Some(result) = self.results.remove(path) {
            self.results.insert(target.clone(), result);
        }
        if let Some(history) = self.history.remove(path) {
            self.history.insert(target.clone(), history);
        }
        cx.notify();
        Ok(target)
    }
}
