//! Keyboard Shortcuts: every command with its key on this system, a key
//! recorded with a press (Swift's `ShortcutsSettings`, `ShortcutRow` and
//! `KeyRecorder`). What is written is `overterm-settings`' `Keybindings`,
//! over keybindings.json's text as the app last read it; the whole file goes
//! back through [`Hands::save`](crate::Hands::save).
//!
//! - **A press on a key records the next one**, before any binding or menu
//!   hears it: Esc leaves it as it was, ⌫ or ⌦ takes the key away. A key
//!   needs ⌘, ⌃ or ⌥ — or is an F key — or it is not taken.
//! - **A key another command has is asked about** in the row before anything
//!   is written: Reassign takes it from them, Keep Both binds it beside them,
//!   Cancel writes nothing.
//! - A key someone chose that another command shares is said in the row.

use gpui::accesskit::Role;
use gpui::{
    App, Context, Div, FontWeight, Keystroke, KeystrokeEvent, SharedString, Subscription, Window,
    div, prelude::*, px,
};
use overterm_settings::keybindings::{Command, GROUPS, KeyFile, Keybindings, System};
use overterm_settings::keys::KeyCombo;

use crate::page::{SettingsPage, named};

/// keybindings.json's text in memory; what a change would write is kept.
#[derive(Default)]
pub(crate) struct InMemory {
    text: Option<String>,
    pub(crate) written: Option<String>,
}

impl KeyFile for InMemory {
    fn read(&self) -> Option<String> {
        self.written.clone().or_else(|| self.text.clone())
    }

    fn write(&mut self, text: &str) -> bool {
        self.written = Some(text.to_owned());
        true
    }
}

/// The keys as the file has them, on this system. Ghostty's own defaults for
/// the terminal's commands are not known here: such a command shows the key
/// the person gave it, or none.
pub(crate) fn bindings(text: Option<String>) -> Keybindings<InMemory> {
    Keybindings::load_on(System::current(), InMemory { text, written: None }, |_| None)
}

/// What a press in the recorder is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Pressed {
    /// Esc alone: as it was.
    Cancel,
    /// ⌫ or ⌦ alone: no key.
    Clear,
    Key(KeyCombo),
    /// Not one a command can have: no ⌘, ⌃ or ⌥, or no key the file can say.
    Refused,
}

/// A press as the recorder takes it (Swift's `KeyRecorderView.take`). The
/// system's key (⌘, the Windows key, Super) is the file's `cmd`.
pub(crate) fn pressed(keystroke: &Keystroke) -> Pressed {
    let held = keystroke.modifiers;
    let plain = !(held.control || held.alt || held.shift || held.platform);
    match keystroke.key.as_str() {
        "escape" if plain => return Pressed::Cancel,
        "backspace" | "delete" if plain => return Pressed::Clear,
        _ => {}
    }
    let combo = KeyCombo {
        control: held.control,
        option: held.alt,
        shift: held.shift,
        command: held.platform,
        key: keystroke.key.to_lowercase(),
    };
    let is_function_key = combo.key.len() > 1 && combo.key.starts_with('f');
    match KeyCombo::parse(&combo.text()) {
        Some(combo) if combo.command || combo.control || combo.option || is_function_key => {
            Pressed::Key(combo)
        }
        _ => Pressed::Refused,
    }
}

/// "⌘T is already New Tab": the row's question (Swift's `clashText`).
pub(crate) fn clash_text(key: &str, holders: &[&str]) -> String {
    let names = match holders {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [one, two] => format!("{one} and {two}"),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    };
    format!("{key} is already {names}")
}

/// A key as the page says it, on this system.
pub(crate) fn said(key: &KeyCombo) -> String {
    key.display_on(System::current())
}

/// A key recorded that other commands have, asked about in its row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Clash {
    pub command: &'static str,
    pub key: KeyCombo,
    pub holders: Vec<&'static str>,
}

/// The row's answer to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    Reassign,
    KeepBoth,
    Cancel,
}

/// The command whose key is being recorded, and the presses taken for it.
pub(crate) struct Recording {
    pub command: &'static str,
    /// The last press wasn't one a command can have.
    pub refused: bool,
    _presses: Subscription,
}

impl SettingsPage {
    fn keys(&self, cx: &App) -> Keybindings<InMemory> {
        bindings(Some(self.hands.text(crate::File::Keys, cx)))
    }

    /// What a change to them wrote, to the file.
    fn write_keys(&self, keys: Keybindings<InMemory>, cx: &mut Context<Self>) {
        if let Some(text) = keys.file().written.clone() {
            self.hands.save(crate::File::Keys, text, cx).detach();
        }
        cx.notify();
    }

