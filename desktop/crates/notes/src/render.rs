//! What the reading view's page is handed for a note (`reader.js`): its text,
//! its properties, and what every link in it and in the notes it embeds means.
//! The page only draws; a canvas's page (`canvas.js`) is handed its cards so, each a
//! note of its own. Pure but for the notes it is given to read.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use gpui::{Hsla, Rgba};
use jiff::ZonedDateTime;
use overterm_notes::base::{Cover, Drawn, Run, State, Table};
use overterm_notes::canvas::{self, Canvas, Card, Color, Side, Style};
use overterm_notes::index::Index;
use overterm_notes::links::Resolver;
use overterm_notes::parser::{self, Link, Note};
use overterm_notes::vault::Kind;
use overterm_notes::{base, drawing, names, query, sections};
use serde_json::{Map, Value, json};

/// The scheme everything the page shows comes by.
pub const SCHEME: &str = "overterm-note";
/// Notes in notes in notes are shown so deep.
const DEEPEST: usize = 3;
/// A canvas's cards after these aren't drawn, and the page says how many.
const CARDS: usize = 5_000;
/// So many of its cards show what their note says, the others its name.
const NOTE_CARDS: usize = 200;
/// Such a card's note is cut here, in letters.
const LONGEST_CARD: usize = 50_000;

/// The kinds of elements that this Excalidraw knows. It leaves out any other, which would be
/// gone from the file with the first line that is drawn.
const KNOWN: [&str; 14] = [
    "rectangle",
    "diamond",
    "ellipse",
    "arrow",
    "line",
    "draw",
    "freedraw",
    "text",
    "image",
    "frame",
    "magicframe",
    "iframe",
    "embeddable",
    "selection",
];

/// How the page looks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    pub is_dark: bool,
    /// By the names `reader.css` knows them by.
    pub shown: BTreeMap<&'static str, Hsla>,
}

/// As CSS says it.
fn css(color: &Hsla) -> String {
    let Rgba { r, g, b, a } = (*color).into();
    let [r, g, b] = [r, g, b].map(|it| (it * 255.0).round());
    format!("rgba({r},{g},{b},{a:.3})")
}

/// The script that lays a scene on the canvas and answers why it couldn't, if so.
pub fn on_canvas(
    text: &str,
    is_markdown: bool,
    saves: drawing::Encoding,
    is_dark: bool,
) -> Option<String> {
    let read = drawing::Drawing::parse(text, is_markdown)?;
    let asked = json!({
        "scene": read.scene(),
        "encoding": read.encoding().name(),
        // A plain one is JSON alone.
        "saveAs": if is_markdown { saves } else { drawing::Encoding::Json }.name(),
        "dark": is_dark,
    });
    let known = json!(KNOWN);
    Some(format!(
        r#"((asked) => {{
  try {{
    const scene = DrawingFile.read(asked.scene, asked.encoding);
    if (!scene || !Array.isArray(scene.elements)) return "it has no elements";
    if (scene.version > 2) return "it is of a newer Excalidraw";
    const other = scene.elements.find((it) => !{known}.includes(it?.type));
    if (other !== undefined) return `it has a “${{other?.type}}”, which this Excalidraw doesn’t know`;
    OT.load(asked);
    return null;
  }} catch (error) {{
    return String(error.message || error);
  }}
}})({asked})"#
    ))
}

/// The script that makes a scene of what an agent gave, on no canvas: its scene, its texts
/// and how many elements it has.
pub fn converted(elements: &Value, saves: drawing::Encoding) -> String {
    format!("OT.convert({elements}, {:?})", saves.name())
}

/// A note as it is drawn.
pub struct Drawing<'a> {
    pub path: &'a str,
    /// What the editor holds, saved or not.
    pub text: &'a str,
    pub index: &'a Index,
    pub now: ZonedDateTime,
    /// A line ends where the text's does, as Obsidian has it unless told.
    pub breaks: bool,
    pub look: &'a Look,
    /// Another note's or base's text; None when it can't be read now.
    pub reads: &'a dyn Fn(&str) -> Option<String>,
}

