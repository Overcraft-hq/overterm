//! The window's rules as Swift's answer them (`Tests/Answers/window`): a tab's
//! panes (`SplitTree`), which island a new tab joins (`NewTabGroup`), and the
//! strip's order, pins, islands and selection (`TabStore`), each a script of
//! steps and what is held after every one.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use overterm_answers::load;
use overterm_layout::{
    Axis, Direction, Focus, GroupId, Opening, PaneId, Piece, Placement, Rect, SplitTree, Tab,
    TabId, Tabs, placement,
};
use serde_json::{Value, json};

fn direction(word: &str) -> Direction {
    match word {
        "left" => Direction::Left,
        "up" => Direction::Up,
        "down" => Direction::Down,
        _ => Direction::Right,
    }
}

/// As Swift writes a ratio: to four places.
fn ratio(value: f32) -> f64 {
    (f64::from(value) * 10_000.0).round() / 10_000.0
}

fn text(tree: &SplitTree<u64>) -> String {
    match tree {
        SplitTree::Leaf(pane) => pane.to_string(),
        SplitTree::Split { axis, ratio: share, first, second } => {
            let axis = if *axis == Axis::Horizontal { "h" } else { "v" };
            format!("({axis} {} {} {})", ratio(*share), text(first), text(second))
        }
    }
}

/// A length as Swift's JSON writes one: a whole number without its point.
fn whole(length: f32) -> Value {
    if length.fract() == 0.0 { json!(length as i64) } else { json!(f64::from(length)) }
}

fn number(value: &Value) -> u64 {
    value.as_u64().expect("a pane")
}

fn float(value: &Value) -> f32 {
    value.as_f64().expect("a number") as f32
}

#[test]
fn splits() {
    load("window", "splits").check(|input| {
        let mut tree = Some(SplitTree::Leaf(1));
        let mut steps = Vec::new();
        for step in input["steps"].as_array().expect("steps") {
            let Some(current) = tree.take() else { break };
            let step = step.as_array().expect("a step");
            tree = match step[0].as_str().expect("a verb") {
                "insert" => Some(current.inserting(
                    number(&step[1]),
                    number(&step[2]),
                    direction(step[3].as_str().unwrap()),
                )),
                "remove" => current.removing(number(&step[1])),
                "equalize" => Some(current.equalized()),
                "ratio" => {
                    let mut tree = current;
                    let path: Vec<bool> = step[2]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|it| it.as_bool().unwrap())
                        .collect();
                    tree.set_ratio(float(&step[1]), &path);
                    Some(tree)
                }
                "resize" => {
                    let mut tree = current;
                    let toward = direction(step[2].as_str().unwrap());
                    tree.resize(number(&step[1]), toward, float(&step[3]));
                    Some(tree)
                }
                "swap" => {
                    let mut tree = current;
                    tree.swap(number(&step[1]), number(&step[2]));
                    Some(tree)
                }
                "rotate" => {
                    let mut tree = current;
                    tree.rotate(number(&step[1]));
                    Some(tree)
                }
                other => panic!("no step {other}"),
            };
            steps.push(match &tree {
                Some(tree) => json!({ "tree": text(tree), "leaves": tree.leaves() }),
                None => Value::Null,
            });
        }
        let mut answer = json!({ "steps": steps });
        if let Some(tree) = tree {
            let (panes, dividers) = tree.layout(Rect::new(0.0, 0.0, 1000.0, 600.0));
            let place = |rect: Rect| [rect.x, rect.y, rect.width, rect.height].map(whole);
            answer["panes"] = panes
                .iter()
                .map(|(pane, rect)| {
                    let mut row = vec![json!(pane)];
                    row.extend(place(*rect));
                    Value::Array(row)
                })
                .collect();
            answer["dividers"] = dividers
                .iter()
                .map(|it| {
                    let axis = if it.axis == Axis::Horizontal { "h" } else { "v" };
                    let mut row = vec![json!(it.path), json!(axis)];
                    row.extend(place(it.line));
                    Value::Array(row)
                })
                .collect();
            let focuses = [
                ("previous", Focus::Previous),
                ("next", Focus::Next),
                ("left", Focus::Left),
                ("right", Focus::Right),
                ("up", Focus::Up),
                ("down", Focus::Down),
            ];
            let moves: BTreeMap<String, Value> = tree
                .leaves()
                .into_iter()
                .map(|leaf| {
                    let from: BTreeMap<&str, Option<u64>> = focuses
                        .iter()
                        .map(|(name, it)| (*name, tree.neighbor(leaf, *it)))
                        .collect();
                    (leaf.to_string(), json!(from))
                })
                .collect();
            answer["moves"] = json!(moves);
        }
        answer
    });
    load("window", "best-fit").check(|input| {
        let size = input.as_array().expect("a size");
        match Direction::best_fit(float(&size[0]), float(&size[1])) {
            Direction::Right => json!("right"),
            _ => json!("down"),
        }
    });
}

