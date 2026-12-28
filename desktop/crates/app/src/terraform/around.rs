//! What the place of the plans has from the app: a block opened in its editor.

use std::path::Path;

use gpui::{Context, Window};
use overterm_editor::Target;
use overterm_kubernetes::show_cluster;
use overterm_terraform::opens::Opens;
use overterm_terraform_view::Around;
use overterm_window::Workspace;

use crate::host::go_to;

pub struct Beside;

impl Around for Beside {
    fn open_at(
        &self,
        _: &mut Workspace,
        file: &Path,
        line: usize,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let target = Target::Line { file: file.to_owned(), line, column: None };
        let here = window.window_handle().downcast::<Workspace>();
        // Which window has it is looked for in all of them, this one too.
        cx.defer(move |cx| go_to(&target, here, cx));
    }

    /// An address goes to the browser of the system until the app has its own.
    fn go_to(
        &self,
        workspace: &mut Workspace,
        opens: &Opens,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        match opens {
            Opens::Web(address) => cx.open_url(address),
            Opens::Cluster(cluster) => {
                let (missing, cluster) = (cluster.missing(), cluster.clone());
                let finds = move |all: &[overterm_kubernetes::Known]| {
                    let all = all.iter().map(|it| (&*it.name, &*it.cluster, it.server.as_deref()));
                    cluster.context(all).map(str::to_owned)
                };
                show_cluster(workspace, Box::new(finds), missing, window, cx);
            }
        }
    }
}