impl Drawing<'_> {
    /// The script that has the page draw it; None of a canvas that is none.
    pub fn script(&self) -> Option<String> {
        // JSON is JavaScript as it is.
        Some(match Kind::of(self.path) {
            Kind::Base => format!("OT.base({})", self.whole_base()),
            Kind::Canvas => format!("OT.canvas({})", self.canvas()?),
            _ => format!("OT.render({})", self.note()),
        })
    }

    fn colors(&self) -> BTreeMap<&'static str, String> {
        self.look.shown.iter().map(|(name, color)| (*name, css(color))).collect()
    }

    /// A base opened on its own, `this` being itself, as Obsidian has it.
    fn whole_base(&self) -> Value {
        let mut base = self.base(Some(self.path), self.text, None);
        base["dark"] = json!(self.look.is_dark);
        base["colors"] = json!(self.colors());
        base
    }

    /// For `OT.canvas`: its cards and edges in the file's order. A link card is its
    /// address, and nothing of what is there.
    fn canvas(&self) -> Option<Value> {
        let canvas = Canvas::parse(self.text)?;
        let mut notes = 0;
        let shown = &canvas.nodes[..canvas.nodes.len().min(CARDS)];
        let nodes: Vec<Value> = shown
            .iter()
            .map(|node| {
                let mut drawn = self.card(&node.card, &mut notes);
                drawn["id"] = json!(node.id);
                drawn["color"] = json!(node.color.as_ref().map(of_color));
                for (name, number) in
                    [("x", node.x), ("y", node.y), ("width", node.width), ("height", node.height)]
                {
                    drawn[name] = json!(number);
                }
                drawn
            })
            .collect();
        let ids: HashSet<&str> = shown.iter().map(|it| &*it.id).collect();
        let is_shown = |it: &&canvas::Edge| {
            ids.contains(it.from.node.as_str()) && ids.contains(it.to.node.as_str())
        };
        let end = |it: &canvas::End| if it.is_arrow { "arrow" } else { "none" };
        let edge = |it: &canvas::Edge| {
            json!({
                "id": it.id,
                "fromNode": it.from.node,
                "fromSide": it.from.side.map(of_side),
                "fromEnd": end(&it.from),
                "toNode": it.to.node,
                "toSide": it.to.side.map(of_side),
                "toEnd": end(&it.to),
                "color": it.color.as_ref().map(of_color),
                "label": it.label,
            })
        };
        Some(json!({
            "path": self.path,
            "vault": vault_url(""),
            "base": self.folder_url(),
            "breaks": true,
            "dark": self.look.is_dark,
            "colors": self.colors(),
            "nodes": nodes,
            "edges": canvas.edges.iter().filter(is_shown).map(edge).collect::<Vec<_>>(),
            "truncated": canvas.nodes.len() - shown.len(),
        }))
    }

    /// `notes` counts the cards that show what a note says.
    fn card(&self, card: &Card, notes: &mut usize) -> Value {
        let resolve = |path: &str| self.index.resolver().resolve(path, "").cloned();
        match card {
            Card::Text(text) => json!({ "type": "text", "card": self.on_card(text) }),
            Card::Link(url) => json!({ "type": "link", "url": url }),
            Card::Group { label, background, style } => {
                let picture = background.as_deref().and_then(resolve);
                let picture = picture.filter(|it| Kind::of(it) == Kind::Image);
                json!({
                    "type": "group",
                    "label": label,
                    "background": picture.map(|it| vault_url(&it)),
                    "backgroundStyle": match style {
                        Some(Style::Ratio) => "ratio",
                        Some(Style::Repeat) => "repeat",
                        Some(Style::Cover) | None => "cover",
                    },
                })
            }
            Card::File { path, part } => {
                let anchor = part.as_deref().and_then(|it| it.strip_prefix('#'));
                let mut drawn =
                    json!({ "type": "file", "name": names::name(path), "anchor": anchor });
                let Some(path) = resolve(path) else {
                    drawn["kind"] = json!("missing");
                    return drawn;
                };
                drawn["path"] = json!(&*path);
                drawn["kind"] = json!(match Kind::of(&path) {
                    Kind::Audio => "audio",
                    Kind::Video => "video",
                    kind => named(kind),
                });
                drawn["page"] = json!(anchor.and_then(canvas::page));
                if self.is_drawing(&path) && *notes < NOTE_CARDS {
                    // Its picture says more of it than its text.
                    *notes += 1;
                    drawn["card"] = self.on_card(&format!("![[{path}]]"));
                } else if Kind::of(&path) == Kind::Note
                    && *notes < NOTE_CARDS
                    && let Some(whole) = (self.reads)(&path)
                {
                    *notes += 1;
                    let part = sections::part(&whole, anchor).unwrap_or_default();
                    let part = match part.char_indices().nth(LONGEST_CARD) {
                        Some((cut, _)) => format!("{}\n\n…", &part[..cut]),
                        None => part.to_owned(),
                    };
                    // Its links mean here what they mean in the note.
                    drawn["card"] = self.on_card(&absolute(&part, &path, self.index.resolver()));
                }
                drawn
            }
        }
    }

    /// Markdown on a card, a line's end being one there. The page has the colors.
    fn on_card(&self, text: &str) -> Value {
        let mut note = Drawing { text, breaks: true, now: self.now.clone(), ..*self }.note();
        note["colors"] = json!({});
        note
    }

    fn folder_url(&self) -> String {
        let folder = names::folder(self.path);
        vault_url("") + &if folder.is_empty() { String::new() } else { encoded(folder) + "/" }
    }

    /// For `OT.render`.
    pub fn note(&self) -> Value {
        let note = parser::parse(self.text);
        let start = note.front_matter.as_ref().map_or(0, |it| it.range.end);
        let body = &self.text[start..];
        let before = self.text[..start].matches('\n').count();
        let mut found = Found { seen: HashSet::from([self.path.to_owned()]), ..Found::default() };
        self.collect(&note, self.path, 0, &mut found);
        let mut queries = Map::new();
        for (line, asked) in query::blocks(body) {
            let table = query::table(asked, self.index, self.now.time_zone());
            queries.insert((line + before).to_string(), of_query(table));
        }
        for (line, text) in base::blocks(body) {
            let base = self.base(None, text, None);
            found.bases.insert(format!("line:{}", line + before), base);
        }
        let shown = |(name, value): &(String, overterm_notes::yaml::Value)| {
            let items = value.as_list().map(|it| it.iter().map(ToString::to_string));
            json!([name, value.to_string(), items.map(Iterator::collect::<Vec<_>>)])
        };
        json!({
            "path": self.path,
            "text": body,
            "lineOffset": before,
            "properties": note.properties.iter().map(shown).collect::<Vec<_>>(),
            "links": found.links,
            "embeds": found.embeds,
            "drawings": found.drawings,
            "queries": queries,
            "bases": found.bases,
            "vault": vault_url(""),
            "base": self.folder_url(),
            "breaks": self.breaks,
            "dark": self.look.is_dark,
            "colors": self.colors(),
        })
    }

    fn collect(&self, note: &Note, source: &str, depth: usize, found: &mut Found) {
        let resolver = self.index.resolver();
        for link in note.links.iter().filter(|it| it.is_markdown && !it.target.is_empty()) {
            let key = format!("md:{}", link.target);
            if let Some(path) = of_markdown(&link.target, source, resolver) {
                found.links.entry(key).or_insert_with(|| target(&path));
            }
        }
        for link in note.links.iter().filter(|it| !it.is_markdown) {
            let resolved = resolver.resolve(&link.target, source);
            if let Some(path) = resolved.filter(|_| !link.target.is_empty()) {
                found.links.entry(link.target.clone()).or_insert_with(|| target(path));
            }
            let Some(path) = resolved.filter(|_| link.is_embed && depth < DEEPEST) else {
                continue;
            };
            match Kind::of(path) {
                Kind::Drawing | Kind::Note if self.embed_drawing(link, path, found) => {}
                Kind::Base => self.embed_base(link, path, found),
                Kind::Note => self.embed(link, path, depth, found),
                _ => {}
            }
        }
    }

    fn is_drawing(&self, path: &str) -> bool {
        drawing::is_drawing(path, self.index.note(path))
    }

    /// The scene of a drawing, which the page makes a picture of. False: the file is none.
    fn embed_drawing(&self, link: &Link, path: &str, found: &mut Found) -> bool {
        if found.drawings.contains_key(&link.target) {
            return true;
        }
        if !self.is_drawing(path) {
            return false;
        }
        let text = (self.reads)(path);
        let read =
            text.as_deref().and_then(|it| drawing::Drawing::parse(it, Kind::is_markdown(path)));
        let Some(read) = read else { return false };
        let scene = json!({ "scene": read.scene(), "encoding": read.encoding().name() });
        found.drawings.insert(link.target.clone(), scene);
        true
    }

    fn embed_base(&self, link: &Link, path: &str, found: &mut Found) {
        let view = link.heading.as_deref();
        let key = format!("embed:{}{}", link.target, anchored(view));
        if found.bases.contains_key(&key) {
            return;
        }
        let base = match (self.reads)(path) {
            Some(text) => self.base(Some(path), &text, view),
            None => of_base(Some(path), Err("The base can't be read.".into())),
        };
        found.bases.insert(key, base);
    }

    fn embed(&self, link: &Link, path: &str, depth: usize, found: &mut Found) {
        let block = link.block.as_ref().map(|it| format!("^{it}"));
        let anchor = block.as_deref().or(link.heading.as_deref());
        let key = format!("{}{}", link.target, anchored(anchor));
        if found.embeds.contains_key(&key) {
            return;
        }
        // One that embeds itself whole would never end.
        if anchor.is_none() && !found.seen.insert(path.to_owned()) {
            found.embeds.insert(key, String::new());
            return;
        }
        let Some(whole) = (self.reads)(path) else { return };
        let part = sections::part(&whole, anchor).unwrap_or_default();
        // Its links by their paths: a name means the file closest to the note
        // it stands in, not to the one it is shown in.
        let text = absolute(part, path, self.index.resolver());
        let note = parser::parse(&text);
        found.embeds.insert(key, text);
        self.collect(&note, path, depth + 1, found);
    }

    fn base(&self, path: Option<&str>, text: &str, view: Option<&str>) -> Value {
        let run = Run {
            index: self.index,
            this: Some(self.path),
            now: self.now.clone(),
            shows: &|_| true,
        };
        of_base(path, run.all(text, view))
    }
}