#[test]
fn which_island_a_new_tab_joins() {
    let (a, b) = (GroupId::new(), GroupId::new());
    let island = |value: &Value| match value.as_str() {
        Some("a") => Some(a),
        Some("b") => Some(b),
        _ => None,
    };
    let name = |id: GroupId| if id == a { "a" } else { "b" };
    load("window", "new-tab-group").check(|input| {
        let opening = if input["opening"] == "here" { Opening::Here } else { Opening::Folder };
        let said = placement(
            opening,
            island(&input["anchor"]),
            island(&input["focused"]),
            island(&input["bound"]),
            input["takesNewTabs"].as_bool(),
            input["hasTabOutside"].as_bool().unwrap(),
        );
        json!(match said {
            Placement::Loose => "loose".to_owned(),
            Placement::Join(id) => format!("join {}", name(id)),
            Placement::Ask(id) => format!("ask {}", name(id)),
        })
    });
}

/// A script's tabs and islands, by the names it gives them.
#[derive(Default)]
struct Names {
    tabs: Vec<(String, TabId)>,
    islands: Vec<(String, GroupId)>,
}

impl Names {
    fn tab(&self, value: &Value) -> Option<TabId> {
        let name = value.as_str()?;
        self.tabs.iter().find(|it| it.0 == name).map(|it| it.1)
    }

    fn tabs(&self, value: &Value) -> Vec<TabId> {
        value.as_array().expect("tabs").iter().filter_map(|it| self.tab(it)).collect()
    }

    fn island(&self, value: &Value) -> Option<GroupId> {
        let name = value.as_str()?;
        self.islands.iter().find(|it| it.0 == name).map(|it| it.1)
    }

    fn name_of_tab(&self, id: TabId) -> &str {
        self.tabs.iter().find(|it| it.1 == id).map_or("?", |it| &it.0)
    }

    fn name_of_island(&self, id: GroupId) -> Option<&str> {
        self.islands.iter().find(|it| it.1 == id).map(|it| it.0.as_str())
    }
}

