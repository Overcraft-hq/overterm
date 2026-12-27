//! How deep into itself a drawing goes, and how much there is of it, found
//! before any of it is drawn. `usvg` follows what one part of a drawing names
//! of another by calling itself, and `resvg` draws what comes of it the same
//! way. So a small file whose parts name each other in a long row, or in a
//! circle, fills the stack, and that ends the program: no panic is caught.
//! `usvg` itself looks for circles of two and stops at 1,024 elements in one
//! another.
//!
//! Here the way it will go is walked first: each element with what it is
//! handed from above (fills, strokes and markers come down, a `clip-path`, a
//! `mask` and a `filter` don't), with what its attributes, the style sheets
//! and its own `style` name, and `use` with what it repeats. Of two values
//! for one property both count: the walk may find more than is drawn, never
//! less.

use std::collections::HashMap;
use std::rc::Rc;

use resvg::usvg::roxmltree::{Document, Node, NodeId};
use simplecss::{AttributeOperator, DeclarationTokenizer, PseudoClass, Rule, StyleSheet};
use svgtypes::{FilterValue, FilterValueListParser, FuncIRI, IRI, Paint};

/// Elements in one another, each that another names counted as [`NAMED`].
/// `svg::STACK` is made for it.
pub const LEVELS: u32 = 1_000;

/// What following a name costs, in elements: about what it takes of the
/// stack, and mostly a picture of its own to draw into. So a mask may be
/// masked by another, and that by the next, sixty times.
const NAMED: u32 = 16;

/// Elements, those that `use` repeats counted each time.
const ELEMENTS: u64 = 500_000;

/// Elements, all counted as often as they are drawn: a pattern's for each
/// shape it fills.
const DRAWN: u64 = 5_000_000;

/// Of one selector (`g > .a .b`), which is compared by a call for each.
const SELECTOR: usize = 64;

/// A drawing has more in it than is drawn here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooMuch;

type Result<T> = std::result::Result<T, TooMuch>;

pub fn check(document: &Document) -> Result<()> {
    let mut walk = Walk::new(document)?;
    let size = walk.visit(document.root_element(), &Rc::default(), &Rc::default(), 1)?;
    if size.elements > ELEMENTS || size.drawn > DRAWN { Err(TooMuch) } else { Ok(()) }
}

/// The properties that name somebody and are handed down.
const PAINTS: [&str; 5] = ["fill", "stroke", "marker-start", "marker-mid", "marker-end"];

/// Of those, the ones that aren't markers.
const COLOURS: usize = 2;

type Paints = [Vec<Whom>; PAINTS.len()];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Whom {
    One(NodeId),
    /// `context-fill` and `context-stroke`: the number of it in [`PAINTS`].
    Context(usize),
}

/// What `usvg` knows of the way it came, wherever that led.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
struct Way {
    /// In a `clipPath`, where nothing is filled, masked or filtered.
    clips: bool,
    /// The markers it is in: none is drawn within itself.
    markers: Vec<NodeId>,
    /// Of the `use`, or of the shape with the marker.
    context: [Vec<NodeId>; COLOURS],
}

#[derive(Debug, Clone, Copy)]
struct Size {
    levels: u32,
    elements: u64,
    drawn: u64,
}

struct Walk<'a, 'input> {
    document: &'a Document<'input>,
    /// Of those with one name `usvg` takes the first for `use`, the last for
    /// the rest: here these two are both meant.
    names: HashMap<&'a str, Vec<NodeId>>,
    /// Those of the style sheets that say something of what is followed.
    rules: Vec<Rule<'a>>,
    /// What an element is handed where it stands: what it is drawn with when
    /// it is named.
    places: HashMap<NodeId, Rc<Paints>>,
    sizes: HashMap<(NodeId, Rc<Paints>, Rc<Way>), Size>,
    steps: u64,
}