#[derive(Default)]
struct Found {
    links: BTreeMap<String, Value>,
    embeds: BTreeMap<String, String>,
    bases: BTreeMap<String, Value>,
    /// Excalidraw's scenes, by what names them.
    drawings: BTreeMap<String, Value>,
    /// The notes shown whole.
    seen: HashSet<String>,
}

fn anchored(anchor: Option<&str>) -> String {
    anchor.map(|it| format!("#{it}")).unwrap_or_default()
}

/// The file a Markdown link names: a path from the note's folder, else by
/// Obsidian's rules.
pub fn of_markdown(target: &str, source: &str, resolver: &Resolver) -> Option<Arc<str>> {
    let folder = names::folder(source);
    let from = if folder.is_empty() { target.to_owned() } else { format!("{folder}/{target}") };
    let beside = names::standardized(&from).and_then(|it| resolver.resolve(&it, "").cloned());
    beside.or_else(|| resolver.resolve(target, source).cloned())
}

fn of_color(color: &Color) -> String {
    match color {
        Color::Preset(number) => number.to_string(),
        Color::Hex(color) => color.clone(),
    }
}

fn of_side(side: Side) -> &'static str {
    match side {
        Side::Top => "top",
        Side::Right => "right",
        Side::Bottom => "bottom",
        Side::Left => "left",
    }
}

