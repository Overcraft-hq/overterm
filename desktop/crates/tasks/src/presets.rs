//! The presets in the sheet: one picked, whose fields it then has; the fields kept as one;
//! one forgotten. Who keeps them is the app.

use gpui::{AnyElement, App, Context, Entity, IntoElement, Window, div, prelude::*, px};
use overterm_agent_container::Network;
use overterm_field::Field;
use overterm_tasks::presets::{Preset, arguments_line};
use overterm_window::{push, tip};

use crate::{NewTask, TaskEvent};

pub(crate) struct Presets {
    all: Vec<Preset>,
    /// The one that the fields came from.
    pub picked: Option<String>,
    /// What of it isn't here.
    pub notes: Vec<String>,
    pub name: Entity<Field>,
    /// Whether the fields are being given a name.
    pub is_named: bool,
    /// Why one wasn't kept.
    pub error: Option<String>,
}

impl Presets {
    pub fn new(all: Vec<Preset>, name: Entity<Field>) -> Self {
        let mut this = Self {
            all: Vec::new(),
            picked: None,
            notes: Vec::new(),
            name,
            is_named: false,
            error: None,
        };
        this.set(all);
        this
    }

    fn set(&mut self, mut all: Vec<Preset>) {
        all.sort_by_cached_key(|it| (it.name.to_lowercase(), it.name.clone()));
        self.all = all;
    }

    fn find(&self, name: &str) -> Option<&Preset> {
        self.all.iter().find(|it| it.name == name)
    }
}

impl NewTask {
    /// Fills the fields with one of them. None leaves them as they are.
    pub fn pick(&mut self, name: Option<&str>, cx: &mut Context<Self>) {
        let found = name.and_then(|it| self.presets.find(it)).cloned();
        self.presets.picked = found.as_ref().map(|it| it.name.clone());
        self.presets.notes = Vec::new();
        cx.notify();
        let Some(preset) = found else { return };
        self.presets.notes = preset.not_here();
        self.presets.notes.extend(self.pinned.takes(preset.kube_context.as_ref()));
        let note = self.takes_layout(preset.layout.clone());
        self.presets.notes.extend(note);
        let set = |field: &Entity<Field>, text: &str, cx: &mut Context<Self>| {
            field.update(cx, |it, cx| it.set_text(text, cx));
        };
        set(&self.arguments, &preset.arguments, cx);
        set(&self.copy, &preset.copy.join(", "), cx);
        set(&self.command, &preset.command, cx);
        set(&self.text, &preset.text, cx);
        self.agent = preset.agent;
        if let Some(is_isolated) = preset.is_isolated {
            self.is_isolated = is_isolated;
            if is_isolated && preset.agent.is_some() && self.refusal().is_some() {
                let note = "Its agent is to be isolated, and that can’t be here: see Isolation.";
                self.presets.notes.push(note.to_owned());
            }
        }
        let network = preset.container.as_deref().map(|it| match it {
            "" => self.offer.containers.network,
            it => Network::of(it),
        });
        self.contained.network = network.unwrap_or(self.contained.network);
        // One that says nothing of either leaves it as it is.
        if network.is_some() || preset.is_isolated.is_some() {
            self.set_contained(network.is_some(), cx);
        }
        let base = if preset.base.is_empty() { &self.offer.base } else { &preset.base };
        let base = base.clone();
        self.begin_at(&base, cx);
    }

    /// The fields as they are, all but the branch.
    pub(crate) fn as_kept(&self, name: &str, cx: &App) -> Preset {
        let setup = self.setup(cx);
        let mut preset = Preset::new(name);
        preset.base = self.typed(&self.base, cx);
        preset.agent = self.agent;
        preset.copy = setup.copy;
        preset.command = setup.command;
        if self.agent.is_some() {
            preset.arguments = arguments_line(self.arguments.read(cx).text());
            preset.text = self.typed(&self.text, cx);
            preset.container = self.container();
            let is_isolated = self.is_isolated && self.refusal().is_none();
            preset.is_isolated = preset.container.is_none().then_some(is_isolated);
        }
        let picked = self.presets.picked.as_deref();
        let before = [Some(name), picked].into_iter().flatten();
        let before = before.filter_map(|it| self.presets.find(it)).next();
        let mut kept = before.map(|it| preset.clone().over(it)).unwrap_or(preset);
        kept.kube_context = self.pinned.kept(kept.kube_context);
        kept.layout = self.kept_layout(kept.layout);
        kept
    }

