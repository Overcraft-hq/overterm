//! What a scenario reads of the page and presses on it (`Panel::nodes`,
//! `Panel::press`), beside the section and About: the search, every setting
//! shown with its value, the view (UI or JSON) and the draft, each command's
//! key and a clash's question, the themes and the editor.

use gpui::{App, Context, Window};
use overterm_settings::keybindings::COMMANDS;
use overterm_settings::schema::{Kind, Section, spec};
use overterm_settings::search::SearchResults;
use overterm_themes::{ThemeColor, catalog};
use overterm_window::Node;

use crate::json::{self, Mode};
use crate::page::SettingsPage;
use crate::picker::Target;
use crate::rows;
use crate::shortcuts::{self, Answer};

impl SettingsPage {
    pub(crate) fn described(&self, results: &SearchResults<'static>, cx: &App) -> Vec<Node> {
        let mut all = Vec::new();
        all.push(Node::new("field").id("settings.search").text(&self.search_text(cx)));
        let mode = match self.mode {
            Mode::Controls => "UI",
            Mode::Json => "JSON",
        };
        all.push(Node::new("tab").id("settings.mode").text(mode));
        if self.offers_section_reset() && !results.searching() {
            let mut node = Node::new("button").id("settings.resetSection").text("Reset Section…");
            if self.section_reset(self.section, cx).0.is_empty() {
                node = node.state("disabled");
            }
            all.push(node);
        }
        let sections = if results.searching() { results.sections() } else { vec![self.section] };
        let showing_json = self.mode == Mode::Json && !results.searching();
        for section in &sections {
            if showing_json {
                break;
            }
            for group in &results.section(*section).groups {
                for spec in &group.specs {
                    let value = rows::said(spec, self.value(spec.key, cx).as_ref());
                    let words = format!("{} · {value}", spec.title);
                    let mut row =
                        Node::new("row").id(&format!("setting.{}", spec.key)).text(&words);
                    if self.hands.is_set(spec.key, cx) {
                        row = row.state("set");
                    }
                    if let Some(line) = self.follow_line(spec, cx) {
                        let id = format!("settings.follows.{}", spec.key);
                        row = row.child(Node::new("text").id(&id).text(&line));
                    }
                    all.push(row);
                }
            }
        }
        if let Some(draft) = self.draft.as_ref().filter(|_| showing_json) {
            let mut node = Node::new("text").id("settings.json").text(&draft.text(cx));
            node = node.child(
                Node::new("text").id("settings.json.file").text(json::file_name(draft.file)),
            );
            if draft.is_edited(cx) {
                node = node.state("edited");
            }
            if draft.conflict {
                node = node.state("conflict");
            }
            all.push(node);
        }
        if self.asking.is_some() {
            let mut node = Node::new("question").id("settings.draft");
            for words in ["Save", "Discard", "Cancel"] {
                node = node
                    .child(Node::new("button").id(&format!("settings.draft.{words}")).text(words));
            }
            all.push(node);
        }
        let shortcuts = sections.contains(&Section::Shortcuts) && !showing_json;
        if shortcuts {
            let keys = shortcuts::bindings(Some(self.hands.text(crate::File::Keys, cx)));
            if !keys.entries().is_empty() {
                all.push(Node::new("button").id("settings.keys.resetAll").text("Reset All"));
            }
            let commands: Vec<_> = if results.searching() {
                results.commands.clone()
            } else {
                COMMANDS.iter().collect()
            };
            for command in commands {
                let key =
                    keys.key_for(command).map_or_else(|| "—".to_owned(), |it| shortcuts::said(&it));
                let mut row =
                    Node::new("button").id(&format!("settings.key.{}", command.id)).text(&key);
                if self.recording.as_ref().is_some_and(|it| it.command == command.id) {
                    row = row.state("recording");
                }
                if !keys.conflicts(command).is_empty() {
                    row = row.state("conflict");
                }
                all.push(row);
            }
        }
        if let Some(clash) = &self.clash {
            let names: Vec<&str> = clash.holders.clone();
            let words = shortcuts::clash_text(&shortcuts::said(&clash.key), &names);
            let mut node =
                Node::new("question").id(&format!("settings.clash.{}", clash.command)).text(&words);
            for answer in ["Reassign", "Keep Both", "Cancel"] {
                node = node.child(
                    Node::new("button").id(&format!("settings.clash.{answer}")).text(answer),
                );
            }
            all.push(node);
        }
        if sections.contains(&Section::Themes) && !results.searching() {
            all.extend(self.themes_described(cx));
        }
        all.extend(self.picker_node());
        all.extend(self.editing_described(cx));
        all.extend(self.history_described(cx));
        if sections == [Section::Agents] && !showing_json && !results.searching() {
            all.extend(self.agents_described(cx));
        }
        all
    }