    /// The next press is `command`'s key, before anything else hears it.
    pub(crate) fn begin_recording(
        &mut self,
        command: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.weak_entity();
        let window_id = window.window_handle().window_id();
        let presses = cx.intercept_keystrokes(move |event: &KeystrokeEvent, window, cx| {
            if window.window_handle().window_id() != window_id {
                return;
            }
            let taken = this.update(cx, |this, cx| this.take_press(&event.keystroke, cx));
            if matches!(taken, Ok(true)) {
                cx.stop_propagation();
            }
        });
        self.clash = None;
        self.recording = Some(Recording { command, refused: false, _presses: presses });
        cx.notify();
    }

    /// A press while recording: true when it was the recorder's.
    pub(crate) fn take_press(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) -> bool {
        let Some(recording) = &mut self.recording else { return false };
        let command = recording.command;
        match pressed(keystroke) {
            Pressed::Cancel => self.recording = None,
            Pressed::Clear => {
                self.recording = None;
                self.clash = None;
                if let Some(command) = overterm_settings::keybindings::command(command) {
                    let mut keys = self.keys(cx);
                    keys.set(command, None);
                    self.write_keys(keys, cx);
                }
            }
            Pressed::Key(key) => {
                self.recording = None;
                self.record(command, key, cx);
            }
            Pressed::Refused => recording.refused = true,
        }
        cx.notify();
        true
    }

    pub(crate) fn stop_recording(&mut self, cx: &mut Context<Self>) {
        if self.recording.take().is_some() {
            cx.notify();
        }
    }

    /// A key recorded: written at once unless another command has it, then
    /// asked in the row.
    pub(crate) fn record(&mut self, id: &'static str, key: KeyCombo, cx: &mut Context<Self>) {
        let Some(command) = overterm_settings::keybindings::command(id) else { return };
        let mut keys = self.keys(cx);
        let holders = keys.holders(&key, command);
        if holders.is_empty() || keys.key_for(command).as_ref() == Some(&key) {
            self.clash = None;
            keys.set(command, Some(&key));
            self.write_keys(keys, cx);
            return;
        }
        let holders = holders.iter().map(|it| it.id).collect();
        self.clash = Some(Clash { command: id, key, holders });
        cx.notify();
    }

    /// The row's answer. Reassign takes the key only from those it named: the
    /// file read again since and others holding it now, they are asked
    /// about first.
    pub(crate) fn answer_clash(&mut self, answer: Answer, cx: &mut Context<Self>) {
        let Some(clash) = self.clash.take() else { return };
        let Some(command) = overterm_settings::keybindings::command(clash.command) else { return };
        let mut keys = self.keys(cx);
        match answer {
            Answer::Reassign => {
                let now = keys.holders(&clash.key, command);
                let mut named: Vec<_> = now.iter().map(|it| it.id).collect();
                let mut asked = clash.holders.clone();
                named.sort_unstable();
                asked.sort_unstable();
                if named != asked {
                    return self.record(clash.command, clash.key, cx);
                }
                keys.reassign(command, &clash.key, &now);
            }
            Answer::KeepBoth => keys.set(command, Some(&clash.key)),
            Answer::Cancel => return cx.notify(),
        }
        self.write_keys(keys, cx);
    }

    /// Back to the key it ships with.
    pub(crate) fn reset_key(&mut self, id: &'static str, cx: &mut Context<Self>) {
        let Some(command) = overterm_settings::keybindings::command(id) else { return };
        let mut keys = self.keys(cx);
        keys.reset(command);
        self.write_keys(keys, cx);
    }

    pub(crate) fn reset_all_keys(&mut self, cx: &mut Context<Self>) {
        let mut keys = self.keys(cx);
        keys.reset_all();
        self.write_keys(keys, cx);
    }

    // Drawing.

