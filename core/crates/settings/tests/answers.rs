//! Reading and editing against what Swift's `SettingsJSON` answered
//! (`Tests/Answers/settings`, `SettingsAnswerTests`).

use overterm_answers::text;
use overterm_settings::{edit, read};
use serde_json::{Value, json};

/// A number as Foundation writes it: a whole one without its point.
fn as_swift(value: Value) -> Value {
    match value {
        Value::Number(number) => match number.as_f64() {
            Some(float) if number.is_f64() && float.fract() == 0.0 && float.abs() < 9.0e15 => {
                json!(float as i64)
            }
            _ => Value::Number(number),
        },
        Value::Array(items) => Value::Array(items.into_iter().map(as_swift).collect()),
        Value::Object(object) => {
            Value::Object(object.into_iter().map(|(key, value)| (key, as_swift(value))).collect())
        }
        other => other,
    }
}

#[test]
fn a_file_is_read_as_json5() {
    overterm_answers::load("settings", "read").check(|input| {
        let file = text(input, "text");
        json!({
            "object": read::object(file).map_or_else(|_| json!({"error": true}), |it| as_swift(Value::Object(it))),
            "array": read::array(file).map_or_else(|_| json!({"error": true}), |it| as_swift(Value::Array(it))),
        })
    });
}

#[test]
fn a_value_is_changed_on_its_line() {
    overterm_answers::load("settings", "edit-in-place").check(|input| {
        let members: Option<Vec<(String, String)>> = input.get("members").map(|members| {
            members
                .as_array()
                .expect("a list")
                .iter()
                .map(|pair| {
                    let pair = pair.as_array().expect("a pair");
                    (
                        pair[0].as_str().expect("a name").to_owned(),
                        pair[1].as_str().expect("json").to_owned(),
                    )
                })
                .collect()
        });
        let json = input.get("json").and_then(Value::as_str);
        json!(edit::setting(text(input, "text"), text(input, "key"), json, members.as_deref()))
    });
}

#[test]
fn a_garbled_file_is_still_read_and_edited() {
    let read_cases = overterm_answers::load("settings", "read");
    read_cases
        .survives("text", 128, |text| (read::object(text).is_ok(), read::array(text).is_ok()));
    let edits = overterm_answers::load("settings", "edit-in-place");
    edits.survives("text", 128, |text| edit::setting(text, "a", Some("1"), None));
    edits.survives("text", 128, |text| edit::setting(text, "kubernetes.agentWrites", None, None));
    let members = [("a".to_owned(), "\"a\"".to_owned())];
    edits.survives("text", 128, |text| {
        edit::setting(text, "kubernetes.contexts", Some("{}"), Some(&members))
    });
}

mod schema {
    use overterm_answers::text;
    use overterm_settings::keys::{self, KeyCombo};
    use overterm_settings::schema::{self, Choice, Field, Kind, SPECS, Source};
    use overterm_settings::value::Value;
    use serde_json::{Map, Value as Json, json};

    fn choices(choices: &[Choice]) -> Json {
        Json::Array(
            choices
                .iter()
                .map(|choice| {
                    let mut out = json!({"value": choice.value, "label": choice.label});
                    if let Some(toggle) = choice.toggle {
                        out["toggle"] = json!(toggle);
                    }
                    out
                })
                .collect(),
        )
    }

    fn fields(fields: &[Field]) -> Json {
        Json::Array(
            fields
                .iter()
                .map(|field| {
                    let mut out = json!({"name": field.name, "kind": kind(&field.kind), "required": field.required});
                    if let Some(help) = field.help {
                        out["help"] = json!(help);
                    }
                    out
                })
                .collect(),
        )
    }

