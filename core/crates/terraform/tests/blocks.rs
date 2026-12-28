//! The blocks written for a person, answered as Swift answers them: `terraform query`'s
//! lines and the `import` blocks made of them (TF-N5), a plan's renames and their `moved`
//! and `removed` blocks (TF-N6), and a provider's schema as Docs read it (TF-N7).

use std::collections::{BTreeMap, BTreeSet};

use overterm_answers::{load, text, texts};
use overterm_masking::{scrub, url};
use overterm_terraform::cause::Place;
use overterm_terraform::hidden::Hidden;
use overterm_terraform::imports::{self, Found};
use overterm_terraform::moved::{self, Confidence, Insertion, Pairing};
use overterm_terraform::plan::Plan;
use overterm_terraform::schema::{self, Argument, Block, Schemas};
use overterm_terraform::state::State;
use overterm_terraform::stream::{Lines, Message};
use overterm_terraform::value::Value as Attribute;
use serde_json::{Value, json};

/// What `TerraformPlan.scrub` does to a line: credentials, and an address's password.
fn scrubbed(line: &str) -> String {
    scrub(&url::without_credentials(line)).into_owned()
}

fn read(line: &Value) -> Message {
    Lines::new(&Hidden::default()).read(line.to_string().as_bytes())
}

fn found(line: &Value) -> Found {
    match read(line) {
        Message::ListFound(found) => found,
        other => panic!("not a found line: {other:?}"),
    }
}

fn identity_value(value: &Attribute) -> Value {
    match value {
        Attribute::Text(text) => json!({ "string": text }),
        Attribute::Number(number) => json!({ "number": number }),
        Attribute::Bool(is_so) => json!({ "bool": is_so }),
        Attribute::Null => json!("null"),
        Attribute::Sensitive => json!("sensitive"),
        Attribute::Unknown => json!("unknown"),
        Attribute::List(_) | Attribute::Object(_) => json!("other"),
    }
}

#[test]
fn a_querys_lines() {
    load("terraform", "import-lines").check(|input| {
        let message = read(input);
        let log = message.said().into_owned();
        match message {
            Message::ListStart { list, kind } => {
                json!({ "start": { "list": list, "type": kind }, "log": log })
            }
            Message::ListComplete { list, kind, total } => {
                json!({ "complete": { "list": list, "type": kind, "total": total }, "log": log })
            }
            Message::ListFound(found) => {
                let identity: serde_json::Map<String, Value> = found
                    .identity
                    .iter()
                    .map(|(name, value)| (name.clone(), identity_value(value)))
                    .collect();
                json!({
                    "found": {
                        "list": found.list, "type": found.kind, "displayName": found.display_name,
                        "identity": identity, "identityLine": found.identity_line(),
                        "suggestedName": found.suggested_name, "config": found.config,
                        "masked": found.masked, "refusal": found.refusal,
                    },
                    "log": log,
                })
            }
            _ => Value::Null,
        }
    });
}

#[test]
fn a_generated_block_is_masked() {
    load("terraform", "import-mask").check(|input| {
        let masked = imports::mask(text(input, "hcl"), scrubbed);
        json!({ "text": masked.text, "masked": masked.masked })
    });
}

#[test]
fn the_words_of_a_block() {
    load("terraform", "import-words").check(|input| {
        let word = input.as_str().unwrap();
        json!({
            "name": imports::name_from(word),
            "identifier": imports::is_identifier(word),
            "quoted": imports::quoted(word),
            "header": imports::header(word).map(|(kind, name)| [kind, name]),
        })
    });
}

#[test]
fn the_blocks_under_names_the_root_doesnt_have() {
    load("terraform", "import-text").check(|input| {
        let found: Vec<Found> = input["found"].as_array().unwrap().iter().map(found).collect();
        let taken: BTreeSet<String> = texts(input, "taken").into_iter().collect();
        let (text, addresses) = imports::text(&found, &taken);
        let addresses: Vec<_> = found.iter().map(|item| addresses.get(&item.id())).collect();
        json!({ "text": text, "addresses": addresses })
    });
    load("terraform", "import-insertion").check(|input| {
        let exists = input["fileExists"].as_bool().unwrap();
        let insertion = imports::insertion(text(input, "root"), text(input, "text"), exists);
        json!({ "file": insertion.file, "line": insertion.line, "text": insertion.text })
    });
}

#[test]
fn what_the_state_has_already() {
    load("terraform", "import-managed").check(|input| {
        let found: Vec<Found> = input["found"].as_array().unwrap().iter().map(found).collect();
        let state = input["state"].as_str().map(|state| State::read(state.as_bytes()).unwrap());
        let managed = imports::managed(&found, state.as_ref());
        json!(found.iter().map(|item| managed.get(&item.id())).collect::<Vec<_>>())
    });
}

#[test]
fn renames_and_what_they_say() {
    let answers = load("terraform", "moved-pairs");
    answers.check(|input| {
        let plan = Plan::read(text(input, "plan").as_bytes()).unwrap();
        let pairs = moved::pairs(&plan);
        let said: Vec<Value> = pairs
            .iter()
            .map(|pair| {
                let shared = pair.shared_module();
                json!({
                    "from": pair.from, "to": pair.to, "type": pair.kind,
                    "confidence": pair.confidence.word(), "agreeing": pair.agreeing,
                    "differing": pair.differing, "saidFrom": pair.said(&pair.from),
                    "saidTo": pair.said(&pair.to),
                    "shared": shared.map(|module| module.unwrap_or_default()),
                    "block": moved::moved_block(pair, shared.flatten()),
                })
            })
            .collect();
        let removable = moved::removable(&plan, &pairs);
        let removed: BTreeMap<_, _> = removable
            .iter()
            .map(|(address, bare)| (address, moved::removed_block(bare).unwrap_or_default()))
            .collect();
        json!({ "pairs": said, "removable": removable, "removed": removed })
    });
    answers
        .survives("plan", 64, |plan| Plan::read(plan.as_bytes()).map(|plan| moved::pairs(&plan)));
}