    pub(crate) fn keep_preset(&mut self, cx: &mut Context<Self>) {
        let name = self.typed(&self.presets.name, cx);
        let problem = Preset::name_problem(&name).map(str::to_owned);
        self.presets.error = problem.or_else(|| self.setup_problem(cx));
        if self.presets.error.is_none() {
            let preset = self.as_kept(&name, cx);
            cx.emit(TaskEvent::Keeps(Box::new(preset)));
        }
        cx.notify();
    }

    /// What there is now that one was kept, `picked`, or forgotten; or why it wasn't.
    pub fn kept(
        &mut self,
        came: Result<Vec<Preset>, String>,
        picked: Option<String>,
        cx: &mut Context<Self>,
    ) {
        match came {
            Ok(all) => {
                self.presets.set(all);
                self.presets.notes = Vec::new();
                (self.presets.picked, self.presets.is_named) = (picked, false);
                self.presets.error = None;
            }
            Err(why) => self.presets.error = Some(why),
        }
        cx.notify();
    }

    /// The fields aren't kept after all.
    pub(crate) fn names_none(&mut self, cx: &mut Context<Self>) {
        (self.presets.is_named, self.presets.error) = (false, None);
        cx.notify();
    }

    fn names(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.presets.is_named, self.presets.error) = (true, None);
        let name = self.presets.picked.clone().unwrap_or_default();
        let focus = self.presets.name.update(cx, |it, cx| {
            it.set_text(&name, cx);
            it.select_all(cx);
            gpui::Focusable::focus_handle(it, cx)
        });
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Those there are. None where there is none.
    pub(crate) fn preset_row(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if self.presets.all.is_empty() {
            return None;
        }
        let theme = &self.theme;
        let all = [None].into_iter().chain(self.presets.all.iter().map(Some));
        let choices = all.enumerate().map(|(at, preset)| {
            let name = preset.map(|it| it.name.clone());
            let is_picked = name == self.presets.picked;
            let words = name.clone().unwrap_or_else(|| "None".into());
            // Its buttons are told apart by their place: two may differ only in capitals.
            push(words, is_picked, theme)
                .id(("a preset", at))
                .debug_selector(|| format!("preset {at}"))
                .aria_selected(is_picked)
                .when_some(preset, |it, preset| it.tooltip(tip(preset.summary(), theme)))
                .on_click(cx.listener(move |this, _, _, cx| this.pick(name.as_deref(), cx)))
        });
        let choices = div().flex().flex_wrap().gap(px(6.0)).children(choices);
        let notes = self.presets.notes.iter().map(|it| self.line(it.clone(), false));
        let content = [choices.into_any_element()].into_iter();
        let content = content.chain(notes.map(IntoElement::into_any_element)).collect();
        Some(self.row("Preset", content).into_any_element())
    }

    /// The fields kept under a name.
    pub(crate) fn keeping_row(&self, cx: &Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let line = div().flex().items_center().flex_wrap().gap(px(6.0));
        if !self.presets.is_named {
            let save = push("Save as Preset…", false, theme)
                .debug_selector(|| "save preset".into())
                .on_click(cx.listener(|this, _, window, cx| this.names(window, cx)));
            let forget = self.presets.picked.clone().map(|name| {
                push(format!("Delete “{name}”"), false, theme)
                    .debug_selector(|| "delete preset".into())
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(TaskEvent::Forgets(name.clone()));
                    }))
            });
            let error = self.presets.error.clone().map(|it| self.line(it, true));
            let line = line.child(save).children(forget);
            return self
                .row("", vec![div().child(line).children(error).into_any_element()])
                .into_any_element();
        }
        let name = self.typed(&self.presets.name, cx);
        let keep = push("Save", Preset::name_problem(&name).is_none(), theme)
            .debug_selector(|| "keep preset".into())
            .on_click(cx.listener(|this, _, _, cx| this.keep_preset(cx)));
        let leave = push("Don’t Save", false, theme)
            .debug_selector(|| "leave preset".into())
            .on_click(cx.listener(|this, _, _, cx| this.names_none(cx)));
        let line = line.child(self.boxed("preset name", &self.presets.name));
        let line = line.child(keep).child(leave);
        let said = match &self.presets.error {
            Some(error) => self.line(error.clone(), true),
            None if self.presets.find(&name).is_some() => {
                self.line("Replaces the preset of that name.", false)
            }
            None => {
                let repository = self.repository_name();
                let words =
                    format!("Kept by Overterm for {repository}, not in it. Branch isn’t kept.");
                self.line(words, false)
            }
        };
        self.row("Name", vec![line.into_any_element(), said.into_any_element()]).into_any_element()
    }
}
