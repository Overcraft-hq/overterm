//! A drawing as Obsidian's Excalidraw plugin keeps it, so that one drawn here
//! opens there and the other way.
//!
//! A `.excalidraw.md` is Markdown: what the person wrote, then `# Excalidraw
//! Data` with the text of every text element, so that search and links see
//! it, the plugin's own sections, and the scene under `## Drawing`, as JSON
//! or packed by lz-string. A `.excalidraw` is the scene's JSON alone.
//!
//! Only the text elements and the scene are ever written again; every other
//! byte stays as it was. The scene is opaque here: whoever draws it packs it
//! and unpacks it.

use std::collections::HashMap;
use std::fs;
use std::ops::Range;

use jiff::ZonedDateTime;
use serde_json::{Value as Json, json};

use crate::dates;
use crate::parser::Note;
use crate::vault::{Kind, Problem, Vault};

/// How a scene is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Json,
    /// lz-string's base64, in lines of 256.
    Compressed,
}

impl Encoding {
    /// As the plugin's file says it, and the page that draws.
    pub fn name(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Compressed => "compressed-json",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        [Self::Json, Self::Compressed].into_iter().find(|it| it.name() == name)
    }
}

/// A text element's words, and its id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Text {
    pub id: String,
    pub text: String,
}

/// A drawing's file, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drawing<'a> {
    file: &'a str,
    encoding: Encoding,
    /// Of Markdown: where the text elements and the name of the encoding are.
    parts: Option<(Range<usize>, Range<usize>)>,
    scene: Range<usize>,
}

impl<'a> Drawing<'a> {
    /// None for Markdown that isn't laid out as the plugin does it: it is
    /// shown as text then, and never written as a drawing.
    pub fn parse(file: &'a str, is_markdown: bool) -> Option<Self> {
        if !is_markdown {
            let scene = 0..file.len();
            return Some(Self { file, encoding: Encoding::Json, parts: None, scene });
        }
        let data = line(file, "# Excalidraw Data", 0)?;
        let texts = line(file, "## Text Elements", data.end)?;
        // A text element may hold such a line of its own: the scene's has a
        // fence under it.
        let (drawing, name, encoding) = lines(file, "## Drawing", texts.end).find_map(|line| {
            let fence = file[line.end..].strip_prefix("```")?;
            let start = file.len() - fence.len();
            let name = start..start + fence.find('\n')?;
            let encoding = match file[name.clone()].trim() {
                "json" => Encoding::Json,
                "compressed-json" => Encoding::Compressed,
                _ => return None,
            };
            Some((line, name, encoding))
        })?;
        let scene = name.end + 1..name.end + 1 + file[name.end + 1..].find("\n```")?;
        // `%%` hides the scene in Obsidian's reading view; the plugin's other
        // sections are between it and the texts.
        let between = &file[texts.end..drawing.start];
        let hidden = ["%%\n", "%%\r\n"].iter().find(|mark| between.ends_with(**mark));
        let end = between.len() - hidden.map_or(0, |mark| mark.len());
        let others = ["## Element Links", "## Embedded Files"];
        let others = others.iter().filter_map(|other| line(&between[..end], other, 0));
        let end = others.map(|other| other.start).min().unwrap_or(end);
        let texts = texts.end..texts.end + end;
        Some(Self { file, encoding, parts: Some((texts, name)), scene })
    }

    pub fn encoding(&self) -> Encoding {
        self.encoding
    }