    /// Agents' table: a row an agent, its line, each fact a line under it.
    fn agents_described(&self, cx: &App) -> Vec<Node> {
        let rows = self.hands.agents(cx).into_iter().map(|row| {
            let id = format!("settings.agentTable.{}", row.id);
            let mut node = Node::new("row").id(&id).text(&row.line);
            for (label, value) in &row.facts {
                let words = format!("{label}: {value}");
                node = node.child(Node::new("text").id(&format!("{id}.{label}")).text(&words));
            }
            node
        });
        rows.collect()
    }

    /// General's history of the security settings, a row an event shown.
    fn history_described(&self, cx: &App) -> Vec<Node> {
        if !self.shows_history(cx) {
            return Vec::new();
        }
        let mut list = Node::new("list").id("settings.history");
        if self.history.reading.is_none() {
            list = list.state("busy");
        }
        let (shown, _) = self.history_shown();
        for (at, event) in shown.into_iter().enumerate() {
            let words = format!("{} · {} · {} → {}", event.key, event.said(), event.from, event.to);
            let id = format!("settings.history.row.{at}");
            list = list.child(Node::new("row").id(&id).text(&words));
        }
        let mut all = vec![list];
        let problem = self.history.reading.as_ref().and_then(|it| it.problem.as_deref());
        if let Some(problem) = problem {
            all.push(Node::new("text").id("settings.history.problem").text(problem));
        }
        all
    }

    /// The line typed in, why it isn't taken, and a font row's list.
    fn editing_described(&self, cx: &App) -> Vec<Node> {
        let mut all = Vec::new();
        if let Some((key, problem)) = &self.problem {
            all.push(Node::new("text").id(&format!("settings.problem.{key}")).text(problem));
        }
        let Some((key, field)) = &self.editing else { return all };
        let typed = field.read(cx).text().to_owned();
        all.push(Node::new("field").id(&format!("settings.editing.{key}")).text(&typed));
        if spec(key).is_some_and(crate::fonts::is_font) {
            let node = match self.fonts_matching(&typed) {
                Some((shown, _)) => Node::new("list").id("settings.fonts").text(&shown.join("\n")),
                None => Node::new("list").id("settings.fonts").state("busy"),
            };
            all.push(node);
        }
        all
    }

    fn themes_described(&self, cx: &App) -> Vec<Node> {
        let mut all = Vec::new();
        if let Some(edit) = &self.yours.editing {
            let name = edit.name.read(cx).text().to_owned();
            all.push(Node::new("panel").id("theme.editor").text(&name));
        }
        let Some(entries) = &self.gallery.entries else { return all };
        let now = self.theme_now(cx);
        let search = self.gallery.field.read(cx).text();
        for entry in catalog::filter(entries, search, self.gallery.showing) {
            let name = &entry.theme.name;
            let mut node = Node::new("row").id(&format!("theme.{name}")).text(name);
            if *name == now {
                node = node.state("selected");
            }
            all.push(node);
        }
        if let Some(back) = self.back_to(cx) {
            let words = overterm_themes::gallery::ThemeHistory::back_title(&back);
            all.push(Node::new("button").id("settings.theme.back").text(&words));
        }
        if let Some(problem) = &self.yours.problem {
            all.push(Node::new("text").id("theme.problem").text(problem));
        }
        all
    }

    fn search_text(&self, cx: &App) -> String {
        self.place(cx).1.to_owned()
    }

