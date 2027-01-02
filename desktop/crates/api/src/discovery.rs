//! What a checkout offers to import (Swift's `APIWorkspace.discover` and
//! `importSource`): OpenAPI documents, Postman collections and .http files
//! in it, and — with `api.discoverServers` on — an OpenAPI document a port
//! the tab listens on serves, on this machine only. Nothing is imported: it
//! is offered. The ports are the app's to say (`Apis::set_ports`): the
//! Activity census knows them.

use std::path::Path;
use std::sync::Arc;

use gpui::Context;
use overterm_api::discovery::{Source, find_files};

use crate::hub::Apis;

/// How far below a checkout's top a document is looked for.
const DEPTH: usize = 4;

/// The ports a checkout's tabs listen on. Asked off the interface's
/// thread: it may wait for a reading of the computer.
pub type Ports = Arc<dyn Fn(&Path) -> Vec<u16> + Send + Sync>;

impl Apis {
    /// Who says which ports a checkout's tabs listen on.
    pub fn set_ports(&mut self, ports: Ports) {
        self.ports = Some(ports);
    }

    /// What was found in `top` to import, as last looked.
    pub fn discovered(&self, top: &Path) -> &[Source] {
        match &self.discovered {
            Some((at, found)) if at == top => found,
            _ => &[],
        }
    }

    /// Looks in `top` again, off this thread: its servers first, then its
    /// files.
    pub fn discover(&mut self, top: &Path, cx: &mut Context<Self>) {
        let ports = self.ports.clone().filter(|_| self.wishes.discover_servers);
        let net = if ports.is_none() { None } else { self.network().ok() };
        let at = top.to_owned();
        let looks = cx.background_executor().spawn(async move {
            // Asked here, off the interface's thread: the census may read
            // the computer for it.
            let ports = match (&ports, &net) {
                (Some(ports), Some(_)) => ports(&at),
                _ => Vec::new(),
            };
            let mut found = match net.as_ref().filter(|_| !ports.is_empty()) {
                // 127.0.0.1, not localhost: Windows tries ::1 first, and a
                // server on the IPv4 loopback alone was missed within the
                // probe's time.
                Some(net) => {
                    overterm_api_script::discovery::probe_servers(net, "127.0.0.1", &ports)
                }
                None => Vec::new(),
            };
            found.extend(find_files(&at, DEPTH));
            (at, found)
        });
        self._discovering = Some(cx.spawn(async move |this, cx| {
            let (at, found) = looks.await;
            let _ = this.update(cx, |this, cx| {
                this.discovered = Some((at, found));
                cx.notify();
            });
        }));
    }

    /// A found server's document, read off this thread.
    pub fn fetch_spec(
        &mut self,
        spec: &str,
        cx: &mut Context<Self>,
    ) -> gpui::Task<Result<overterm_api::import::Json, String>> {
        let net = match self.network() {
            Ok(net) => net,
            Err(why) => return gpui::Task::ready(Err(why)),
        };
        let spec = spec.to_owned();
        cx.background_executor()
            .spawn(async move { overterm_api_script::discovery::fetch(&net, &spec) })
    }
}
