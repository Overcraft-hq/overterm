//! The engine's archives written and read as Swift does (`Tests/Answers/docker`).

use overterm_answers::{load, text, texts};
use overterm_docker::tar::{self, Event, Item, ItemKind, PathStat, Reader};
use serde_json::{Value, json};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|it| format!("{it:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).expect("hex"))
        .collect()
}

fn number(input: &Value, field: &str) -> i64 {
    input[field].as_i64().or_else(|| input[field].as_f64().map(|it| it as i64)).expect("a number")
}

#[test]
fn archives() {
    load("docker", "tar-archive").check(|input| {
        json!(
            tar::archive(
                text(input, "name"),
                text(input, "data").as_bytes(),
                number(input, "mode"),
                number(input, "modified"),
                number(input, "uid"),
                number(input, "gid"),
            )
            .map(|it| hex(&it))
        )
    });
    load("docker", "tar-split")
        .check(|input| json!(tar::split(text(input, "name")).map(|(a, b)| [a, b])));
}

#[test]
fn plan_items() {
    load("docker", "tar-headers").check(|input| {
        let kind = match text(input, "kind") {
            "directory" => ItemKind::Directory,
            "symlink" => ItemKind::Symlink(input["target"].as_str().unwrap_or("").to_owned()),
            _ => ItemKind::File,
        };
        let directory = kind == ItemKind::Directory;
        let item = Item {
            name: text(input, "name").to_owned(),
            kind,
            size: number(input, "size"),
            mode: if directory { 0o755 } else { 0o644 },
            modified: 0,
        };
        json!({"headers": tar::headers(&item).map(|it| hex(&it)), "length": tar::length(&item)})
    });
    load("docker", "tar-escapes")
        .check(|input| json!(tar::escapes(text(input, "target"), text(input, "name"))));
    load("docker", "tar-summary").check(|input| json!(tar::summary(&texts(input, "names"))));
}

fn header(header: &tar::Header) -> Value {
    json!({
        "name": header.name, "kind": header.kind.name(), "size": header.size, "mode": header.mode, "modified": header.modified,
        "linkTarget": header.link_target, "uid": header.uid, "gid": header.gid,
    })
}

#[test]
fn reading() {
    let answers = load("docker", "tar-reader");
    answers.check(|input| {
        let bytes = unhex(text(input, "archive"));
        let piece = input["piece"].as_u64().expect("a piece") as usize;
        let size = if piece == 0 { bytes.len().max(1) } else { piece };
        let mut reader = Reader::new();
        let mut events: Vec<Value> = Vec::new();
        let mut at = 0;
        loop {
            for event in reader.feed(&bytes[at..(at + size).min(bytes.len())]) {
                let next = match event {
                    Event::Entry(entry) => json!({"entry": header(&entry)}),
                    Event::Data(data) => {
                        if let Some(last) = events.last_mut().and_then(|it| it.get_mut("data")) {
                            *last = json!(format!("{}{}", last.as_str().unwrap_or(""), hex(&data)));
                            continue;
                        }
                        json!({"data": hex(&data)})
                    }
                    Event::End => json!("end"),
                };
                events.push(next);
            }
            at += size;
            if at >= bytes.len() {
                break;
            }
        }
        json!({"events": events, "finished": reader.finished(), "atBoundary": reader.at_boundary()})
    });
    load("docker", "tar-entries").check(|input| {
        json!(
            tar::entries(&unhex(text(input, "archive")))
                .iter()
                .map(|entry| {
                    let mut value = header(&entry.header);
                    value["data"] = json!(hex(&entry.data));
                    value
                })
                .collect::<Vec<_>>()
        )
    });
    // Garbled archives: any bytes, fed whole.
    answers.survives("archive", 128, |text| tar::entries(text.as_bytes()));
    load("docker", "tar-pax")
        .check(|input| json!(tar::pax_records(&unhex(text(input, "records")))));
    let stats = load("docker", "tar-path-stat");
    stats.check(|input| {
        json!(PathStat::parse(text(input, "header")).map(|it| json!({
            "name": it.name, "size": it.size, "mode": it.mode, "mtime": it.mtime, "linkTarget": it.link_target,
            "isDirectory": it.is_directory(), "isSymlink": it.is_symlink(),
        })))
    });
    stats.survives("header", 128, PathStat::parse);
}