fn target(path: &str) -> Value {
    json!({ "path": path, "kind": named(Kind::of(path)) })
}

fn named(kind: Kind) -> &'static str {
    match kind {
        Kind::Note => "note",
        Kind::Image => "image",
        Kind::Pdf => "pdf",
        Kind::Base => "base",
        Kind::Drawing => "drawing",
        Kind::Canvas => "canvas",
        Kind::Folder => "folder",
        // A sound or a film is told by its ending there.
        Kind::Audio | Kind::Video | Kind::Other => "other",
    }
}

/// `text`'s `[[links]]` by the paths they mean from `source`, read as before: an
/// alias stays, a name becomes one.
pub fn absolute(text: &str, source: &str, resolver: &Resolver) -> String {
    let mut text = text.to_owned();
    let mut links = parser::parse(&text).links;
    links.retain(|it| !it.is_markdown);
    links.sort_by_key(|it| it.range.start);
    for link in links.into_iter().rev() {
        let Some(path) = resolver.resolve(&link.target, source) else { continue };
        // In a table the bar stays escaped.
        let bar = if text[link.range.clone()].contains("\\|") { "\\|" } else { "|" };
        let block = link.block.as_ref().map(|it| format!("^{it}"));
        let mut inner = names::without_md(path).to_owned();
        inner += &anchored(link.heading.as_deref());
        inner += &anchored(block.as_deref());
        match (&link.alias, &link.heading) {
            (Some(alias), _) => inner += &format!("{bar}{alias}"),
            _ if link.is_embed => {}
            (None, Some(heading)) if link.target.is_empty() => inner += &format!("{bar}{heading}"),
            (None, Some(heading)) => inner += &format!("{bar}{} > {heading}", link.target),
            (None, None) => inner += &format!("{bar}{}", link.target),
        }
        let sign = if link.is_embed { "!" } else { "" };
        text.replace_range(link.range, &format!("{sign}[[{inner}]]"));
    }
    text
}

