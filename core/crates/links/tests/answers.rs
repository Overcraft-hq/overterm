//! Links against what Swift answered (`Tests/Answers/links`,
//! `LinkAnswerTests`), and every link given garbled.

use overterm_answers::{load, text};
use overterm_links::{Link, folder, is_showable, parse, reviewed, to_tab};
use serde_json::{Value as Json, json};

const ID: &str = "6F9619FF-8B86-D011-B42D-00C04FC964FF";

fn read(text: &str) -> Json {
    match parse(text) {
        Ok(Link::Tab { id, name }) => json!({"tab": {"id": id, "name": name}}),
        Ok(Link::Folder(path)) => json!({"folder": path}),
        Ok(Link::Setting(key)) => json!({"setting": key}),
        Ok(Link::Review { repository, number }) => {
            json!({"review": {"repository": repository, "number": number}})
        }
        Err(problem) => json!({"problem": problem.text()}),
    }
}

#[test]
fn links() {
    let answers = load("links", "parse");
    answers.check(|input| read(text(input, "text")));
    answers.survives("text", 256, parse);
    load("links", "to-tab").check(|input| {
        let link = to_tab(ID, text(input, "name"));
        json!({"back": read(&link), "link": link})
    });
}

#[test]
fn rules() {
    load("links", "folder").check(|input| json!(folder(text(input, "path"))));
    load("links", "showable").check(|input| json!(is_showable(text(input, "text"))));
    load("links", "reviewed").check(|input| {
        reviewed(text(input, "config"))
            .map_or(Json::Null, |it| json!({"host": it.host, "path": it.path}))
    });
}
