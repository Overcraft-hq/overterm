//! What the place of the plans has from the app: a block opened in its editor.

use std::path::Path;

use gpui::{Context, Window};
use overterm_editor::Target;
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
}