fn of_query(table: Result<query::Table, String>) -> Value {
    let (table, error) = match table {
        Ok(table) => (table, None),
        Err(error) => (query::Table::default(), Some(error)),
    };
    let cell = |it: &query::Cell| match &it.path {
        Some(path) => json!({ "t": it.text, "p": path }),
        None => json!({ "t": it.text }),
    };
    let row = |it: &Vec<query::Cell>| it.iter().map(cell).collect::<Vec<_>>();
    json!({
        "columns": table.columns,
        "error": error,
        "truncated": table.is_cut,
        "rows": table.rows.iter().map(row).collect::<Vec<_>>(),
    })
}

fn of_base(path: Option<&str>, tables: Result<(Vec<Table>, usize), String>) -> Value {
    let (tables, selected, problem) = match tables {
        Ok((tables, selected)) => (tables, selected, None),
        Err(problem) => (Vec::new(), 0, Some(problem)),
    };
    json!({
        "path": path,
        "selected": selected,
        "problem": problem,
        "vault": vault_url(""),
        "views": tables.iter().map(view).collect::<Vec<_>>(),
    })
}

fn view(table: &Table) -> Value {
    let row = |at: usize| {
        let row = &table.rows[at];
        let cell = |cell: &base::Cell| {
            let parts = cell.parts.iter().map(|it| json!([it.text, it.path]));
            let text = || {
                let words = cell.text();
                Some(words).filter(|it| !it.is_empty()).map(Value::String)
            };
            let sort = cell.number.map(|it| json!(it)).or_else(text);
            let state = match cell.state {
                State::Value => "value",
                State::Error => "error",
                State::Unsupported => "unsupported",
            };
            json!({ "t": parts.collect::<Vec<_>>(), "s": sort, "st": state })
        };
        let mut shown = json!({
            "p": row.path,
            "name": names::stem(&row.path),
            "c": row.cells.iter().map(cell).collect::<Vec<_>>(),
        });
        let cover = match &row.cover {
            Some(Cover::Image(path)) => json!({ "image": vault_url(path) }),
            Some(Cover::Color(Color::Hex(color))) => json!({ "color": color }),
            Some(Cover::Remote(address)) => json!({ "remote": address }),
            Some(Cover::Color(Color::Preset(_))) | None => return shown,
        };
        shown["cover"] = cover;
        shown
    };
    let groups = match &table.groups {
        Some(groups) => groups
            .iter()
            .map(|it| json!({ "title": it.title, "rows": it.rows.clone().map(row).collect::<Vec<_>>() }))
            .collect(),
        None => vec![json!({ "title": null, "rows": (0..table.rows.len()).map(row).collect::<Vec<_>>() })],
    };
    let columns = table.columns.iter().map(|it| json!({ "id": it.id, "title": it.title }));
    json!({
        "name": table.name,
        "type": table.kind,
        "drawnAs": match table.drawn {
            Drawn::Table => "table",
            Drawn::Cards => "cards",
            Drawn::List => "list",
        },
        "matched": table.matched,
        "error": table.error,
        "notices": table.notices,
        "columns": columns.collect::<Vec<_>>(),
        "summaries": table.summaries,
        "cardSize": table.card_size,
        "imageFit": table.image_fit,
        "imageAspectRatio": table.image_ratio,
        "groups": groups,
    })
}

/// Where the page finds a file of the vault.
fn vault_url(path: &str) -> String {
    format!("{SCHEME}://vault/{}", encoded(path))
}

/// `path` as an address has it, its folders apart.
fn encoded(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for byte in path.bytes() {
        match byte {
            b'/' | b'-' | b'_' | b'.' | b'~' => out.push(byte.into()),
            it if it.is_ascii_alphanumeric() => out.push(it.into()),
            it => out.push_str(&format!("%{it:02X}")),
        }
    }
    out
}