    fn kind(kind: &Kind) -> Json {
        match kind {
            Kind::Toggle => json!({"type": "toggle"}),
            Kind::Choice(options) => json!({"type": "choice", "options": choices(options)}),
            Kind::DynamicChoice(source) => json!({"type": "dynamicChoice", "source": match source {
                Source::Themes => "themes",
                Source::MonospacedFonts => "monospacedFonts",
            }}),
            Kind::Integer { min, max, step, unit } => {
                json!({"type": "integer", "min": min, "max": max, "step": step, "unit": unit})
            }
            Kind::Number { min, max, step } => {
                super::as_swift(json!({"type": "number", "min": min, "max": max, "step": step}))
            }
            Kind::Text { placeholder, monospaced } => {
                json!({"type": "text", "placeholder": placeholder, "monospaced": monospaced})
            }
            Kind::Color => json!({"type": "color"}),
            Kind::Shortcut => json!({"type": "shortcut"}),
            Kind::File(types) => json!({"type": "file", "types": types}),
            Kind::Lines { placeholder } => json!({"type": "lines", "placeholder": placeholder}),
            Kind::Order(options) => json!({"type": "order", "options": choices(options)}),
            Kind::List { placeholder } => json!({"type": "list", "placeholder": placeholder}),
            Kind::Entries { noun, fields: entries } => {
                json!({"type": "entries", "noun": noun, "fields": fields(entries)})
            }
            Kind::Records(records) => json!({"type": "records", "fields": fields(records)}),
        }
    }

    #[test]
    fn every_setting() {
        let answers = overterm_answers::load("settings", "schema");
        assert_eq!(answers.cases().len(), SPECS.len(), "as many settings as Swift has");
        answers.check(|input| {
            let Some(spec) = schema::spec(text(input, "key")) else { return Json::Null };
            let mut out = Map::new();
            out.insert("section".into(), json!(spec.section.id()));
            out.insert("group".into(), json!(spec.group));
            out.insert("title".into(), json!(spec.title));
            out.insert("kind".into(), kind(&spec.kind));
            out.insert("default".into(), json!(spec.default));
            out.insert("held".into(), json!(spec.held));
            // Here an empty one is no vault, and in Swift the folder in iCloud.
            let is_own = spec.key == "notes.vaultPath";
            if is_own {
                assert!(spec.help.is_some_and(|it| it.starts_with("Empty: no vault.")));
            }
            let swift = "Empty: “Overterm Notes” in iCloud Drive. An Obsidian vault's folder (the Notes panel lists the ones Obsidian knows) uses it as it is.";
            if let Some(help) = if is_own { Some(swift) } else { spec.help } {
                out.insert("help".into(), json!(help));
            }
            if let Some(ghostty) = spec.ghostty {
                out.insert("ghostty".into(), json!(ghostty));
            }
            if let Some(requires) = spec.requires {
                out.insert("requires".into(), json!(requires));
            }
            if let Some((title, id)) = spec.help_command {
                out.insert("helpCommand".into(), json!({"title": title, "id": id}));
            }
            if let Some(allowed) = spec.allowed_items {
                out.insert("allowedItems".into(), json!(allowed));
            }
            Json::Object(out)
        });
    }

    #[test]
    fn what_each_setting_says_of_a_value() {
        let probes: Vec<(&str, Value)> = [
            "true",
            "3",
            "-1",
            "0.5",
            "\"current\"",
            "\"\"",
            "[\"files\"]",
            "[]",
            "{\"prod\":{\"class\":\"production\"}}",
        ]
        .iter()
        .map(|text| {
            (*text, Value::from_json(&serde_json::from_str(text).expect("json")).expect("a value"))
        })
        .collect();
        overterm_answers::load("settings", "problems").check(|input| {
            let Some(spec) = schema::spec(text(input, "key")) else { return Json::Null };
            let mut out = Map::new();
            for (name, value) in &probes {
                out.insert((*name).into(), json!(spec.problem(value)));
            }
            if let Some(value) = spec.default_value() {
                out.insert("default".into(), json!(spec.problem(&value)));
            }
            Json::Object(out)
        });
    }

