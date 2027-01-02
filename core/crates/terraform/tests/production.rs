//! What is production, as Swift says it (docs/rust-answers.md).

use std::path::Path;

use overterm_terraform::backend::{Backend, Settings, Workspaces};
use overterm_terraform::config::{Config, Provider};
use overterm_terraform::disk::Root;
use overterm_terraform::marked::{About, Answer, Files, Marked, Set};
use serde_json::{Value, json};

fn texts(value: &Value) -> Vec<String> {
    let all = value.as_array().into_iter().flatten();
    all.map(|text| text.as_str().unwrap().to_owned()).collect()
}

fn settings(value: &Value) -> Settings {
    let all = value.as_object().into_iter().flatten();
    let name = |name: &String| &*Box::leak(name.clone().into_boxed_str());
    all.map(|(key, value)| (name(key), value.as_str().unwrap().to_owned())).collect()
}

fn backend(value: &Value) -> Backend {
    let mut backend = Backend::new(value["type"].as_str().unwrap());
    backend.settings = settings(&value["settings"]);
    let name = |name| value[name].as_str().map(str::to_owned);
    if let Some(one) = name("workspace") {
        backend.workspaces = Workspaces::One(one);
    } else if let Some(start) = name("prefix") {
        backend.workspaces = Workspaces::Prefix(start);
    }
    backend
}

fn provider(value: &Value) -> Provider {
    Provider {
        name: value["name"].as_str().unwrap().to_owned(),
        alias: None,
        settings: settings(&value["settings"]),
        unsaid: Vec::new(),
    }
}

#[test]
fn what_is_production_is_what_swift_says_is() {
    overterm_answers::load("terraform", "production").check(|input| {
        let path = input["path"].as_str().unwrap();
        let set = |is_production| Set { is_production, is_writable: None };
        let roots = texts(&input["roots"]).into_iter().map(|path| (path, set(true)));
        let class =
            input["class"].as_str().map(|class| (path.to_owned(), set(class == "production")));
        let marked = Marked::new(
            roots.chain(class),
            input["pattern"].as_str().unwrap_or_default(),
            texts(&input["accounts"]),
            texts(&input["contexts"]),
        );
        let checkout = Path::new("/work/acme");
        let workspace = input["workspace"].as_str().unwrap_or("default");
        let states = input["states"].as_array().into_iter().flatten().map(backend);
        let states = states.map(|it| it.identity(workspace, &checkout.join(path)).unwrap().into());
        let states: Vec<_> = states.collect();
        let mut backends = input["backends"].as_array().into_iter().flatten().map(backend);
        let providers = input["providers"].as_array().into_iter().flatten();
        let files = Root {
            // The first is what `init` wrote down.
            written_down: backends.next(),
            var_files: texts(&input["varFiles"]),
            config: Config {
                backend: backends.next(),
                providers: providers.map(provider).collect(),
                accounts: texts(&input["accountIDs"]).into_iter().collect(),
                ..Config::default()
            },
            ..Root::default()
        };
        let about = About {
            checkout,
            root: path,
            workspace: Some(workspace),
            files: Files::Of(&files),
            var_files: &[],
            profile: input["profile"].as_str(),
            is_terragrunts: input["terragrunt"] == true,
            states: &states,
        };
        match marked.answer(&about) {
            Answer::Marked(why) => json!(why.to_string()),
            Answer::NotMarked { .. } => Value::Null,
            Answer::NotKnown(unknown) => json!({"unknown": unknown.to_string()}),
        }
    });
}