    pub fn scene(&self) -> &'a str {
        &self.file[self.scene.clone()]
    }

    /// The text elements: each its words, then ` ^` and its id at the end of
    /// a line, and an empty line.
    pub fn texts(&self) -> Vec<Text> {
        let Some((texts, _)) = &self.parts else { return Vec::new() };
        let section = &self.file[texts.clone()];
        let mut texts = Vec::new();
        let (mut start, mut at) = (0, 0);
        for line in section.split_inclusive('\n') {
            let end = at + line.trim_end_matches(['\n', '\r']).len();
            at += line.len();
            let is_last = matches!(section[at..].bytes().next(), None | Some(b'\n' | b'\r'));
            let Some((_, id)) = section[start..end].rsplit_once(" ^").filter(|_| is_last) else {
                continue;
            };
            if !id.is_empty() && !id.contains(char::is_whitespace) {
                let text = section[start..end - id.len() - 2].trim_start_matches(['\n', '\r']);
                texts.push(Text { id: id.to_owned(), text: text.to_owned() });
                start = at;
            }
        }
        texts
    }

    /// [`updated`](Self::updated), where what comes of it is the drawing that was drawn: a
    /// scene is written into no file from which it wouldn't be read again.
    pub fn redrawn(&self, scene: &str, encoding: Encoding, texts: &[Text]) -> Option<String> {
        if scene.trim().is_empty() || scene.contains("\n```") {
            return None;
        }
        let file = self.updated(scene, encoding, texts);
        // A plain one has no name of its encoding, and is JSON alone.
        let is_same = Drawing::parse(&file, self.parts.is_some()).is_some_and(|it| {
            it.scene() == scene && (it.encoding == encoding || self.parts.is_none())
        });
        is_same.then_some(file)
    }

    /// The file with another scene and the text elements in it. A plain
    /// `.excalidraw` has room for the JSON alone.
    pub fn updated(&self, scene: &str, encoding: Encoding, texts: &[Text]) -> String {
        let Some((old, name)) = &self.parts else { return scene.to_owned() };
        debug_assert!(!scene.contains("\n```"), "neither JSON nor base64");
        let file = self.file;
        let mut out = file[..old.start].to_owned();
        for Text { id, text } in texts {
            out += &format!("{text} ^{id}\n\n");
        }
        out += &file[old.end..name.start];
        out += encoding.name();
        out += &file[name.end..self.scene.start];
        out += scene;
        out + &file[self.scene.end..]
    }
}

/// Where the lines that are exactly `wanted` are, their endings too.
fn lines<'t>(text: &'t str, wanted: &'t str, from: usize) -> impl Iterator<Item = Range<usize>> {
    let found = text[from..].match_indices(wanted).map(move |(at, _)| from + at);
    found.filter_map(move |at| {
        let after = &text[at + wanted.len()..];
        let ending = if after.starts_with("\r\n") { 2 } else { 1 };
        let is_line = (at == 0 || text[..at].ends_with('\n'))
            && after.get(ending - 1..).is_some_and(|rest| rest.starts_with('\n'));
        is_line.then_some(at..at + wanted.len() + ending)
    })
}

fn line(text: &str, wanted: &str, from: usize) -> Option<Range<usize>> {
    lines(text, wanted, from).next()
}

/// Whether a file is a drawing: by its name, or by the property the plugin
/// gives one it calls `.md`.
pub fn is_drawing(path: &str, note: Option<&Note>) -> bool {
    Kind::of(path) == Kind::Drawing
        || note.is_some_and(|note| note.property("excalidraw-plugin").is_some())
}

/// Whether `text` at `path` is laid out as one, and is to be shown so.
pub fn is_drawn(path: &str, text: &str) -> bool {
    Kind::of(path) == Kind::Drawing
        || (Kind::of(path) == Kind::Note
            // Asked of every note that is opened: most say nothing of it.
            && text.contains("excalidraw-plugin")
            && is_drawing(path, Some(&crate::parser::parse(text)))
            && Drawing::parse(text, true).is_some())
}

/// What the plugin puts first in a new drawing.
const FRONT_MATTER: &str = "---\n\nexcalidraw-plugin: parsed\ntags: [excalidraw]\n\n---\n\
    ==⚠  Switch to EXCALIDRAW VIEW in the MORE OPTIONS menu of this document. ⚠== \
    You can decompress Drawing data with the command palette: 'Decompress current Excalidraw file'. \
    For more info check in plugin settings under 'Saving'\n\n";

/// A scene with nothing in it, as Excalidraw writes one.
pub const EMPTY: &str = "{
\t\"type\": \"excalidraw\",
\t\"version\": 2,
\t\"source\": \"https://github.com/Overcraft-hq/overterm\",
\t\"elements\": [],
\t\"appState\": {
\t\t\"gridSize\": null,
\t\t\"viewBackgroundColor\": \"#ffffff\"
\t},
\t\"files\": {}
}";

/// A new drawing's file: `template`, when that is one, else an empty scene.
/// It is JSON until something is drawn and saved.
pub fn new(is_markdown: bool, template: Option<&str>) -> String {
    let template = template.filter(|text| Drawing::parse(text, is_markdown).is_some());
    match template {
        Some(template) => template.to_owned(),
        None if is_markdown => format!(
            "{FRONT_MATTER}# Excalidraw Data\n\n## Text Elements\n%%\n## Drawing\n```json\n{EMPTY}\n```\n%%"
        ),
        None => EMPTY.to_owned(),
    }
}