    #[test]
    fn a_value_read_and_written() {
        overterm_answers::load("settings", "values").check(|input| {
            let parsed: Option<Json> = serde_json::from_str(text(input, "json")).ok();
            let Some(value) = parsed.as_ref().and_then(Value::from_json) else { return Json::Null };
            let shape = match value {
                Value::Bool(_) => "bool",
                Value::Int(_) => "int",
                Value::Double(_) => "double",
                Value::String(_) => "string",
                Value::List(_) => "list",
                Value::Entries(_) => "entries",
                Value::Records(_) => "records",
            };
            let members = value.members().map(|members| {
                members.into_iter().map(|(name, json)| vec![name, json]).collect::<Vec<_>>()
            });
            json!({"kind": shape, "written": value.json(), "members": members})
        });
    }

    #[test]
    fn a_key_read_and_written() {
        let answers = overterm_answers::load("settings", "key-combo");
        answers.check(|input| match KeyCombo::parse(text(input, "text")) {
            None => Json::Null,
            Some(combo) => json!({
                "text": combo.text(),
                "display": combo.display(),
                "ghostty": combo.ghostty(),
                "hasKeyCode": combo.has_key_code(),
                "refusedAsHotKey": keys::refuses_hot_key(&combo),
            }),
        });
        answers.survives("text", 128, KeyCombo::parse);
    }
}

mod store {
    use std::collections::BTreeMap;

    use overterm_answers::text;
    use overterm_settings::held::{BannerSummary, banner_lines};
    use overterm_settings::store::{Files, Store};
    use overterm_settings::value::Value;
    use overterm_settings::visible;
    use serde_json::{Map, Value as Json, json};

    #[derive(Default)]
    struct Memory {
        settings: Option<String>,
        confirmed: Option<String>,
    }

    impl Files for Memory {
        fn settings(&self) -> Option<String> {
            self.settings.clone()
        }
        fn write_settings(&mut self, text: &str) -> bool {
            self.settings = Some(text.to_owned());
            true
        }
        fn confirmed(&self) -> Option<String> {
            self.confirmed.clone()
        }
        fn write_confirmed(&mut self, text: &str) {
            self.confirmed = Some(text.to_owned());
        }
    }

    fn json_value(json: &str) -> Option<Value> {
        Value::from_json(&serde_json::from_str(json).ok()?)
    }

    fn opt_json(value: Option<&Value>) -> Json {
        value.map_or(Json::Null, |value| json!(value.json()))
    }

    fn snapshot(store: Option<&Store<Memory>>, files: Option<&Memory>, watched: &[String]) -> Json {
        let Some(store) = store else {
            let files = files.expect("the files");
            return json!({"file": files.settings, "confirmed": files.confirmed});
        };
        let mut values = Map::new();
        let mut file_values = Map::new();
        for key in watched {
            values.insert(key.clone(), opt_json(store.value(key).as_ref()));
            file_values.insert(key.clone(), opt_json(store.file_value(key).as_ref()));
        }
        let mut held = Map::new();
        for (key, change) in store.held() {
            let lines: Vec<Json> =
                change.lines().into_iter().map(|line| json!([line.text, line.widens])).collect();
            held.insert(
                key.clone(),
                json!({
                    "current": opt_json(change.current.as_ref()),
                    "proposed": opt_json(change.proposed.as_ref()),
                    "before": opt_json(change.before.as_ref()),
                    "written": opt_json(change.written.as_ref()),
                    "lines": lines,
                }),
            );
        }
        let lines = banner_lines(store.held().values());
        let summary = BannerSummary::new(&lines);
        json!({
            "values": values,
            "fileValues": file_values,
            "held": held,
            "problems": store.problems(),
            "file": store.files().settings,
            "confirmed": store.files().confirmed,
            "banner": {
                "lines": lines,
                "shown": summary.shown,
                "hidden": summary.hidden,
                "cut": summary.cut,
                "keepInBanner": summary.keep_in_banner(),
            },
        })
    }

    /// The words after "until it does:" are Foundation's own, a JSON reader's
    /// error, which Rust's reader can't say alike: taken out of both.
    fn without_readers_words(value: Json) -> Json {
        const PARSE: &str = "settings.json doesn't parse, so none of it applies until it does: ";
        match value {
            Json::String(text) if text.starts_with(PARSE) => json!(format!("{PARSE}…")),
            Json::Array(items) => {
                Json::Array(items.into_iter().map(without_readers_words).collect())
            }
            Json::Object(object) => Json::Object(
                object
                    .into_iter()
                    .map(|(key, value)| (key, without_readers_words(value)))
                    .collect(),
            ),
            other => other,
        }
    }