fn places(input: &Value) -> BTreeMap<String, Place> {
    let blocks = input["blocks"].as_object().unwrap();
    let place = |place: &Value| Place {
        file: text(place, "file").to_owned(),
        line: usize::try_from(place["line"].as_u64().unwrap()).unwrap(),
    };
    blocks.iter().map(|(address, at)| (address.clone(), place(at))).collect()
}

fn insertion(insertion: Option<Insertion>) -> Value {
    insertion.map_or(Value::Null, |insertion| {
        json!({ "file": insertion.file, "line": insertion.line, "text": insertion.text })
    })
}

#[test]
fn where_the_blocks_go() {
    load("terraform", "moved-insertion").check(|input| {
        let pairing = Pairing {
            from: text(input, "from").to_owned(),
            to: text(input, "to").to_owned(),
            kind: "t".to_owned(),
            confidence: Confidence::Matches,
            agreeing: Vec::new(),
            differing: Vec::new(),
        };
        insertion(moved::moved_insertion(&pairing, &places(input)))
    });
    load("terraform", "removed-insertion").check(|input| {
        let (address, root) = (text(input, "address"), text(input, "root"));
        insertion(moved::removed_insertion(address, root, &places(input)))
    });
}

#[test]
fn a_block_put_in() {
    load("terraform", "moved-inserted").check(|input| {
        let line = input["line"].as_u64().map(|line| usize::try_from(line).unwrap());
        let insertion =
            Insertion { file: "f.tf".to_owned(), line, text: text(input, "insert").to_owned() };
        let (text, line) = insertion.put_into(text(input, "text"));
        json!({ "text": text, "line": line })
    });
}

#[test]
fn writable_addresses() {
    load("terraform", "moved-writable").check(|input| {
        let address = input.as_str().unwrap();
        json!({ "writable": moved::is_writable(address), "removed": moved::removed_block(address) })
    });
}

fn argument(argument: &Argument) -> Value {
    json!({
        "name": argument.name, "type": argument.kind, "required": argument.is_required,
        "optional": argument.is_optional, "computed": argument.is_computed,
        "sensitive": argument.is_sensitive, "deprecated": argument.is_deprecated,
        "description": argument.description, "attributeOnly": argument.is_attribute_only(),
    })
}

fn block(block: &Block) -> Value {
    json!({
        "name": block.name, "nesting": block.nesting, "minItems": block.min_items,
        "maxItems": block.max_items, "description": block.description,
        "arguments": block.arguments.iter().map(argument).collect::<Vec<_>>(),
        "blocks": block.blocks.iter().map(self::block).collect::<Vec<_>>(),
    })
}

#[test]
fn schemas_as_docs_say_them() {
    let answers = load("terraform", "schema-docs");
    answers.check(|input| match Schemas::read(text(input, "schema").as_bytes()) {
        Err(error) => json!({ "error": error.to_string() }),
        Ok(schemas) => {
            let docs: Vec<Value> = schemas
                .docs()
                .map(|doc| {
                    json!({
                        "key": format!("{}.{}", doc.kind.word(), doc.name),
                        "kind": doc.kind.word(), "title": doc.kind.title(), "type": doc.name,
                        "provider": doc.provider, "description": doc.description,
                        "deprecated": doc.is_deprecated,
                        "arguments": doc.arguments.iter().map(argument).collect::<Vec<_>>(),
                        "blocks": doc.blocks.iter().map(block).collect::<Vec<_>>(),
                        "registry": doc.registry_url(Some("5.80.0")),
                        "registryLatest": doc.registry_url(None),
                        "registryOddVersion": doc.registry_url(Some("5.80.0/../x")),
                        "bytes": doc.bytes(),
                    })
                })
                .collect();
            json!({ "docs": docs, "count": schemas.len(), "bytes": schemas.bytes() })
        }
    });
    answers.survives("schema", 64, |schema| Schemas::read(schema.as_bytes()));
}

#[test]
fn types_as_hcl_writes_them() {
    load("terraform", "schema-type-name").check(|input| {
        let kind: Value = serde_json::from_str(text(input, "type")).unwrap();
        json!(schema::type_name(&kind))
    });
}

#[test]
fn the_block_the_caret_is_in() {
    let text = "variable \"a\" {}\n\nresource \"aws_s3_bucket\" \"logs\" {\n  bucket = \"x\"\n}\n\ndata \"aws_ami\" \"web\" {\n}\nmodule \"m\" {\n}\n";
    let at = |needle: &str| text.find(needle).unwrap();
    assert_eq!(
        schema::target(text, at("bucket =")),
        Some((schema::Kind::Resource, "aws_s3_bucket".to_owned()))
    );
    assert_eq!(
        schema::target(text, at("data")),
        Some((schema::Kind::DataSource, "aws_ami".to_owned()))
    );
    assert_eq!(schema::target(text, at("variable") + 3), None);
    assert_eq!(schema::target(text, at("module") + 2), None);
    assert_eq!(
        schema::target(text, at("\n\ndata")),
        Some((schema::Kind::Resource, "aws_s3_bucket".to_owned()))
    );
}
