//! Whose log is whose, where two Claude Codes work in one folder: each shows its
//! own conversation, never both the one that was written to last.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// A Claude Code that runs in a tab, or did when it was closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claude {
    pub folder: PathBuf,
    /// Its conversation's id, where its process or its command line says it.
    pub session: Option<String>,
}

/// The log of each of `claudes`, in their order.
///
/// One whose conversation is known has that one's (`of_session`). One whose isn't
/// has the folder's newest that is nobody else's, if it is the only such one there:
/// of two nobody can say which is which, and none is shown another's words.
/// `newest_first` lists a folder's logs, each called after its conversation.
pub fn whose(
    claudes: &[Claude],
    mut of_session: impl FnMut(&str, &Path) -> Option<PathBuf>,
    mut newest_first: impl FnMut(&Path) -> Vec<PathBuf>,
) -> Vec<Option<PathBuf>> {
    let log = |claude: &Claude| {
        if let Some(session) = &claude.session {
            return of_session(session, &claude.folder);
        }
        let mut here = claudes.iter().filter(|it| it.folder == claude.folder);
        let known: HashSet<&str> = here.clone().filter_map(|it| it.session.as_deref()).collect();
        let is_only = here.by_ref().filter(|it| it.session.is_none()).count() == 1;
        let is_free = |log: &PathBuf| {
            log.file_stem().is_some_and(|it| !known.contains(it.to_string_lossy().as_ref()))
        };
        is_only.then(|| newest_first(&claude.folder).into_iter().find(is_free))?
    };
    claudes.iter().map(log).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn claude(folder: &str, session: Option<&str>) -> Claude {
        Claude { folder: folder.into(), session: session.map(str::to_owned) }
    }

    fn whose(claudes: &[Claude]) -> Vec<Option<String>> {
        let log = |id: &str| PathBuf::from(format!("/logs/{id}.jsonl"));
        let newest = |folder: &Path| match folder == Path::new("/repo/shop") {
            true => ["c3", "b2", "a1"].map(log).to_vec(),
            false => Vec::new(),
        };
        let of_session = |id: &str, _: &Path| (id != "new").then(|| log(id));
        let found = super::whose(claudes, of_session, newest);
        let name = |it: PathBuf| it.file_stem().unwrap().to_string_lossy().into_owned();
        found.into_iter().map(|it| it.map(name)).collect()
    }

    #[test]
    fn each_has_its_own() {
        let shop = |session| claude("/repo/shop", session);
        for (claudes, logs) in [
            (vec![shop(None)], vec![Some("c3")]),
            (vec![shop(Some("a1"))], vec![Some("a1")]),
            // The newest is the other's.
            (vec![shop(Some("c3")), shop(None)], vec![Some("c3"), Some("b2")]),
            // The same folder, written otherwise.
            (vec![claude("/repo/shop/", Some("c3")), shop(None)], vec![Some("c3"), Some("b2")]),
            // Which is which? And one that hasn't written anything yet is known.
            (vec![shop(None), shop(None)], vec![None, None]),
            (vec![shop(Some("new")), shop(None)], vec![None, Some("c3")]),
            (vec![claude("/repo/blog", None)], vec![None]),
        ] {
            let logs: Vec<_> =
                logs.into_iter().map(|it: Option<&str>| it.map(str::to_owned)).collect();
            assert_eq!(whose(&claudes), logs, "{claudes:?}");
        }
    }
}