impl<'a, 'input> Walk<'a, 'input> {
    fn new(document: &'a Document<'input>) -> Result<Self> {
        let mut names: HashMap<&str, Vec<NodeId>> = HashMap::new();
        let mut depths: HashMap<NodeId, u32> = HashMap::new();
        let mut sheet = StyleSheet::new();
        // All of them, drawn or not: `usvg` reads them all.
        for element in document.descendants().filter(Node::is_element) {
            let above = element.parent().and_then(|parent| depths.get(&parent.id()));
            let depth = above.map_or(1, |above| above + 1);
            if depth > LEVELS || depths.len() as u64 >= ELEMENTS {
                return Err(TooMuch);
            }
            depths.insert(element.id(), depth);
            if may_be_named(element.tag_name().name()) {
                for name in element.attributes().filter(|attribute| attribute.name() == "id") {
                    let known = names.entry(name.value()).or_default();
                    known.truncate(1);
                    known.push(element.id());
                }
            }
            if element.has_tag_name("style")
                && matches!(element.attribute("type"), None | Some("text/css"))
            {
                sheet.parse_more(element.text().unwrap_or_default());
            }
        }
        let mut rules = sheet.rules;
        // A step is written with a space on each side, or one.
        if rules.iter().any(|rule| rule.selector.to_string().matches(' ').count() > 2 * SELECTOR) {
            return Err(TooMuch);
        }
        rules.retain(|rule| rule.declarations.iter().any(|said| is_followed(said.name)));
        let (places, sizes) = (HashMap::new(), HashMap::new());
        Ok(Self { document, names, rules, places, sizes, steps: 0 })
    }

    /// `element` and all that is drawn for it, `level` elements down.
    fn visit(
        &mut self,
        element: Node<'a, 'input>,
        above: &Rc<Paints>,
        way: &Rc<Way>,
        level: u32,
    ) -> Result<Size> {
        self.steps += 1;
        if level > LEVELS || self.steps > DRAWN || self.sizes.len() as u64 > 2 * ELEMENTS {
            return Err(TooMuch);
        }
        let key = (element.id(), Rc::clone(above), Rc::clone(way));
        if let Some(size) = self.sizes.get(&key) {
            return if level + size.levels > LEVELS + 1 { Err(TooMuch) } else { Ok(*size) };
        }
        let tag = element.tag_name().name();
        let way = &if tag == "clipPath" {
            Rc::new(Way { clips: true, ..Way::default() })
        } else {
            Rc::clone(way)
        };
        let (paints, named) = self.said(element, above, way.clips);
        let mut size = Size { levels: 1, elements: 1, drawn: 1 };
        for child in element.children().filter(Node::is_element) {
            if !is_only_named(child.tag_name().name()) {
                let child = self.visit(child, &paints, way, level + 1)?;
                size.levels = size.levels.max(1 + child.levels);
                size.elements = size.elements.saturating_add(child.elements);
                size.drawn = size.drawn.saturating_add(child.drawn);
            }
        }

        let resolved = |paint: usize| -> Vec<NodeId> {
            let whom = paints[paint].iter().map(|whom| match whom {
                Whom::One(one) => std::slice::from_ref(one),
                Whom::Context(paint) => &way.context[*paint],
            });
            whom.flatten().copied().collect()
        };
        let mut marked = Vec::new();
        let mut inside = Rc::clone(way);
        let mut context = Default::default();
        if !way.clips && (is_shape(tag) || is_written(tag) || tag == "use") {
            context = [resolved(0), resolved(1)];
            if is_shape(tag) {
                marked = (COLOURS..PAINTS.len()).flat_map(resolved).collect();
                marked.retain(|marker| !way.markers.contains(marker));
            }
            if context != way.context {
                inside = Rc::new(Way { context: context.clone(), ..Way::clone(way) });
            }
        }
        for name in named {
            let place = self.place(name);
            let target = self.visit(self.node(name), &place, way, level + NAMED)?;
            size.name(target);
        }
        // Read for a `use` too, and drawn by what it repeats, if at all.
        for name in context.iter().flatten().copied() {
            let place = self.place(name);
            let target = self.visit(self.node(name), &place, way, level + NAMED)?;
            size.name(Size { drawn: if tag == "use" { 0 } else { target.drawn }, ..target });
        }
        for marker in marked {
            let place = self.place(marker);
            let mut way = Way::clone(&inside);
            way.markers.push(marker);
            let target = self.visit(self.node(marker), &place, &Rc::new(way), level + NAMED)?;
            size.name(target);
        }
        if tag == "use" {
            for name in self.linked(element) {
                let target = self.node(name);
                // One that repeats what it is in itself, `usvg` passes over.
                if element.ancestors().all(|above| above != target) {
                    let target = self.visit(target, &paints, &inside, level + NAMED)?;
                    size.name(target);
                    size.elements = size.elements.saturating_add(target.elements);
                }
            }
        }
        self.sizes.insert(key, size);
        Ok(size)
    }

