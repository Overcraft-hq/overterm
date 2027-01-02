//! The bar under the text of one of Terraform's files: how its folder stands with
//! `terraform validate`, what may be done about that, and whether a save formats. What it
//! says and does is [`Terraforms`]'; a file of anything else has none.

use std::path::{Path, PathBuf};

use gpui::{
    Context, Entity, FocusHandle, Focusable as _, Hsla, Role, SharedString, Subscription, Task,
    Window, div, prelude::*, px,
};
use overterm_editor::{Command, EditorEvent, EditorPane};
use overterm_field::here;
use overterm_platform::checkout_of;
use overterm_terraform::diagnostic::Diagnostic;
use overterm_terraform_view::{Terraform, why_invalid};
use overterm_window::{ChromeTheme, Workspace, color, push, status, tip};

use super::{Says, Terraforms, folder, is_validated};
use crate::settings::Changed;

const HEIGHT: f32 = 33.0;

pub struct Bar {
    pane: Entity<EditorPane>,
    terraforms: Entity<Terraforms>,
    terraform: Entity<Terraform>,
    theme: ChromeTheme,
    /// The folder of its file, and as it is called from the checkout's top.
    folder: PathBuf,
    title: SharedString,
    naming: Option<Task<()>>,
    /// What an agent is told is being put together.
    asking: Option<Task<()>>,
    /// Why it couldn't be.
    why_not: Option<SharedString>,
    _hears: [Subscription; 3],
}

impl Terraforms {
    fn says(&self, folder: &Path) -> Says {
        self.modules.get(folder).map(|it| it.says.clone()).unwrap_or_default()
    }

    /// All that the last validate of a folder found, with what belongs to no file.
    fn wrong(&self, folder: &Path) -> Vec<Diagnostic> {
        let found = self.modules.get(folder).map(|it| it.found.values().flatten().cloned());
        found.into_iter().flatten().collect()
    }

    /// Whether a save formats there. None: it is switched off, or nobody knows yet.
    fn formats(&self, folder: &Path, cx: &gpui::App) -> Option<bool> {
        let of_saves = self.settings.read(cx).value("terraform.formatOnSave");
        of_saves.and_then(|it| it.as_bool()).filter(|it| *it)?;
        self.scopes.get(self.modules.get(folder)?.scope.as_ref()?)?.passes
    }
}

impl Bar {
    pub fn new(
        pane: &Entity<EditorPane>,
        terraforms: &Entity<Terraforms>,
        terraform: &Entity<Terraform>,
        theme: ChromeTheme,
        cx: &mut Context<Self>,
    ) -> Self {
        let hears = cx.subscribe(pane, |this, _, event, cx| {
            if matches!(event, EditorEvent::Opened | EditorEvent::SavedAs(_)) {
                this.is_named(cx);
                cx.notify();
            }
        });
        let sees = cx.observe(terraforms, |this, _, cx| {
            this.why_not = None;
            cx.notify();
        });
        let settings = terraforms.read(cx).settings.clone();
        let set = cx.subscribe(&settings, |_, _, Changed(keys), cx| {
            if keys.iter().any(|it| it.starts_with("terraform.")) {
                cx.notify();
            }
        });
        let mut this = Self {
            pane: pane.clone(),
            terraforms: terraforms.clone(),
            terraform: terraform.clone(),
            theme,
            folder: PathBuf::new(),
            title: SharedString::default(),
            naming: None,
            asking: None,
            why_not: None,
            _hears: [hears, sees, set],
        };
        this.is_named(cx);
        this
    }

    pub fn set_theme(&mut self, theme: ChromeTheme, cx: &mut Context<Self>) {
        self.theme = theme;
        cx.notify();
    }

    /// Looks what its folder is called, where that is another.
    fn is_named(&mut self, cx: &mut Context<Self>) {
        let of = self.pane.read(cx).file().filter(|it| is_validated(it)).map(folder);
        let Some(of) = of.filter(|it| *it != self.folder) else { return };
        let called = |it: &Path| it.file_name().unwrap_or_default().to_string_lossy().into_owned();
        (self.folder, self.title, self.why_not) = (of.clone(), called(&of).into(), None);
        let home = self.terraforms.read(cx).home.clone();
        let names = cx.background_executor().spawn(async move {
            let top = checkout_of(&of, Some(&home));
            match of.strip_prefix(&top) {
                Ok(below) if !below.as_os_str().is_empty() => below.display().to_string(),
                _ => called(&of),
            }
        });
        self.naming = Some(cx.spawn(async move |this, cx| {
            let title = names.await;
            let _ = this.update(cx, |this, cx| {
                this.title = title.into();
                cx.notify();
            });
        }));
    }

    /// A press on a button takes the keyboard, which is the text's.
    fn gives_back(&self, window: &mut Window, cx: &mut Context<Self>) -> FocusHandle {
        let keys = self.pane.focus_handle(cx);
        window.focus(&keys, cx);
        keys
    }

    /// As its key would do it.
    fn format(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(format) = Command::named("editor.format") else { return };
        let keys = self.gives_back(window, cx);
        window.defer(cx, move |window, cx| {
            keys.dispatch_action(&*format.action(), window, cx);
        });
    }

