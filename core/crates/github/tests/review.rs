//! A review's comments and notes against what Swift answered
//! (`Tests/Answers/github`, `ReviewAnswerTests`): where a pick lands, the
//! threads at their lines, the request and its question, the notes and what
//! an agent is handed.

use overterm_answers::{load, text};
use overterm_git::diff::{self, Kind, Line};
use overterm_github::pull_request::{ReviewSide, ReviewThread, ThreadComment};
use overterm_github::review::{self, Anchor, DraftComment, Event, LineSelection, Note};
use serde_json::{Map, Value as Json, json};

fn parsed(input: &Json) -> Vec<Line> {
    diff::parse(text(input, "diff"), 20_000).0
}

fn draft(item: &Json) -> DraftComment {
    let side = |key: &str| item[key].as_str().and_then(ReviewSide::from_raw);
    DraftComment {
        path: text(item, "path").to_owned(),
        anchor: Anchor {
            start_line: item["startLine"].as_i64(),
            start_side: side("startSide"),
            line: item["line"].as_i64().expect("a line"),
            side: side("side").expect("a side"),
        },
        body: text(item, "body").to_owned(),
    }
}

fn drafts(input: &Json) -> Vec<DraftComment> {
    input["comments"].as_array().expect("comments").iter().map(draft).collect()
}

fn kind(name: &str) -> Kind {
    match name {
        "meta" => Kind::Meta,
        "hunk" => Kind::Hunk,
        "context" => Kind::Context,
        "added" => Kind::Added,
        _ => Kind::Removed,
    }
}

fn line(item: &Json) -> Line {
    Line {
        id: item["id"].as_u64().expect("an id") as usize,
        kind: kind(text(item, "kind")),
        text: text(item, "text").to_owned(),
        old: item["old"].as_i64(),
        new: item["new"].as_i64(),
    }
}

fn thread(id: i64, path: &str, line: Option<i64>, side: ReviewSide) -> ReviewThread {
    ReviewThread {
        id,
        path: path.to_owned(),
        line,
        context: Vec::new(),
        comments: Vec::new(),
        url: None,
        side,
    }
}

#[test]
fn anchors() {
    load("github", "review-anchor").check(|input| {
        let lines = parsed(input);
        let from = input["from"].as_u64().expect("from") as usize;
        let to = (input["to"].as_u64().expect("to") as usize).min(lines.len() - 1);
        match review::anchor(&lines[from..=to]) {
            Ok(anchor) => json!({
                "startLine": anchor.start_line,
                "startSide": anchor.start_side.map(ReviewSide::raw),
                "line": anchor.line,
                "side": anchor.side.raw(),
            }),
            Err(refusal) => json!({"refusal": refusal}),
        }
    });
}

#[test]
fn placed() {
    load("github", "review-placed").check(|input| {
        let threads: Vec<ReviewThread> = input["threads"]
            .as_array()
            .expect("threads")
            .iter()
            .map(|it| {
                let side = ReviewSide::from_raw(text(it, "side")).expect("a side");
                thread(
                    it["id"].as_i64().expect("an id"),
                    text(it, "path"),
                    it["line"].as_i64(),
                    side,
                )
            })
            .collect();
        let placed: Map<String, Json> =
            review::placed(&threads, text(input, "path"), &parsed(input))
                .into_iter()
                .map(|(id, here)| {
                    (id.to_string(), json!(here.iter().map(|it| it.id).collect::<Vec<_>>()))
                })
                .collect();
        Json::Object(placed)
    });
}

#[test]
fn requests() {
    load("github", "review-draft-span").check(|input| json!(draft(input).span()));
    load("github", "review-request").check(|input| {
        let event = Event::from_raw(text(input, "event")).expect("an event");
        json!(review::request(&drafts(input), event, text(input, "body"), input["commit"].as_str()))
    });
    load("github", "review-question").check(|input| {
        let event = Event::from_raw(text(input, "event")).expect("an event");
        let (title, detail) = review::question(9, "Speed up", &drafts(input), event);
        json!({"title": title, "detail": detail, "event": event.title()})
    });
}

#[test]
fn notes() {
    load("github", "review-note-lines").check(|input| {
        let lines = parsed(input);
        let note = Note::new("a.go", &lines, "");
        json!({
            "span": review::span(&lines),
            "noteSpan": note.span(),
            "kept": note.lines.iter().map(|it| it.id).collect::<Vec<_>>(),
            "excerpt": review::excerpt(&lines),
            "copy": review::copy_text(&lines),
        })
    });
    load("github", "review-fenced")
        .check(|input| json!(review::fenced(text(input, "text"), "diff")));
    load("github", "review-brief").check(|input| {
        let notes: Vec<Note> = input["notes"]
            .as_array()
            .expect("notes")
            .iter()
            .map(|it| {
                let lines: Vec<Line> =
                    it["lines"].as_array().expect("lines").iter().map(line).collect();
                Note::new(text(it, "path"), &lines, text(it, "text"))
            })
            .collect();
        json!(review::brief(&notes, text(input, "title")))
    });
    load("github", "review-thread").check(|input| {
        let comments = input["comments"]
            .as_array()
            .expect("comments")
            .iter()
            .enumerate()
            .map(|(at, it)| ThreadComment {
                id: at as i64,
                author: text(it, "author").to_owned(),
                body: text(it, "body").to_owned(),
                date: None,
            })
            .collect();
        let context = input["context"]
            .as_array()
            .expect("context")
            .iter()
            .map(|it| it.as_str().expect("a line").to_owned())
            .collect();
        let thread = ReviewThread {
            context,
            comments,
            ..thread(1, text(input, "path"), input["line"].as_i64(), ReviewSide::Right)
        };
        json!(review::thread(&thread, "#9 Speed up"))
    });
}

#[test]
fn selection() {
    load("github", "review-selection").check(|input| {
        let mut current: Option<LineSelection> = None;
        for click in input.as_array().expect("clicks") {
            let id = click["id"].as_u64().expect("an id") as usize;
            let extending = click["extending"].as_bool().expect("a flag");
            current =
                Some(LineSelection::picking(id, text(click, "path"), extending, current.as_ref()));
        }
        let selection = current.expect("a click");
        let (low, high) = selection.range();
        json!({
            "path": selection.path,
            "anchor": selection.anchor,
            "head": selection.head,
            "range": [low, high],
            "contains": (0..=10).filter(|it| selection.contains(Some(*it))).collect::<Vec<_>>(),
        })
    });
}