#[test]
fn the_strip() {
    load("window", "strip").check(|input| {
        let mut tabs = Tabs::new();
        let mut names = Names::default();
        let mut steps = Vec::new();
        for step in input["steps"].as_array().expect("steps") {
            let step = step.as_array().expect("a step");
            let at = |index: usize| step.get(index).unwrap_or(&Value::Null);
            let mut said = None;
            match step[0].as_str().expect("a verb") {
                "new" => {
                    let directory = at(4).as_str().map(PathBuf::from);
                    let tab = Tab::new(PaneId::new(), directory);
                    names.tabs.push((step[1].as_str().unwrap().to_owned(), tab.id));
                    tabs.insert(tab, names.tab(at(2)), names.island(at(3)));
                }
                "pin" => names.tab(&step[1]).into_iter().for_each(|it| tabs.set_pinned(it, true)),
                "unpin" => {
                    names.tab(&step[1]).into_iter().for_each(|it| tabs.set_pinned(it, false))
                }
                "remove" => {
                    if let Some(id) = names.tab(&step[1]) {
                        tabs.remove(id);
                    }
                }
                "select" => {
                    if let Some(id) = names.tab(&step[1]) {
                        tabs.select(id);
                    }
                }
                "move" => {
                    if let (Some(a), Some(b)) = (names.tab(&step[1]), names.tab(&step[2])) {
                        tabs.move_to(a, b);
                    }
                }
                "moveBy" => {
                    if let Some(id) = names.tab(&step[1]) {
                        tabs.move_by(id, step[2].as_i64().unwrap() as isize);
                    }
                }
                "group" => {
                    let members = names.tabs(&step[1]);
                    let name = step[2].as_str().unwrap().to_owned();
                    let folder = at(3).as_str().map(Path::new);
                    let id = tabs.add_to_new_group(&members, Some(name.clone()), folder);
                    if let Some(id) = id {
                        if let Some(group) = tabs.group_mut(id) {
                            group.folder = folder.map(Path::to_owned);
                        }
                        names.islands.push((name, id));
                    }
                }
                "add" => {
                    if let Some(id) = names.island(&step[2]) {
                        tabs.add_to_group(&names.tabs(&step[1]), id);
                    }
                }
                "leave" => tabs.remove_from_group(&names.tabs(&step[1])),
                "ungroup" => names.island(&step[1]).into_iter().for_each(|it| tabs.ungroup(it)),
                "moveGroup" => {
                    if let (Some(a), Some(b)) = (names.island(&step[1]), names.island(&step[2])) {
                        tabs.move_group(a, b);
                    }
                }
                "collapse" => {
                    names.island(&step[1]).into_iter().for_each(|it| tabs.set_collapsed(it, true))
                }
                "expand" => {
                    names.island(&step[1]).into_iter().for_each(|it| tabs.set_collapsed(it, false))
                }
                "stash" => names
                    .island(&step[1])
                    .into_iter()
                    .for_each(|it| tabs.stash(it, SystemTime::now())),
                "unstash" => names.island(&step[1]).into_iter().for_each(|it| tabs.unstash(it)),
                "focus" => tabs.set_focused(names.island(at(1))),
                "selectDrawn" => tabs.select_drawn(step[1].as_u64().unwrap() as usize),
                "adjacent" => tabs.select_adjacent(step[1].as_i64().unwrap() as isize),
                "reveal" => {
                    if let Some(id) = names.tab(&step[1]) {
                        tabs.reveal(id);
                    }
                }
                "mark" => names.tab(&step[1]).into_iter().for_each(|it| tabs.toggle_mark(it)),
                "placement" => {
                    let opening = if step[1] == "here" { Opening::Here } else { Opening::Folder };
                    let directory = at(3).as_str().map(Path::new);
                    let island = |id| names.name_of_island(id).unwrap_or("?").to_owned();
                    said =
                        Some(json!(match tabs.placement(opening, names.tab(at(2)), directory) {
                            Placement::Loose => "loose".to_owned(),
                            Placement::Join(id) => format!("join {}", island(id)),
                            Placement::Ask(id) => format!("ask {}", island(id)),
                        }));
                }
                "hidden" => said = Some(json!(tabs.hidden_summary(&names.tabs(&step[1])))),
                other => panic!("no step {other}"),
            }
            let mut state = state(&tabs, &names);
            if let Some(said) = said {
                state["said"] = said;
            }
            steps.push(state);
        }
        Value::Array(steps)
    });
}

/// What Swift's test writes of its store.
fn state(tabs: &Tabs, names: &Names) -> Value {
    let order: Vec<String> = tabs
        .iter()
        .map(|tab| {
            let pinned = if tab.is_pinned() { "!" } else { "" };
            let island = tab.group().and_then(|it| names.name_of_island(it));
            let island = island.map(|it| format!("@{it}")).unwrap_or_default();
            format!("{}{pinned}{island}", names.name_of_tab(tab.id))
        })
        .collect();
    let groups: Vec<Value> = tabs
        .groups()
        .iter()
        .map(|it| {
            json!([
                names.name_of_island(it.id).unwrap_or("?"),
                it.color.name().to_lowercase(),
                it.is_collapsed(),
                it.is_stashed(),
                it.folder.as_ref().map(|it| it.to_string_lossy().into_owned()),
            ])
        })
        .collect();
    let strip: Vec<String> = tabs
        .strip()
        .into_iter()
        .map(|piece| match piece {
            Piece::Loose(id) => names.name_of_tab(id).to_owned(),
            Piece::Group(group, run) => {
                let run: Vec<&str> = run.iter().map(|it| names.name_of_tab(*it)).collect();
                format!("{}:{}", names.name_of_island(group).unwrap_or("?"), run.join(","))
            }
        })
        .collect();
    let marked: Vec<&str> =
        tabs.iter().filter(|it| tabs.is_marked(it.id)).map(|it| names.name_of_tab(it.id)).collect();
    json!({
        "tabs": order,
        "selected": tabs.selected_id().map(|it| names.name_of_tab(it)),
        "marked": marked,
        "groups": groups,
        "strip": strip,
        "drawn": tabs.drawn().into_iter().map(|it| names.name_of_tab(it)).collect::<Vec<_>>(),
        "focused": tabs.focused_group().and_then(|it| names.name_of_island(it.id)),
    })
}