    /// What `element` hands down, and whom it names for itself.
    fn said(
        &self,
        element: Node<'a, 'input>,
        above: &Rc<Paints>,
        clips: bool,
    ) -> (Rc<Paints>, Vec<NodeId>) {
        let mut named = Vec::new();
        let mut paints: [Option<Vec<Whom>>; PAINTS.len()] = Default::default();
        let mut say = |property: &str, value: &str| match property {
            "clip-path" => named.extend(self.named(function(value))),
            "mask" if !clips => named.extend(self.named(function(value))),
            "filter" if !clips => {
                for one in FilterValueListParser::from(value) {
                    if let Ok(FilterValue::Url(name)) = one {
                        named.extend(self.named(Some(name)));
                    }
                }
            }
            _ => {
                for (at, paint) in PAINTS.iter().enumerate() {
                    if *paint == property || (property == "marker" && at >= COLOURS) {
                        let whom = paints[at].get_or_insert_default();
                        match (value.trim(), Paint::from_str(value)) {
                            ("inherit", _) => whom.extend(&above[at]),
                            (_, Ok(Paint::ContextFill)) => whom.push(Whom::Context(0)),
                            (_, Ok(Paint::ContextStroke)) => whom.push(Whom::Context(1)),
                            (_, Ok(Paint::FuncIRI(name, _))) => {
                                whom.extend(self.named(Some(name)).iter().copied().map(Whom::One));
                            }
                            _ => {}
                        }
                    }
                }
            }
        };
        for attribute in element.attributes() {
            say(attribute.name(), attribute.value());
        }
        for rule in self.rules.iter().filter(|rule| rule.selector.matches(&Styled(element))) {
            for one in &rule.declarations {
                say(one.name, one.value);
            }
        }
        for style in element.attributes().filter(|attribute| attribute.name() == "style") {
            for one in DeclarationTokenizer::from(style.value()) {
                say(one.name, one.value);
            }
        }
        let paints = if paints.iter().all(Option::is_none) {
            Rc::clone(above)
        } else {
            let mut at = 0..;
            Rc::new(paints.map(|said| {
                let at = at.next().unwrap_or_default();
                said.unwrap_or_else(|| above[at].clone())
            }))
        };
        if is_linked(element.tag_name().name()) {
            named.extend(self.linked(element));
        }
        named.retain(|name| *name != element.id());
        (paints, named)
    }

    /// What is handed to `element` where it stands.
    fn place(&mut self, element: NodeId) -> Rc<Paints> {
        let mut above = Vec::new();
        let mut paints = Rc::default();
        for one in self.node(element).ancestors().skip(1).filter(Node::is_element) {
            if let Some(known) = self.places.get(&one.id()) {
                paints = Rc::clone(known);
                break;
            }
            above.push(one);
        }
        for one in above.into_iter().rev() {
            (paints, _) = self.said(one, &paints, false);
            self.places.insert(one.id(), Rc::clone(&paints));
        }
        paints
    }

    fn linked(&self, element: Node<'a, 'input>) -> Vec<NodeId> {
        let links = element.attributes().filter(|attribute| attribute.name() == "href");
        let names = links.filter_map(|link| Some(IRI::from_str(link.value()).ok()?.0));
        names.flat_map(|name| self.named(Some(name))).copied().collect()
    }

    fn named(&self, name: Option<&str>) -> &[NodeId] {
        name.and_then(|name| self.names.get(name)).map_or(&[], Vec::as_slice)
    }

