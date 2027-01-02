//! What another page of the window holds, drawn into the vault: a compose stack, a
//! Terraform plan, a Kubernetes object's tree. The app says what there is of them as a
//! diagram, out of what it has read already; here it is masked, laid out by Excalidraw's
//! page and added as a new drawing, and only when the person asked for it.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{App, Context, Task, Window};
use overterm_field::here;
use overterm_masking::scrub;
use overterm_notes::drawing::{Diagram, Settings};
use overterm_notes::vault::Vault;
use overterm_notes::work::Addition;

use crate::drawer::{Drawer, Made};
use crate::panel::Shown;

/// What is there to draw as the command is run, or why there is nothing.
pub type Draws = Rc<dyn Fn(&mut App) -> Task<Result<Diagram, String>>>;

/// What the window's other pages can be drawn from.
#[derive(Clone)]
pub struct Diagrams {
    pub stack: Draws,
    pub plan: Draws,
    pub tree: Draws,
    /// None where no drawing can be made.
    pub drawer: Option<Drawer>,
}

#[derive(Clone, Copy)]
pub(crate) enum Of {
    Stack,
    Plan,
    Tree,
}

const NO_DRAWER: &str = "A drawing is made of something on a Mac only, for now.";
const NO_VAULT: &str =
    "No vault is chosen yet: a drawing goes into your own vault, not into a checkout’s docs.";

impl Shown {
    /// As a new drawing where Excalidraw's plugin has them, which is opened.
    pub fn draw(&mut self, of: Of, window: &mut Window, cx: &mut Context<Self>) {
        let Some(diagrams) = self.diagrams.clone().filter(|_| !self.is_drawing) else { return };
        let Some(drawer) = diagrams.drawer else {
            return self.tell(NO_DRAWER.into(), window, cx);
        };
        let Some(place) = self.place(window, cx) else {
            // Without one the panel offers to choose it, unless it is at a checkout's docs.
            let is_on = self.hub.read(cx).wishes.is_on;
            if is_on && self.is_shown() && self.docs.is_some() {
                self.fail(NO_VAULT, cx);
            }
            return;
        };
        let place = place();
        let there = match of {
            Of::Stack => (diagrams.stack)(cx),
            Of::Plan => (diagrams.plan)(cx),
            Of::Tree => (diagrams.tree)(cx),
        };
        self.is_drawing = true;
        cx.spawn_in(window, async move |this, cx| {
            let drawn = match there.await {
                Ok(diagram) => {
                    let diagram = diagram.masked(&|it| scrub(it).into_owned());
                    let vault = place.vault.clone();
                    let settings =
                        cx.background_executor().spawn(async move { Settings::read(&vault) }).await;
                    let (boxes, saves) = (diagram.boxes().len(), settings.encoding());
                    let made = drawer.make(diagram.skeletons().into(), saves).await;
                    let vault = place.vault.clone();
                    let added = cx
                        .background_executor()
                        .spawn(async move { add(&vault, &diagram.title, &settings, &made?) });
                    let added = added.await.map(|file| (file, boxes));
                    added.map_err(|why| format!("The drawing wasn’t made: {why}"))
                }
                Err(why) => Err(why),
            };
            place.read_again(cx);
            here::update(&this, cx, |this, window, cx| {
                this.is_drawing = false;
                match drawn {
                    Ok((file, boxes)) => this.show_drawn(file, boxes, window, cx),
                    Err(why) => this.tell(why, window, cx),
                }
            });
        })
        .detach();
    }

    fn show_drawn(
        &mut self,
        file: PathBuf,
        boxes: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ask(window, cx, move |it, window, cx| {
            it.open_file(&file, window, cx);
            // It may have been asked for on a page, which lies over the tabs.
            if let Some(tab) = it.tabs().selected_id() {
                it.go_to(tab, window, cx);
            }
        });
        if boxes > Diagram::MOST {
            let most = Diagram::MOST;
            self.tell(format!("Only the first {most} of {boxes} are drawn."), window, cx);
        }
    }
}

/// Never over a file that is there.
fn add(vault: &Vault, title: &str, settings: &Settings, made: &Made) -> Result<PathBuf, String> {
    let text = made.file(settings.encoding()).ok_or("Excalidraw made nothing of it.")?;
    let extension = if settings.has_own_extension { "excalidraw.md" } else { "md" };
    let folder = settings.folder.trim_matches(['/', ' ']);
    let path = vault.free_name(&Addition::name(title), extension, folder);
    vault.add(&path, text.as_bytes()).map_err(|why| why.to_string())?;
    Ok(vault.root().join(path))
}