    #[test]
    fn the_stores_scenarios() {
        overterm_answers::load("settings", "store").check_normalized(
            without_readers_words,
            |input| {
                let watched = overterm_answers::texts(input, "watched");
                let mut files = Some(Memory {
                    settings: input["file"].as_str().map(str::to_owned),
                    confirmed: None,
                });
                let mut store: Option<Store<Memory>> = None;
                let mut snapshots = Vec::new();
                for step in input["steps"].as_array().expect("steps") {
                    if step.get("launch").is_some() {
                        let taken = files
                            .take()
                            .or_else(|| store.take().map(Store::into_files))
                            .expect("the files");
                        store = Some(Store::launch(taken));
                    } else if let Some(text) = step.get("write").and_then(Json::as_str) {
                        match store.as_mut() {
                            Some(store) => {
                                store.files_mut().settings = Some(text.to_owned());
                                store.reload();
                            }
                            None => {
                                files.as_mut().expect("the files").settings = Some(text.to_owned())
                            }
                        }
                    } else if let Some(text) = step.get("confirmed").and_then(Json::as_str) {
                        match store.as_mut() {
                            Some(store) => store.files_mut().confirmed = Some(text.to_owned()),
                            None => {
                                files.as_mut().expect("the files").confirmed = Some(text.to_owned())
                            }
                        }
                    } else if let Some(store) = store.as_mut() {
                        if let Some(key) = step.get("set").and_then(Json::as_str) {
                            store.set(key, step["json"].as_str().and_then(json_value));
                        } else if let Some(keys) = step.get("reset") {
                            let keys = overterm_answers::texts(&json!({"keys": keys}), "keys");
                            store.reset(&keys.iter().map(String::as_str).collect::<Vec<_>>());
                        } else if let Some(text) = step.get("save").and_then(Json::as_str) {
                            store.save(text);
                        } else if step.get("keep").is_some() {
                            let held: BTreeMap<_, _> = store.held().clone();
                            store.keep(&held);
                        } else if step.get("revert").is_some() {
                            let held: BTreeMap<_, _> = store.held().clone();
                            store.revert(&held);
                        }
                    }
                    snapshots.push(snapshot(store.as_ref(), files.as_ref(), &watched));
                }
                Json::Array(snapshots)
            },
        );
    }

    #[test]
    fn visible_text() {
        overterm_answers::load("settings", "visible-text")
            .check(|input| json!(visible::displayed(text(input, "text"))));
    }
}

mod keybindings {
    use std::collections::HashMap;

    use overterm_answers::text;
    use overterm_settings::keybindings::{COMMANDS, KeyFile, Keybindings, command};
    use overterm_settings::keys::{KeyCombo, KeySequence};
    use serde_json::{Map, Value as Json, json};

    struct Memory(Option<String>);

    impl KeyFile for Memory {
        fn read(&self) -> Option<String> {
            self.0.clone()
        }
        fn write(&mut self, text: &str) -> bool {
            self.0 = Some(text.to_owned());
            true
        }
    }

    #[test]
    fn every_command() {
        let answers = overterm_answers::load("settings", "commands");
        assert_eq!(answers.cases().len(), COMMANDS.len(), "as many commands as Swift has");
        answers.check(|input| {
            let Some(command) = command(text(input, "id")) else { return Json::Null };
            json!({
                "title": command.title,
                "group": command.group,
                "key": command.key,
                "ghostty": command.ghostty,
                "menu": command.menu,
                "editor": command.editor,
                "browser": command.browser,
            })
        });
    }

    #[test]
    fn two_step_keys() {
        overterm_answers::load("settings", "key-sequence").check(|input| match KeySequence::parse(text(input, "text")) {
            None => Json::Null,
            Some(sequence) => json!({"text": sequence.text(), "display": sequence.display(), "refusal": sequence.refusal()}),
        });
    }