    fn node(&self, id: NodeId) -> Node<'a, 'input> {
        self.document.get_node(id).unwrap_or(self.document.root())
    }
}

impl Size {
    fn name(&mut self, target: Self) {
        self.levels = self.levels.max(NAMED + target.levels);
        self.drawn = self.drawn.saturating_add(target.drawn);
    }
}

fn function(value: &str) -> Option<&str> {
    Some(FuncIRI::from_str(value).ok()?.0)
}

fn is_followed(property: &str) -> bool {
    matches!(property, "clip-path" | "mask" | "filter" | "marker") || PAINTS.contains(&property)
}

/// Drawn where it is named, and not where it stands.
fn is_only_named(tag: &str) -> bool {
    matches!(
        tag,
        "clipPath"
            | "defs"
            | "filter"
            | "linearGradient"
            | "marker"
            | "mask"
            | "pattern"
            | "radialGradient"
            | "symbol"
    )
}

/// Any other tag draws nothing where it is named.
fn may_be_named(tag: &str) -> bool {
    let is_plain = matches!(tag, "g" | "image" | "svg" | "switch" | "use");
    is_plain || is_only_named(tag) || is_shape(tag) || is_written(tag)
}

fn is_shape(tag: &str) -> bool {
    matches!(tag, "circle" | "ellipse" | "line" | "path" | "polygon" | "polyline" | "rect")
}

fn is_written(tag: &str) -> bool {
    matches!(tag, "a" | "text" | "textPath" | "tref" | "tspan")
}

/// Whose `href` is followed, `use` aside.
fn is_linked(tag: &str) -> bool {
    matches!(tag, "feImage" | "filter" | "linearGradient" | "pattern" | "radialGradient")
}

/// An element as a selector sees it: as `usvg` has it.
struct Styled<'a, 'input>(Node<'a, 'input>);

impl simplecss::Element for Styled<'_, '_> {
    fn parent_element(&self) -> Option<Self> {
        self.0.parent_element().map(Self)
    }

    fn prev_sibling_element(&self) -> Option<Self> {
        self.0.prev_sibling_element().map(Self)
    }

    fn has_local_name(&self, name: &str) -> bool {
        self.0.tag_name().name() == name
    }

    fn attribute_matches(&self, name: &str, operator: AttributeOperator) -> bool {
        self.0.attribute(name).is_some_and(|value| operator.matches(value))
    }

