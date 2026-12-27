//! The panes whose agents may reach the bridge: each its own key and sessions.

use std::collections::HashMap;
use std::sync::Mutex;

use crate::keys::{Key, NoKey};
use crate::lock;
use crate::sessions::Sessions;

pub(crate) struct Pane {
    pub(crate) key: Key,
    /// Other names of this computer by which its agent reaches the bridge, from
    /// inside a container: `host.docker.internal:4711`.
    pub(crate) hosts: Vec<String>,
    pub(crate) in_container: bool,
    pub(crate) sessions: Sessions,
    /// The list that an agent in it has read last, with a session or without.
    pub(crate) listed: Option<u64>,
}

#[derive(Default)]
pub(crate) struct Panes(Mutex<HashMap<String, Pane>>);

impl Panes {
    /// The pane's key, made now if it has none.
    pub(crate) fn enter(
        &self,
        tag: &str,
        hosts: Vec<String>,
        in_container: bool,
    ) -> Result<Key, NoKey> {
        let mut panes = lock(&self.0);
        if let Some(pane) = panes.get_mut(tag) {
            (pane.hosts, pane.in_container) = (hosts, in_container);
            return Ok(pane.key.clone());
        }
        let key = Key::new()?;
        let sessions = Sessions::default();
        let pane = Pane { key: key.clone(), hosts, in_container, sessions, listed: None };
        panes.insert(tag.to_owned(), pane);
        Ok(key)
    }

    /// Its key opens nothing any more, and its streams end.
    pub(crate) fn remove(&self, tag: &str) -> bool {
        lock(&self.0).remove(tag).is_some()
    }

    pub(crate) fn with<T>(&self, tag: &str, with: impl FnOnce(&mut Pane) -> T) -> Option<T> {
        lock(&self.0).get_mut(tag).map(with)
    }

    /// The panes for which `is_meant` holds, in the order of their names.
    pub(crate) fn which(&self, is_meant: impl Fn(&Pane) -> bool) -> Vec<String> {
        let panes = lock(&self.0);
        let own = panes.iter().filter(|(_, pane)| is_meant(pane));
        let mut tags: Vec<_> = own.map(|(tag, _)| tag.clone()).collect();
        tags.sort();
        tags
    }

    /// Every session ends; the keys stay.
    pub(crate) fn end_sessions(&self) {
        for pane in lock(&self.0).values_mut() {
            pane.sessions = Sessions::default();
        }
    }
}