/// What the plugin's own settings say of new drawings; they are never
/// written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub folder: String,
    pub prefix: String,
    /// In a new drawing's name, as Moment writes it.
    pub date_format: String,
    /// `.excalidraw.md`, else `.md`.
    pub has_own_extension: bool,
    pub is_compressed: bool,
    pub template: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            folder: "Excalidraw".to_owned(),
            prefix: "Drawing ".to_owned(),
            date_format: "YYYY-MM-DD HH.mm.ss".to_owned(),
            has_own_extension: true,
            is_compressed: true,
            template: "Excalidraw/Template.excalidraw".to_owned(),
        }
    }
}

impl Settings {
    /// The plugin's defaults, where it says nothing.
    pub fn read(vault: &Vault) -> Self {
        const FILE: &str = ".obsidian/plugins/obsidian-excalidraw-plugin/data.json";
        let text = fs::read_to_string(vault.root().join(FILE)).unwrap_or_default();
        let json: Json = serde_json::from_str(&text).unwrap_or(Json::Null);
        let normal = Self::default();
        let text = |key: &str, normal: String| json[key].as_str().map_or(normal, str::to_owned);
        let flag = |key: &str| json[key].as_bool().unwrap_or(true);
        Self {
            folder: text("folder", normal.folder),
            prefix: text("drawingFilenamePrefix", normal.prefix),
            date_format: text("drawingFilenameDateTime", normal.date_format),
            has_own_extension: flag("useExcalidrawExtension"),
            is_compressed: flag("compress"),
            template: text("templateFilePath", normal.template),
        }
    }

    /// How a drawing is saved.
    pub fn encoding(&self) -> Encoding {
        if self.is_compressed { Encoding::Compressed } else { Encoding::Json }
    }

    /// A new drawing's name, and its extension.
    pub fn file_name(&self, at: &ZonedDateTime) -> (String, &'static str) {
        let name = format!("{}{}", self.prefix, dates::moment(at, &self.date_format));
        let extension = if self.has_own_extension { "excalidraw.md" } else { "md" };
        (if name.trim().is_empty() { "Drawing".to_owned() } else { name }, extension)
    }

    /// The path of the drawing a new one starts as, with `.md` or without.
    pub fn template(&self, vault: &Vault) -> Option<String> {
        let path = self.template.trim_start_matches('/');
        let spellings = [path.to_owned(), format!("{path}.md")];
        spellings.into_iter().find(|it| !path.is_empty() && vault.exists(it))
    }
}

impl Vault {
    /// A new drawing in `folder`, or in the plugin's own, called and started
    /// as the plugin would.
    pub fn make_drawing(
        &self,
        folder: Option<&str>,
        at: &ZonedDateTime,
    ) -> Result<String, Problem> {
        let settings = Settings::read(self);
        let folder = folder.unwrap_or_else(|| settings.folder.trim_matches(['/', ' ']));
        let (name, extension) = settings.file_name(at);
        let path = self.free_name(&name, extension, folder);
        let template = settings.template(self).and_then(|path| self.read(&path).ok());
        self.add(&path, new(true, template.as_deref()).as_bytes())?;
        Ok(path)
    }
}

/// Boxes and arrows between them, laid out: what something depends on is
/// drawn under it. What Overterm holds is drawn into a vault by way of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagram {
    pub title: String,
    boxes: Vec<Box>,
    arrows: Vec<Arrow>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Box {
    pub id: String,
    /// Its name, then smaller facts.
    pub lines: Vec<String>,
    /// Where it comes from: `path:line` in a checkout, a note, an address.
    pub link: Option<String>,
}