    /// A press a scenario makes by a node's id; None where it isn't the page's.
    pub(crate) fn press_described(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Result<(), String>> {
        if let Some(key) = id.strip_prefix("setting.") {
            let Some(spec) = spec(key) else { return Some(Err(format!("no setting is {key}"))) };
            let on = self.value(spec.key, cx).and_then(|it| it.as_bool());
            return Some(match on {
                Some(_) => {
                    self.toggle(spec.key, cx);
                    Ok(())
                }
                None => Err(format!("{key} isn't turned with a press")),
            });
        }
        if let Some(key) = id.strip_prefix("settings.colour.") {
            let Some(spec) = spec(key).filter(|it| matches!(it.kind, Kind::Color)) else {
                return Some(Err(format!("no colour setting is {key}")));
            };
            let now = self.value(spec.key, cx);
            let now = now.as_ref().and_then(|it| it.as_str()).and_then(ThemeColor::parse);
            self.open_picker(Target::Setting(spec.key), now, cx);
            return Some(Ok(()));
        }
        if let Some(key) = id.strip_prefix("settings.edit.") {
            let Some(spec) = spec(key).filter(|it| rows::control(it) == rows::Control::Typed)
            else {
                return Some(Err(format!("no setting typed in a line is {key}")));
            };
            self.begin_edit(spec.key, window, cx);
            return Some(Ok(()));
        }
        if let Some(family) = id.strip_prefix("settings.font.") {
            let Some((key, _)) =
                self.editing.clone().filter(|it| spec(it.0).is_some_and(crate::fonts::is_font))
            else {
                return Some(Err("no font row is typed in".into()));
            };
            self.pick_font(key, family, window, cx);
            return Some(Ok(()));
        }
        if let Some(name) = id.strip_prefix("settings.picker.swatch.") {
            return Some(self.pick_swatch(name, cx));
        }
        if id == "settings.picker.done" {
            self.close_picker(cx);
            return Some(Ok(()));
        }
        if let Some(command) = id.strip_prefix("settings.key.") {
            let Some(command) = overterm_settings::keybindings::command(command) else {
                return Some(Err(format!("no command is {command}")));
            };
            self.begin_recording(command.id, window, cx);
            return Some(Ok(()));
        }
        let answered = match id {
            "settings.mode.json" => {
                self.show_json(cx);
                return Some(Ok(()));
            }
            "settings.keys.resetAll" => {
                self.reset_all_keys(cx);
                return Some(Ok(()));
            }
            "settings.resetSection" => {
                if self.section_reset(self.section, cx).0.is_empty() {
                    return Some(Err("every setting here is at its default".into()));
                }
                self.ask_section_reset(window, cx);
                return Some(Ok(()));
            }
            "settings.mode.ui" => {
                self.show_controls(cx);
                return Some(Ok(()));
            }
            "settings.json.save" => {
                self.save_json(None, cx);
                return Some(Ok(()));
            }
            "settings.json.revert" => {
                self.revert_json(window, cx);
                return Some(Ok(()));
            }
            "settings.clash.Reassign" => Some(Answer::Reassign),
            "settings.clash.Keep Both" => Some(Answer::KeepBoth),
            "settings.clash.Cancel" => Some(Answer::Cancel),
            _ => None,
        };
        if let Some(answer) = answered {
            if self.clash.is_none() {
                return Some(Err("nothing is asked".into()));
            }
            self.answer_clash(answer, cx);
            return Some(Ok(()));
        }
        let draft = match id {
            "settings.draft.Save" => Some(json::Answer::Save),
            "settings.draft.Discard" => Some(json::Answer::Discard),
            "settings.draft.Cancel" => Some(json::Answer::Cancel),
            _ => None,
        };
        if let Some(answer) = draft {
            self.answer_draft(answer, cx);
            return Some(Ok(()));
        }
        if let Some(name) = id.strip_prefix("theme.") {
            let known = self
                .gallery
                .entries
                .as_ref()
                .is_some_and(|it| it.iter().any(|it| it.theme.name == name));
            if !known {
                return Some(Err(format!("no theme is shown called {name}")));
            }
            let name = name.to_owned();
            self.pick_theme(&name, cx);
            return Some(Ok(()));
        }
        if id == "settings.theme.back" {
            let back = self.back_to(cx);
            let Some(back) = back else {
                return Some(Err("there is nothing to go back to".into()));
            };
            self.pick_theme(&back, cx);
            return Some(Ok(()));
        }
        None
    }
}