    fn snapshot(keys: &Keybindings<Memory>) -> Json {
        let mut changed = Map::new();
        let mut conflicts = Map::new();
        for command in COMMANDS {
            if keys.is_changed(command) {
                changed
                    .insert(command.id.into(), json!(keys.key_for(command).map(|key| key.text())));
            }
            let clashes: Vec<&str> = keys.conflicts(command).iter().map(|other| other.id).collect();
            if !clashes.is_empty() {
                conflicts.insert(command.id.into(), json!(clashes));
            }
        }
        let mut defaults = Map::new();
        for command in COMMANDS.iter().filter(|command| command.ghostty.is_some()) {
            defaults
                .insert(command.id.into(), json!(keys.default_key(command).map(|key| key.text())));
        }
        let sequences: Vec<Json> = keys
            .sequences()
            .into_iter()
            .map(|it| json!([it.sequence.text(), it.command]))
            .collect();
        json!({
            "problems": keys.problems(),
            "file": keys.file().0,
            "changed": changed,
            "conflicts": conflicts,
            "defaults": defaults,
            "ghosttyLines": keys.ghostty_lines(),
            "sequences": sequences,
        })
    }

    /// The words after "until it does:" are Foundation's own: taken out of both.
    fn without_readers_words(value: Json) -> Json {
        const PARSE: &str =
            "keybindings.json doesn't parse, so the shortcuts stay as they were until it does: ";
        match value {
            Json::String(text) if text.starts_with(PARSE) => json!(format!("{PARSE}…")),
            Json::Array(items) => {
                Json::Array(items.into_iter().map(without_readers_words).collect())
            }
            Json::Object(object) => Json::Object(
                object
                    .into_iter()
                    .map(|(key, value)| (key, without_readers_words(value)))
                    .collect(),
            ),
            other => other,
        }
    }

    #[test]
    fn the_files_answers() {
        overterm_answers::load("settings", "keybindings").check_normalized(
            without_readers_words,
            |input| {
                let defaults: HashMap<String, String> = input["ghosttyDefaults"]
                    .as_object()
                    .expect("defaults")
                    .iter()
                    .map(|(action, key)| (action.clone(), key.as_str().expect("a key").to_owned()))
                    .collect();
                let file = Memory(input["file"].as_str().map(str::to_owned));
                let mut keys = Keybindings::load(file, move |action| {
                    defaults.get(action).and_then(|key| KeyCombo::parse(key))
                });
                let mut snapshots = vec![snapshot(&keys)];
                for step in input["steps"].as_array().expect("steps") {
                    if let Some(text) = step.get("save").and_then(Json::as_str) {
                        keys.save(text);
                    } else if let Some(id) = step.get("set").and_then(Json::as_str) {
                        let key = step["key"].as_str().and_then(KeyCombo::parse);
                        keys.set(command(id).expect("a command"), key.as_ref());
                    } else if let Some(id) = step.get("reassign").and_then(Json::as_str) {
                        let key =
                            KeyCombo::parse(step["key"].as_str().expect("a key")).expect("a key");
                        let from: Vec<_> = overterm_answers::texts(step, "from")
                            .iter()
                            .filter_map(|id| command(id))
                            .collect();
                        keys.reassign(command(id).expect("a command"), &key, &from);
                    } else if let Some(id) = step.get("reset").and_then(Json::as_str) {
                        keys.reset(command(id).expect("a command"));
                    } else if step.get("resetAll").is_some() {
                        keys.reset_all();
                    }
                    snapshots.push(snapshot(&keys));
                }
                Json::Array(snapshots)
            },
        );
    }

    #[test]
    fn a_garbled_file_is_still_read() {
        overterm_answers::load("settings", "keybindings").survives("file", 128, |text| {
            let keys = Keybindings::load(Memory(Some(text.to_owned())), |_| None);
            (keys.ghostty_lines(), keys.sequences().len())
        });
    }
}