/// What Swift's test says of a session it read.
fn summary(session: &overterm_layout::Session) -> Value {
    use overterm_layout::{SavedGroup, SavedTab};
    let tab = |saved: &SavedTab| {
        let mut leaves = Vec::new();
        let mut names = Vec::new();
        let mut resumes = Vec::new();
        let mut panes: Vec<PaneId> = Vec::new();
        let opened = saved.open(|pane| {
            leaves.push(json!([pane.directory, pane.scrollback]));
            names.push(json!(pane.name));
            resumes.push(match pane.agent {
                Some(it) => json!([it.agent, it.session, it.isolation]),
                None => Value::Null,
            });
            let id = PaneId::new();
            panes.push(id);
            id
        });
        let place = |id: PaneId| panes.iter().position(|it| *it == id).unwrap() as u64;
        let tree = match saved.panes {
            Some(_) => text(&split_places(&opened.panes, &place)),
            None => "0".to_owned(),
        };
        json!({
            "workingDirectory": saved.working_directory, "customTitle": saved.custom_title,
            "color": saved.color, "isPinned": saved.is_pinned, "isMuted": saved.is_muted,
            "group": saved.group, "focusedPane": saved.focused_pane, "zoomedPane": saved.zoomed_pane,
            "names": names, "panes": tree, "leaves": leaves, "resumes": resumes,
        })
    };
    let group = |it: &SavedGroup| {
        json!([
            it.name,
            it.color,
            it.is_collapsed,
            it.is_stashed,
            it.bound_folder,
            it.restores_on_launch,
            it.takes_new_tabs
        ])
    };
    let mut files: Vec<&str> = session.scrollbacks();
    files.sort_unstable();
    files.dedup();
    let windows: Vec<Value> = session
        .clone()
        .windows()
        .iter()
        .map(|window| {
            json!({
                "tabs": window.tabs.iter().map(tab).collect::<Vec<_>>(),
                "selectedIndex": window.selected_index,
                "groups": window.groups.iter().map(group).collect::<Vec<_>>(),
                "restoresAnyTab": window.opens_any(),
                "scrollbackSavedAt": window.scrollback_saved_at,
            })
        })
        .collect();
    json!({ "windows": windows, "scrollbackFiles": files })
}

fn split_places(tree: &SplitTree<PaneId>, place: &impl Fn(PaneId) -> u64) -> SplitTree<u64> {
    match tree {
        SplitTree::Leaf(id) => SplitTree::Leaf(place(*id)),
        SplitTree::Split { axis, ratio, first, second } => SplitTree::Split {
            axis: *axis,
            ratio: *ratio,
            first: Box::new(split_places(first, place)),
            second: Box::new(split_places(second, place)),
        },
    }
}

#[test]
fn the_session_file() {
    use overterm_layout::Session;
    let read = |text: &str| serde_json::from_str::<Session>(text).ok();
    let answers = load("window", "session");
    // Swift's written file is Swift's bytes: what Rust makes of it is asked below.
    let without_written = |mut answer: Value| {
        if let Some(it) = answer.as_object_mut() {
            it.remove("written");
        }
        answer
    };
    answers.check_normalized(without_written, |input| {
        let Some(session) = read(input.as_str().expect("a file")) else {
            return json!({ "unreadable": true });
        };
        json!({ "read": summary(&session) })
    });
    // What Swift writes, Rust reads alike; and what Rust writes, it reads
    // alike again.
    for case in answers.cases() {
        if answers.differences().iter().any(|it| it.input == case.input) {
            continue;
        }
        let Some(written) = case.answer["written"].as_str() else { continue };
        let theirs = read(written).expect("what Swift wrote is read");
        assert_eq!(summary(&theirs), case.answer["read"], "{written}");
        let ours = serde_json::to_string_pretty(&theirs).unwrap();
        assert_eq!(summary(&read(&ours).expect("what Rust wrote is read")), case.answer["read"]);
    }
}