    /// Puts together what an agent is told, for the sheet in which the person says which.
    /// Nothing goes to any before that.
    fn ask_why(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.gives_back(window, cx);
        let found = self.terraforms.read(cx).wrong(&self.folder);
        let brief = why_invalid(&self.terraform, self.folder.clone(), found, cx);
        self.why_not = None;
        self.asking = Some(cx.spawn_in(window, async move |this, cx| {
            let brief = brief.await;
            here::update(&this, cx, |this, window, cx| {
                this.asking = None;
                match brief {
                    Ok(brief) => window.defer(cx, move |window, cx| {
                        let Some(workspace) = window.root::<Workspace>().flatten() else { return };
                        workspace.update(cx, |it, cx| it.ask_agent(brief, window, cx));
                    }),
                    Err(why) => this.why_not = Some(why.into()),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// How the folder stands. What is wrong is gone to with a press.
    fn state(&self, says: &Says, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let theme = &self.theme;
        let ink: Hsla = match says {
            Says::Nothing => return None,
            Says::Running => theme.text3,
            Says::Valid => theme.green_text,
            Says::Wrong(errors, _) if *errors > 0 => color(status::FAILED),
            Says::Wrong(..) | Says::NeedsInit(_) | Says::Carries | Says::Failed(_) => {
                theme.orange_text
            }
        };
        let (short, whole) = says.words();
        let leads = matches!(says, Says::Wrong(..));
        let state = div()
            .id("terraform state")
            .debug_selector(|| "terraform state".into())
            .role(if leads { Role::Button } else { Role::Status })
            .aria_label(SharedString::from(whole.clone()))
            .min_w_0()
            .truncate()
            .text_color(ink)
            .tooltip(tip(whole, theme))
            .child(short);
        Some(state.when(leads, |it| {
            let ring = theme.accent;
            it.tab_index(0)
                .rounded(px(4.0))
                .focus_visible(move |style| style.border_1().border_color(ring))
                .hover(|style| style.underline())
                .on_click(cx.listener(|this, _, _, cx| this.press(cx)))
        }))
    }

    /// What is to be done for how it stands is the window's.
    fn press(&self, cx: &mut Context<Self>) {
        self.pane.update(cx, |_, cx| cx.emit(EditorEvent::HelperPressed));
    }

    fn note(&self, cx: &Context<Self>) -> Option<SharedString> {
        if self.asking.is_some() {
            return Some("Reading the root…".into());
        }
        let formats = || match self.terraforms.read(cx).formats(&self.folder, cx)? {
            true => Some("Formatted on save".into()),
            false => {
                Some("Not formatted on save: the checkout doesn’t pass terraform fmt -check".into())
            }
        };
        self.why_not.clone().or_else(formats)
    }
}

impl Render for Bar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_ours = self.pane.read(cx).file().is_some_and(is_validated);
        if !is_ours || !self.terraforms.read(cx).is_on(cx) {
            return div().into_any_element();
        }
        let theme = self.theme;
        let says = self.terraforms.read(cx).says(&self.folder);
        let state = self.state(&says, cx);
        let is_running = says == Says::Running;
        let validate = push("Validate", false, &theme)
            .debug_selector(|| "terraform validate".into())
            .flex_none()
            .tooltip(tip("Saves the file, and runs terraform validate in its folder", &theme))
            .map(|it| match is_running {
                true => it.opacity(0.5),
                false => it.on_click(cx.listener(|this, _, window, cx| {
                    this.gives_back(window, cx);
                    this.pane.update(cx, |pane, cx| pane.validate(window, cx));
                })),
            });
        let format = push("Format", false, &theme)
            .debug_selector(|| "terraform format".into())
            .flex_none()
            .tooltip(tip("terraform fmt over this text. It isn’t saved", &theme))
            .on_click(cx.listener(|this, _, window, cx| this.format(window, cx)));
        let init = matches!(says, Says::NeedsInit(_)).then(|| {
            push("Type “terraform init” in a Terminal", false, &theme)
                .debug_selector(|| "terraform init".into())
                .flex_none()
                .tooltip(tip("Opens a terminal in this folder. Return is yours", &theme))
                .on_click(cx.listener(|this, _, _, cx| this.press(cx)))
        });
        let may_ask = matches!(says, Says::Wrong(1.., _)) && self.asking.is_none();
        let why = may_ask.then(|| {
            push("Ask Why…", false, &theme)
                .debug_selector(|| "terraform why".into())
                .flex_none()
                .tooltip(tip("Shows what an agent would be told, before any is", &theme))
                .on_click(cx.listener(|this, _, window, cx| this.ask_why(window, cx)))
        });
        let note = self.note(cx).map(|it| {
            div()
                .id("terraform note")
                .debug_selector(|| "terraform note".into())
                .min_w_0()
                .truncate()
                .text_color(theme.text3)
                .tooltip(tip(it.clone(), &theme))
                .child(it)
        });
        div()
            .debug_selector(|| "terraform bar".into())
            .flex_none()
            .h(px(HEIGHT))
            .w_full()
            .px(px(10.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .overflow_hidden()
            .bg(theme.card)
            .border_t_1()
            .border_color(theme.divider)
            .text_size(px(11.5))
            .text_color(theme.text2)
            .child(div().flex_none().text_color(theme.text).child("Terraform"))
            .child(div().min_w_0().truncate().child(self.title.clone()))
            .child(validate)
            .child(format)
            .children(state)
            .children(init)
            .children(why)
            .child(div().flex_1())
            .children(note)
            .into_any_element()
    }
}