/// From what depends to what it depends on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Arrow {
    pub from: String,
    pub to: String,
    pub label: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Diagram {
    /// More boxes than this aren't a picture: the others are left out.
    pub const MOST: usize = 60;
    const WIDTH: f64 = 240.0;
    const LINE: f64 = 22.0;
    const COLUMN_GAP: f64 = 60.0;
    const ROW_GAP: f64 = 110.0;

    /// Arrows from a box to itself, or to one that isn't there, are left out.
    pub fn new(title: &str, boxes: Vec<Box>, mut arrows: Vec<Arrow>) -> Self {
        let is_there = |id: &str| boxes.iter().any(|it| it.id == id);
        arrows.retain(|it| it.from != it.to && is_there(&it.from) && is_there(&it.to));
        Self { title: title.to_owned(), boxes, arrows }
    }

    pub fn boxes(&self) -> &[Box] {
        &self.boxes
    }

    pub fn arrows(&self) -> &[Arrow] {
        &self.arrows
    }

    /// Each box's row from the bottom, in the boxes' order: 0 for what
    /// depends on nothing, else one above the highest it depends on. Of
    /// boxes that depend on each other in a circle, the circle is cut where
    /// it closes.
    pub fn layers(&self) -> Vec<usize> {
        let mut places = HashMap::new();
        for (at, it) in self.boxes.iter().enumerate() {
            places.entry(&*it.id).or_insert(at);
        }
        let mut under = vec![Vec::new(); self.boxes.len()];
        for arrow in &self.arrows {
            under[places[&*arrow.from]].push(places[&*arrow.to]);
        }
        let mut layers = vec![0; self.boxes.len()];
        let mut is_open = vec![false; self.boxes.len()];
        let mut is_done = vec![false; self.boxes.len()];
        for first in 0..self.boxes.len() {
            // Each box on the way, and which of those under it is next.
            let mut way = vec![(first, 0)];
            while let Some((at, next)) = way.last_mut() {
                let at = *at;
                is_open[at] = true;
                if let Some(&below) = under[at].get(*next).filter(|_| !is_done[at]) {
                    if !is_done[below] && !is_open[below] {
                        way.push((below, 0));
                        continue;
                    }
                    *next += 1;
                    let depth = if is_done[below] { layers[below] } else { 0 };
                    layers[at] = layers[at].max(depth + 1);
                } else {
                    (is_open[at], is_done[at]) = (false, true);
                    way.pop();
                }
            }
        }
        layers
    }

    /// Where each box goes, the first [`MOST`](Self::MOST) of them: a row a
    /// layer, each in the middle of the widest.
    pub fn frames(&self) -> Vec<Frame> {
        let layers = &self.layers()[..self.boxes.len().min(Self::MOST)];
        let height = |it: &Box| 24.0 + it.lines.len().max(1) as f64 * Self::LINE;
        let step = Self::WIDTH + Self::COLUMN_GAP;
        let count = |layer| layers.iter().filter(|it| **it == layer).count();
        let top = layers.iter().max().map_or(0, |top| top + 1);
        let widest = (0..top).map(count).max().unwrap_or(0);
        let mut frames =
            vec![Frame { x: 0.0, y: 0.0, width: Self::WIDTH, height: 0.0 }; layers.len()];
        let mut y = 80.0;
        for layer in (0..top).rev() {
            let mut x = (widest - count(layer)) as f64 * step / 2.0;
            let mut tallest = 0.0_f64;
            for (at, _) in layers.iter().enumerate().filter(|(_, it)| **it == layer) {
                let height = height(&self.boxes[at]);
                frames[at] = Frame { x, y, height, ..frames[at] };
                tallest = tallest.max(height);
                x += step;
            }
            if tallest > 0.0 {
                y += tallest + Self::ROW_GAP;
            }
        }
        frames
    }

    /// Excalidraw's element skeletons: the title, the boxes, and the arrows
    /// bound to them.
    pub fn skeletons(&self) -> Vec<Json> {
        let frames = self.frames();
        let mut out =
            vec![json!({"type": "text", "x": 0, "y": 0, "text": self.title, "fontSize": 28})];
        let mut places = HashMap::new();
        for (it, frame) in self.boxes.iter().zip(&frames) {
            places.entry(&*it.id).or_insert(frame);
            let mut element = json!({
                "type": "rectangle", "id": it.id,
                "x": frame.x, "y": frame.y, "width": frame.width, "height": frame.height,
                "label": {"text": it.lines.join("\n"), "fontSize": 16}, "roundness": {"type": 3},
            });
            if let Some(link) = &it.link {
                element["link"] = json!(link);
            }
            out.push(element);
        }
        for (at, arrow) in self.arrows.iter().enumerate() {
            let ends = places.get(&*arrow.from).zip(places.get(&*arrow.to));
            let Some((from, to)) = ends else { continue };
            let (x, y) = (from.x + from.width / 2.0, from.y + from.height);
            let mut element = json!({
                "type": "arrow", "id": format!("edge-{at}"), "x": x, "y": y,
                "width": to.x + to.width / 2.0 - x, "height": to.y - y,
                "start": {"id": arrow.from}, "end": {"id": arrow.to},
            });
            if let Some(label) = &arrow.label {
                element["label"] = json!({"text": label});
            }
            out.push(element);
        }
        out
    }

    /// With every word masked: a vault syncs, and names and images can carry
    /// secrets.
    pub fn masked(&self, masked: &dyn Fn(&str) -> String) -> Self {
        let mut out = self.clone();
        out.title = masked(&out.title);
        for it in &mut out.boxes {
            it.lines.iter_mut().chain(&mut it.link).for_each(|word| *word = masked(word));
        }
        out.arrows.iter_mut().filter_map(|it| it.label.as_mut()).for_each(|it| *it = masked(it));
        out
    }
}