    fn pseudo_class_matches(&self, class: PseudoClass) -> bool {
        class == PseudoClass::FirstChild && self.prev_sibling_element().is_none()
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    const BOX: &str = "<rect width='9' height='9'";
    const LINE: &str = "<path d='M0 0 L5 0 L5 5'";
    const TILE: &str = "width='5' height='5' patternUnits='userSpaceOnUse'";
    const TIP: &str = "markerWidth='5' markerHeight='5'";

    /// Where a property is given.
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Said {
        Attribute,
        Style,
        Sheet,
    }

    const EVERYWHERE: [Said; 3] = [Said::Attribute, Said::Style, Said::Sheet];

    fn svg(sheet: &str, inside: &str) -> String {
        format!(
            "<svg xmlns='http://www.w3.org/2000/svg' xmlns:xlink='http://www.w3.org/1999/xlink' \
             width='40' height='20'><style>{sheet}</style>{inside}</svg>"
        )
    }

    /// Every way for one part of a drawing to name another: the part called
    /// `a{n}`, which names `before`, and what draws the last of them.
    /// `property` makes an attribute, a style or a class of what it is given.
    type Kind =
        (&'static str, fn(usize, &str, &mut dyn FnMut(&str, &str) -> String) -> String, Drawn);

    #[derive(Clone, Copy)]
    enum Drawn {
        /// By a property of a shape.
        With(&'static str),
        Used,
    }

    const KINDS: [Kind; 20] = [
        ("use", |n, a, _| format!("<g id='a{n}'><use href='#{a}'/></g>"), Drawn::Used),
        ("use of use", |n, a, _| format!("<use id='a{n}' xlink:href='#{a}'/>"), Drawn::Used),
        (
            "symbol",
            |n, a, _| {
                format!(
                    "<symbol id='a{n}' viewBox='0 0 9 9'><use href='#{a}' width='9' \
                     height='9'/></symbol>"
                )
            },
            Drawn::Used,
        ),
        (
            "svg",
            |n, a, _| format!("<svg id='a{n}' width='9' height='9'><use href='#{a}'/></svg>"),
            Drawn::Used,
        ),
        (
            "mask",
            |n, a, say| format!("<mask id='a{n}'>{BOX} fill='#fff' {}/></mask>", say("mask", a)),
            Drawn::With("mask"),
        ),
        (
            "mask of a mask",
            |n, a, say| format!("<mask id='a{n}' {}>{BOX} fill='#fff'/></mask>", say("mask", a)),
            Drawn::With("mask"),
        ),
        (
            "clip-path",
            |n, a, say| format!("<clipPath id='a{n}'>{BOX} {}/></clipPath>", say("clip-path", a)),
            Drawn::With("clip-path"),
        ),
        (
            "clip-path of a clipPath",
            |n, a, say| format!("<clipPath id='a{n}' {}>{BOX}/></clipPath>", say("clip-path", a)),
            Drawn::With("clip-path"),
        ),
        (
            "fill",
            |n, a, say| format!("<pattern id='a{n}' {TILE}>{BOX} {}/></pattern>", say("fill", a)),
            Drawn::With("fill"),
        ),
        (
            "stroke",
            |n, a, say| format!("<pattern id='a{n}' {TILE}>{BOX} {}/></pattern>", say("stroke", a)),
            Drawn::With("stroke"),
        ),
        (
            "fill handed down",
            |n, a, say| {
                format!(
                    "<g {}><pattern id='a{n}' {TILE}><g>{BOX}/></g></pattern></g>",
                    say("fill", a)
                )
            },
            Drawn::With("fill"),
        ),
        (
            "fill of the context",
            |n, a, say| {
                format!(
                    "<pattern id='a{n}' {TILE}><use href='#context' {}/></pattern>",
                    say("fill", a)
                )
            },
            Drawn::With("fill"),
        ),
        (
            "fill of text",
            |n, a, say| {
                format!("<pattern id='a{n}' {TILE}><text {}>a</text></pattern>", say("fill", a))
            },
            Drawn::With("fill"),
        ),
        (
            "marker-start",
            |n, a, say| {
                format!("<marker id='a{n}' {TIP}>{LINE} {}/></marker>", say("marker-start", a))
            },
            Drawn::With("marker-start"),
        ),
        (
            "marker-mid",
            |n, a, say| {
                format!("<marker id='a{n}' {TIP}>{LINE} {}/></marker>", say("marker-mid", a))
            },
            Drawn::With("marker-mid"),
        ),
        (
            "marker-end",
            |n, a, say| {
                format!("<marker id='a{n}' {TIP}>{LINE} {}/></marker>", say("marker-end", a))
            },
            Drawn::With("marker-end"),
        ),
        (
            "filter",
            |n, a, say| {
                format!(
                    "<filter id='a{n}'><feImage href='#r{n}'/></filter><g id='r{n}'>{BOX} \
                     {}/></g>",
                    say("filter", a)
                )
            },
            Drawn::With("filter"),
        ),
        (
            "href of a pattern",
            |n, a, _| format!("<pattern id='a{n}' href='#{a}' {TILE}/>"),
            Drawn::With("fill"),
        ),
        (
            "href of a gradient",
            |n, a, _| format!("<linearGradient id='a{n}' href='#{a}'/>"),
            Drawn::With("fill"),
        ),
        (
            "one after the other",
            |n, a, say| match n % 4 {
                0 => format!("<pattern id='a{n}' {TILE}>{BOX} {}/></pattern>", say("mask", a)),
                1 => format!(
                    "<filter id='a{n}'><feImage href='#r{n}'/></filter><g id='r{n}'>{BOX} {}/></g>",
                    say("fill", a)
                ),
                2 => format!("<marker id='a{n}' {TIP}>{BOX} {}/></marker>", say("filter", a)),
                _ => format!(
                    "<mask id='a{n}'><use href='#u{n}'/></mask><g id='u{n}'>{LINE} {}/></g>",
                    say("marker-end", a)
                ),
            },
            // The last but three is a pattern, and so on.
            Drawn::With("mask"),
        ),
    ];

    /// `depth` parts in a row, or in a circle.
    fn chain(kind: Kind, said: Said, depth: usize, is_round: bool) -> String {
        let (_, part, drawn) = kind;
        let mut sheet = String::new();
        let mut classes = 0;
        let mut say = |property: &str, name: &str| match said {
            Said::Attribute => format!("{property}='url(#{name})'"),
            Said::Style => format!("style='{property}: url(#{name})'"),
            Said::Sheet => {
                classes += 1;
                sheet += &format!(".c{classes} {{ {property}: url(#{name}) }}\n");
                format!("class='c{classes}'")
            }
        };
        let mut inside = format!("{BOX} id='context' fill='context-fill'/>");
        if !is_round {
            inside += &format!("<g id='a0'>{BOX}/></g>");
        }
        for n in 1..=depth {
            let before = if is_round && n == 1 { depth } else { n - 1 };
            inside += &part(n, &format!("a{before}"), &mut say);
        }
        let last = format!("a{depth}");
        let end = match drawn {
            Drawn::Used => format!("<use href='#{last}'/>"),
            Drawn::With(property) => format!("{LINE} {}/>", say(property, &last)),
        };
        svg(&sheet, &format!("<defs>{inside}</defs>{end}"))
    }

    /// A marker isn't drawn within itself, so a circle with one in it ends.
    fn is_drawn_round(kind: Kind) -> bool {
        kind.0.starts_with("marker") || kind.0 == "one after the other"
    }

    fn nested(open: &str, close: &str, times: usize) -> String {
        format!("{}{BOX}/>{}", open.repeat(times), close.repeat(times))
    }

    /// On a stack of its own: that of a test is small for a thousand calls.
    fn check(text: &str) -> Result<()> {
        let check = || {
            let settings = resvg::usvg::roxmltree::ParsingOptions {
                nodes_limit: 2_000_000,
                ..Default::default()
            };
            super::check(&Document::parse_with_options(text, settings).unwrap())
        };
        std::thread::scope(|scope| {
            let checked = std::thread::Builder::new().stack_size(super::super::STACK);
            checked.spawn_scoped(scope, check).unwrap().join().unwrap()
        })
    }

    /// The deepest of each kind that is let through.
    pub fn deepest() -> Vec<(String, Vec<u8>)> {
        let mut all = Vec::new();
        for kind in KINDS {
            for said in EVERYWHERE {
                let depth = (1..=LEVELS as usize)
                    .take_while(|depth| check(&chain(kind, said, *depth, false)).is_ok())
                    .last()
                    .unwrap_or_default();
                assert!(depth >= 25, "{}: {depth}", kind.0);
                all.push((
                    format!("{} {said:?} {depth}", kind.0),
                    chain(kind, said, depth, false).into_bytes(),
                ));
                if is_drawn_round(kind) {
                    let round = chain(kind, said, 4, true);
                    assert_eq!(check(&round), Ok(()), "{}", kind.0);
                    all.push((format!("{} {said:?} in a circle", kind.0), round.into_bytes()));
                }
            }
        }
        let many = LEVELS as usize - 40;
        let clips = format!("<clipPath id='c'>{BOX}/></clipPath>");
        for (name, before, inside) in [
            ("g", "", nested("<g>", "</g>", many)),
            ("opacity", "", nested("<g opacity='.9'>", "</g>", many)),
            ("clipped", &*clips, nested("<g clip-path='url(#c)'>", "</g>", many)),
            ("svg", "", nested("<svg width='9' height='9'>", "</svg>", many)),
            ("switch", "", nested("<switch>", "</switch>", many)),
            (
                "tspan",
                "",
                format!("<text>{}a{}</text>", "<tspan>".repeat(many), "</tspan>".repeat(many)),
            ),
        ] {
            let text = svg("", &format!("{before}{inside}"));
            assert_eq!(check(&text), Ok(()), "{name}");
            all.push((name.to_owned(), text.into_bytes()));
        }
        let selector = format!("{}rect", "g > ".repeat(SELECTOR - 1));
        let sheet = format!("{selector} {{ fill: red }}");
        let text = svg(&sheet, &nested("<g>", "</g>", many));
        assert_eq!(check(&text), Ok(()));
        all.push(("selector".to_owned(), text.into_bytes()));
        all
    }

    /// Of each kind one that no stack is enough for: a long row, and circles.
    pub fn too_deep() -> Vec<(String, Vec<u8>)> {
        let mut all = Vec::new();
        for kind in KINDS {
            for said in EVERYWHERE {
                all.push((
                    format!("{} {said:?}", kind.0),
                    // As many classes as elements take long, whoever reads them.
                    chain(kind, said, if said == Said::Sheet { 1_000 } else { 5_000 }, false),
                ));
                if !is_drawn_round(kind) {
                    let name = format!("{} {said:?} in a circle", kind.0);
                    all.push((name, chain(kind, said, 3, true)));
                }
            }
        }
        let many = 60_000;
        all.push(("g".to_owned(), svg("", &nested("<g>", "</g>", many))));
        // Read, though never drawn.
        let words = format!("<text>{}a{}</text>", "<tspan>".repeat(many), "</tspan>".repeat(many));
        all.push(("tspan".to_owned(), svg("", &format!("<defs>{words}</defs>"))));
        let sheet = format!("{}rect {{ fill: red }}", "rect + ".repeat(many));
        all.push(("selector".to_owned(), svg(&sheet, &format!("{BOX}/>").repeat(1_000))));
        // A fill comes down to the pattern that it is.
        let itself =
            format!("<g fill='url(#a)'><pattern id='a' {TILE}>{BOX}/></pattern>{BOX}/></g>");
        all.push(("handed to itself".to_owned(), svg("", &itself)));
        all.into_iter().map(|(name, text)| (name, text.into_bytes())).collect()
    }

    /// As Illustrator writes it: hundreds of clip paths, each repeating a
    /// shape, a class for everything, and groups in groups.
    #[test]
    fn a_drawing_of_a_drawing_program_is_far_from_the_limit() {
        let mut sheet = String::from(".st0 { fill: none; }\n.st1 { clip-path: url(#SVGID_1_); }\n");
        let mut inside = String::new();
        for n in 1..=600 {
            sheet += &format!(
                ".cls-{n} {{ clip-path: url(#clip-{n}); }}\n\
                 .fill-{n}, .also-{n} {{ fill: url(#gradient-{n}); mask: none; }}\n"
            );
            inside += &format!(
                "<defs><rect id='shape-{n}' width='9' height='9'/></defs>\
                 <clipPath id='clip-{n}'><use xlink:href='#shape-{n}' style='overflow:visible'/>\
                 </clipPath>\
                 <linearGradient id='gradient-{n}' xlink:href='#gradient-{before}'>\
                 <stop offset='0'/></linearGradient>\
                 <mask id='mask-{n}'><g class='cls-{n}'>{BOX} class='fill-{n}'/></g></mask>",
                before = if n % 10 == 0 { 1 } else { n - 1 },
            );
            // Twenty groups in one another, each clipped by one of its own.
            let open: String =
                (0..20).map(|down| format!("<g class='cls-{}'>", (n + down) % 600 + 1)).collect();
            inside += &format!(
                "{open}<path mask='url(#mask-{n})' class='st0 also-{n}' d='M0 0h9v9z'/>{}",
                "</g>".repeat(20)
            );
        }
        assert_eq!(check(&svg(&sheet, &inside)), Ok(()));
    }

    #[test]
    fn what_usvg_passes_over_itself_is_not_refused() {
        let arrows = format!(
            "<g marker-start='url(#s)' marker-end='url(#e)'><defs>\
             <marker id='s' {TIP}>{LINE}/></marker><marker id='e' {TIP}>{LINE}/></marker>\
             </defs>{LINE}/></g>"
        );
        let own = format!(
            "<g fill='url(#a)'><pattern id='a' {TILE}>{BOX} fill='red'/></pattern>{BOX}/></g>"
        );
        let clipped = format!(
            "<g fill='url(#a)'><pattern id='a' {TILE}>{BOX} fill='red' clip-path='url(#c)'/>\
             </pattern><clipPath id='c'>{BOX}/></clipPath>{BOX}/></g>"
        );
        for inside in [&*arrows, &own, &clipped, "<a href='#top'><g/></a>"] {
            assert_eq!(check(&svg("", inside)), Ok(()), "{inside}");
        }
    }

    /// Names are given and read as `usvg` does it.
    #[test]
    fn a_name_is_found_however_it_is_written() {
        let circle = |id: &str, url: fn(&str) -> String| {
            let part = |own, other| {
                format!("<pattern {id}='{own}' {TILE}>{BOX} fill=\"{}\"/></pattern>", url(other))
            };
            format!("{}{}{}{LINE} fill='url(#a)'/>", part("a", "b"), part("b", "c"), part("c", "a"))
        };
        let plain = |name: &str| format!("url(#{name})");
        for (id, url) in [
            ("id", plain as fn(&str) -> String),
            ("xml:id", plain),
            ("id", |name| format!("url( '#{name}' ) red")),
            ("id", |name| format!(" url(&#35;{name})")),
        ] {
            assert_eq!(check(&svg("", &circle(id, url))), Err(TooMuch), "{id} {}", url("a"));
        }
        // Not a name: the same letters as a colour.
        let colour = circle("id", |name| format!("#{}", name.repeat(6)));
        assert_eq!(check(&svg("", &colour)), Ok(()));
        // By a sheet that asks who is where.
        let sheet = "#a > rect { fill: url(#b) } #b rect:first-child { fill: url(#c) }\n\
                     pattern + pattern rect[y] { fill: url(#a) }";
        let part = |name: &str, more: &str| {
            format!("<pattern id='{name}' {TILE}>{BOX} {more}/></pattern>")
        };
        let inside = [part("a", ""), part("b", ""), part("c", "y='1'")].concat();
        let end = format!("{LINE} fill='url(#a)'/>");
        assert_eq!(check(&svg(sheet, &format!("{inside}{end}"))), Err(TooMuch));
        assert_eq!(check(&svg("", &format!("{inside}{end}"))), Ok(()));
    }

    /// Whichever of those with one name is taken.
    #[test]
    fn of_many_with_one_name_the_first_and_the_last_count() {
        let part = |id: &str, other: &str| {
            format!("<pattern id='{id}' {TILE}>{BOX} fill='url(#{other})'/></pattern>")
        };
        let many = part("a", "none").repeat(10_000);
        for parts in [[&*part("a", "b"), &*many], [&many, &part("a", "b")]] {
            let circle = format!("{}{}", parts.concat(), part("b", "a"));
            let text = svg("", &format!("{circle}<x id='a'/>{BOX} fill='url(#a)'/>"));
            assert_eq!(check(&text), Err(TooMuch));
        }
        assert_eq!(check(&svg("", &format!("{many}{BOX} fill='url(#a)'/>"))), Ok(()));
    }

    /// Few parts, each of which draws the one before it ten times.
    #[test]
    fn what_is_drawn_again_and_again_is_counted_each_time() {
        let mut inside = format!("<pattern id='a0' {TILE}>{BOX}/></pattern>");
        for n in 1..12 {
            let boxes = format!("{BOX} fill='url(#a{})'/>", n - 1).repeat(10);
            inside += &format!("<pattern id='a{n}' {TILE}>{boxes}</pattern>");
        }
        let text = |n| svg("", &format!("{inside}{BOX} fill='url(#a{n})'/>"));
        assert_eq!(check(&text(4)), Ok(()));
        assert_eq!(check(&text(11)), Err(TooMuch));
    }
}