    pub(crate) fn shortcuts(&self, commands: &[&'static Command], cx: &Context<Self>) -> Div {
        let theme = self.theme;
        let keys = self.keys(cx);
        let groups = GROUPS.iter().filter_map(|group| {
            let rows: Vec<_> = commands
                .iter()
                .filter(|it| it.group == *group)
                .map(|command| self.shortcut(command, &keys, cx))
                .collect();
            (!rows.is_empty()).then(|| {
                let title = div().pt(px(10.0)).pb(px(4.0)).text_size(px(11.0));
                let title = title.text_color(theme.text2).font_weight(FontWeight::SEMIBOLD);
                div().flex().flex_col().child(title.child(group.to_uppercase())).children(rows)
            })
        });
        let open = self
            .button("keybindings.json", "Open keybindings.json")
            .on_click(cx.listener(|this, _, window, cx| this.open(crate::File::Keys, window, cx)));
        let reset_all = (!keys.entries().is_empty()).then(|| {
            self.button("reset all keys", "Reset All")
                .on_click(cx.listener(|this, _, _, cx| this.reset_all_keys(cx)))
        });
        let how = if cfg!(target_os = "macos") {
            "Click a shortcut, then press the keys. Esc cancels; ⌫ removes it."
        } else {
            "Click a shortcut, then press the keys. Esc cancels; Backspace removes it."
        };
        let note = div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .pb(px(6.0))
            .child(div().flex_1().child(self.small(how)))
            .children(reset_all)
            .child(open);
        let problems = keys
            .problems()
            .iter()
            .map(|it| div().text_size(px(11.0)).text_color(theme.orange_text).child(it.clone()));
        div().flex().flex_col().child(note).children(problems).children(groups)
    }

    fn shortcut(
        &self,
        command: &'static Command,
        keys: &Keybindings<InMemory>,
        cx: &Context<Self>,
    ) -> Div {
        let theme = self.theme;
        let id = command.id;
        let key = keys.key_for(command);
        let is_changed = keys.is_changed(command);
        let clashes = keys.conflicts(command);
        let steps: Vec<String> = keys
            .sequences()
            .into_iter()
            .filter(|it| it.command == id)
            .map(|it| it.sequence.display_on(System::current()))
            .collect();
        let default_two = keys.default_sequence(command).map(|it| it.display_on(System::current()));
        let steps = steps.into_iter().chain(default_two).collect::<Vec<_>>();
        let also = (!steps.is_empty()).then(|| self.small(format!("Also {}", steps.join(", "))));
        let clashing = (!clashes.is_empty()).then(|| {
            let names: Vec<_> = clashes.iter().map(|it| it.title).collect();
            div()
                .id(named("conflict", id))
                .text_size(px(11.0))
                .text_color(theme.orange_text)
                .child(format!("⚠ Also {} — the first one in the menus wins", names.join(", ")))
        });
        let words = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(2.0))
            .child(div().child(command.title))
            .child(self.small(id))
            .children(also)
            .children(clashing);
        let recording = self.recording.as_ref().filter(|it| it.command == id);
        let control = match recording {
            Some(recording) => {
                let words = if recording.refused {
                    if cfg!(target_os = "macos") {
                        "Needs ⌘, ⌃ or ⌥…"
                    } else {
                        "Needs Ctrl, Alt or Super…"
                    }
                } else {
                    "Press the keys…"
                };
                div()
                    .id(named("recording", id))
                    .role(Role::Button)
                    .aria_label(SharedString::from(format!(
                        "Recording the key of {}",
                        command.title
                    )))
                    .flex_none()
                    .min_w(px(150.0))
                    .px(px(9.0))
                    .py(px(3.0))
                    .rounded(px(6.0))
                    .bg(theme.accent.opacity(0.25))
                    .text_size(px(11.5))
                    .child(words)
                    .on_click(cx.listener(|this, _, _, cx| this.stop_recording(cx)))
            }
            None => {
                let shown = key.as_ref().map_or_else(|| "—".to_owned(), said);
                let border = if is_changed { theme.accent.opacity(0.7) } else { theme.border };
                div()
                    .id(named("key", id))
                    .role(Role::Button)
                    .aria_label(SharedString::from(format!("{}: {shown}", command.title)))
                    .debug_selector(move || format!("key {id}"))
                    .flex_none()
                    .min_w(px(70.0))
                    .px(px(9.0))
                    .py(px(3.0))
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(border)
                    .bg(theme.row_selected)
                    .text_size(px(11.5))
                    .when(key.is_none(), |it| it.text_color(theme.text3))
                    .hover(move |it| it.bg(theme.row_hovered))
                    .child(shown)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.begin_recording(id, window, cx);
                    }))
            }
        };
        let reset = is_changed.then(|| {
            let back = keys.default_key(command).map_or_else(|| "none".to_owned(), |it| said(&it));
            self.button(named("reset key", id), "Reset")
                .aria_label(SharedString::from(format!("Back to {back}")))
                .on_click(cx.listener(move |this, _, _, cx| this.reset_key(id, cx)))
        });
        let row = div()
            .flex()
            .items_start()
            .gap(px(12.0))
            .py(px(6.0))
            .child(words)
            .child(control)
            .children(reset);
        let question = self.clash.as_ref().filter(|it| it.command == id).map(|clash| {
            let names: Vec<_> = clash
                .holders
                .iter()
                .map(|it| overterm_settings::keybindings::command(it).map_or(*it, |it| it.title))
                .collect();
            let answer = |words: &'static str, answer: Answer| {
                self.button(named(words, id), words)
                    .on_click(cx.listener(move |this, _, _, cx| this.answer_clash(answer, cx)))
            };
            div()
                .id(named("clash", id))
                .flex()
                .items_center()
                .gap(px(8.0))
                .pb(px(6.0))
                .child(
                    div()
                        .flex_1()
                        .text_color(theme.orange_text)
                        .child(format!("⚠ {}", clash_text(&said(&clash.key), &names))),
                )
                .child(answer("Reassign", Answer::Reassign))
                .child(answer("Keep Both", Answer::KeepBoth))
                .child(answer("Cancel", Answer::Cancel))
        });
        div()
            .flex()
            .flex_col()
            .border_b_1()
            .border_color(theme.border)
            .child(row)
            .children(question)
    }
}
