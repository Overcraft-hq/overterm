//! An Obsidian canvas: a `.canvas` file of JSON Canvas 1.0
//! (<https://jsoncanvas.org>), cards on a plane joined by edges.
//!
//! Read only: Overterm never writes one. What isn't the specification's, or
//! misses a field it requires, is left out rather than guessed.

use std::collections::HashSet;

use serde_json::Value as Json;

use crate::parser::{self, Link};
use crate::vault;

/// One bigger isn't read: Obsidian's are kilobytes.
pub const MAX_BYTES: u64 = 20 << 20;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Canvas {
    /// In the file's order: the first is drawn lowest.
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub id: String,
    pub card: Card,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub color: Option<Color>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Card {
    /// Markdown.
    Text(String),
    /// A file of the vault, its path from the vault's folder; `part` is
    /// `#Heading` or `#^block`.
    File {
        path: String,
        part: Option<String>,
    },
    Link(String),
    Group {
        label: Option<String>,
        background: Option<String>,
        style: Option<Style>,
    },
}

/// How a group's picture fills it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Cover,
    Ratio,
    Repeat,
}

/// One of the six colours of the theme, or `#rrggbb` in one of CSS's
/// lengths. It goes into a page's style, so nothing but these.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Color {
    Preset(u8),
    Hex(String),
}

/// The page a card or an embed of a PDF opens at: `page=3`.
pub fn page(anchor: &str) -> Option<u32> {
    let (name, page) = anchor.split_once('=')?;
    page.parse().ok().filter(|page| name.eq_ignore_ascii_case("page") && *page > 0)
}

impl Color {
    pub fn parse(text: &str) -> Option<Self> {
        if let [digit @ b'1'..=b'6'] = text.as_bytes() {
            return Some(Self::Preset(digit - b'0'));
        }
        let digits = text.strip_prefix('#')?;
        let is_hex = digits.bytes().all(|byte| byte.is_ascii_hexdigit());
        (is_hex && matches!(digits.len(), 3 | 4 | 6 | 8)).then(|| Self::Hex(text.to_owned()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edge {
    pub id: String,
    pub from: End,
    pub to: End,
    pub color: Option<Color>,
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct End {
    /// A card's id.
    pub node: String,
    pub side: Option<Side>,
    pub is_arrow: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

impl Canvas {
    /// None when it isn't a JSON object. Nothing is an empty canvas, as
    /// Obsidian makes a new one.
    pub fn parse(text: &str) -> Option<Self> {
        if text.trim().is_empty() {
            return Some(Self::default());
        }
        let json: Json = serde_json::from_str(text).ok()?;
        let object = json.as_object()?;
        let list = |key: &str| object.get(key).and_then(Json::as_array).into_iter().flatten();
        let mut ids = HashSet::new();
        let nodes = list("nodes").filter_map(node).filter(|node| ids.insert(node.id.clone()));
        let nodes: Vec<Node> = nodes.collect();
        let mut edge_ids = HashSet::new();
        let edges = list("edges")
            .filter_map(edge)
            .filter(|edge| ids.contains(&edge.from.node) && ids.contains(&edge.to.node))
            .filter(|edge| edge_ids.insert(edge.id.clone()))
            .collect();
        Some(Self { nodes, edges })
    }

    /// The files its cards show, each a link to Obsidian: a note is told of
    /// the canvases it is on. Their paths are from the vault's folder.
    pub fn card_links(&self) -> Vec<Link> {
        let links = self.nodes.iter().filter_map(|node| {
            let Card::File { path, part } = &node.card else { return None };
            let part = part.as_deref().map(|part| &part[1..]);
            let block = part.and_then(|part| part.strip_prefix('^'));
            Some(Link {
                target: path.clone(),
                heading: part.filter(|_| block.is_none()).map(str::to_owned),
                block: block.map(str::to_owned),
                alias: None,
                is_embed: true,
                is_markdown: false,
                is_property: false,
                range: 0..0,
                target_range: 0..0,
                line: 0,
                context: format!("Card: {}", vault::title(path)).into(),
            })
        });
        links.collect()
    }

    /// The links its text cards write, read as a note's. Their places are in
    /// a card, not in the file, and are left out.
    pub fn text_links(&self) -> Vec<Link> {
        let mut links = Vec::new();
        for node in &self.nodes {
            let Card::Text(text) = &node.card else { continue };
            links.extend(parser::parse(text).links.into_iter().map(|link| Link {
                range: 0..0,
                target_range: 0..0,
                line: 0,
                ..link
            }));
        }
        links
    }
}

fn text(json: &Json, key: &str) -> Option<String> {
    json[key].as_str().map(str::to_owned)
}

fn node(json: &Json) -> Option<Node> {
    // The specification says integers; another program may have written less.
    let number = |key: &str| json[key].as_f64().filter(|number| number.is_finite());
    let card = match json["type"].as_str()? {
        "text" => Card::Text(text(json, "text")?),
        "file" => Card::File {
            path: text(json, "file").filter(|path| !path.is_empty())?,
            part: text(json, "subpath").filter(|part| part.starts_with('#') && part.len() > 1),
        },
        "link" => Card::Link(text(json, "url")?),
        "group" => Card::Group {
            label: text(json, "label"),
            background: text(json, "background"),
            style: match json["backgroundStyle"].as_str() {
                Some("cover") => Some(Style::Cover),
                Some("ratio") => Some(Style::Ratio),
                Some("repeat") => Some(Style::Repeat),
                _ => None,
            },
        },
        _ => return None,
    };
    Some(Node {
        id: text(json, "id")?,
        card,
        x: number("x")?,
        y: number("y")?,
        width: number("width")?.max(0.0),
        height: number("height")?.max(0.0),
        color: json["color"].as_str().and_then(Color::parse),
    })
}

fn edge(json: &Json) -> Option<Edge> {
    let end = |node: &str, side: &str, end: &str, is_arrow: bool| {
        Some(End {
            node: text(json, node)?,
            side: match json[side].as_str() {
                Some("top") => Some(Side::Top),
                Some("right") => Some(Side::Right),
                Some("bottom") => Some(Side::Bottom),
                Some("left") => Some(Side::Left),
                _ => None,
            },
            is_arrow: match json[end].as_str() {
                Some("arrow") => true,
                Some("none") => false,
                _ => is_arrow,
            },
        })
    };
    Some(Edge {
        id: text(json, "id")?,
        from: end("fromNode", "fromSide", "fromEnd", false)?,
        to: end("toNode", "toSide", "toEnd", true)?,
        color: json["color"].as_str().and_then(Color::parse),
        label: text(json, "label"),
    })
}

/// Its links, and how many of them, the first, are cards.
pub(crate) fn links_of(text: &str) -> Option<(Vec<Link>, usize)> {
    let canvas = Canvas::parse(text)?;
    let mut links = canvas.card_links();
    let cards = links.len();
    links.extend(canvas.text_links());
    Some((links, cards))
}
