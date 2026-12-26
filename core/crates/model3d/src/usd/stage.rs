//! Layers put together into one tree: what a layer lies over (sublayers),
//! what a prim brings in from elsewhere (references, payloads, classes it
//! inherits) and which of its variants is chosen. Of several opinions on one
//! thing the strongest is used, in USD's own order.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use super::value::{Layer, Link, Value};
use super::{binary, text};
use crate::error::{Error, Kind, Result};
use crate::format::Format;
use crate::limits::Job;
use crate::siblings::{Counted, Refusal, folder_of, under};
use crate::zip::Zip;

/// The most places looked at to put prims together. A file may bring itself
/// in, and twice at every step.
const STEPS: usize = 1_000_000;

/// Where a layer or a picture is: beside the model, or in a zip.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct Place {
    package: Option<usize>,
    /// Plain, from the folder's or the zip's top.
    name: String,
}

struct Loaded<'a> {
    layer: Layer<'a>,
    place: Place,
}

/// A layer and those under it, the strongest first.
struct Stack {
    /// The first one's number.
    id: usize,
    layers: Vec<usize>,
}

/// How paths of one place read in the whole tree.
struct Map {
    from: String,
    to: String,
    /// Whether a path elsewhere stays as it is: the same file's.
    is_open: bool,
    outer: Option<Rc<Self>>,
}

impl Map {
    fn apply(&self, path: &str) -> Option<String> {
        let mut path = path.to_string();
        let mut map = Some(self);
        while let Some(own) = map {
            match path
                .strip_prefix(&*own.from)
                .filter(|rest| rest.is_empty() || rest.starts_with('/') || rest.starts_with('.'))
            {
                Some(rest) => path = format!("{}{rest}", own.to),
                None if own.is_open => {}
                None => return None,
            }
            map = own.outer.as_deref();
        }
        Some(path)
    }
}

/// One place that speaks of a prim: the same path in a layer and those under
/// it.
struct Site {
    stack: Rc<Stack>,
    path: String,
    /// Layers' and their prims' numbers.
    prims: Vec<(usize, usize)>,
    map: Rc<Map>,
}

/// A prim of the whole tree: every place that speaks of it, the strongest
/// first.
pub(super) struct Object {
    /// `/A/B`; empty for the tree's root.
    pub path: String,
    sites: Vec<Site>,
}

impl Object {
    fn prims(&self) -> impl DoubleEndedIterator<Item = (&Site, usize, usize)> {
        self.sites
            .iter()
            .flat_map(|site| site.prims.iter().map(move |(layer, prim)| (site, *layer, *prim)))
    }

    /// What it is made of, which two uses of one thing share.
    pub fn sources(&self) -> Vec<(usize, usize)> {
        self.prims().map(|(_, layer, prim)| (layer, prim)).collect()
    }
}

/// Each reference on the way to a prim, so that a circle is seen.
type Chain = Vec<(usize, String)>;

pub(super) struct Stage<'a> {
    pub job: Job<'a>,
    siblings: Counted<'a>,
    packages: Vec<Cow<'a, [u8]>>,
    unpacked: u64,
    layers: Vec<Rc<Loaded<'a>>>,
    known: HashMap<Place, Option<usize>>,
    stacks: HashMap<usize, Rc<Stack>>,
    pub notes: Vec<String>,
    /// A file it names is outside its folder.
    pub has_outside: bool,
    steps: usize,
    /// Prims asked for by their paths.
    by_path: HashMap<String, Option<Rc<Object>>>,
}

fn not_usd() -> Error {
    Error::unsupported("This isn't a USD file Overterm can read.")
}

impl<'a> Stage<'a> {
    pub fn open(bytes: &'a [u8], job: &Job<'a>) -> Result<Self> {
        let mut stage = Self {
            job: *job,
            siblings: Counted::new(job),
            packages: Vec::new(),
            unpacked: 0,
            layers: Vec::new(),
            known: HashMap::new(),
            stacks: HashMap::new(),
            notes: Vec::new(),
            has_outside: false,
            steps: 0,
            by_path: HashMap::new(),
        };
        stage.layer(Cow::Borrowed(bytes), Place { package: None, name: String::new() }, 0)?;
        Ok(stage)
    }

    // Files.

    /// The layer in `bytes`, kept; its number.
    fn layer(&mut self, bytes: Cow<'a, [u8]>, place: Place, depth: usize) -> Result<usize> {
        self.job.check()?;
        let layer = if bytes.starts_with(binary::SIGN) {
            binary::read(bytes, &self.job)?
        } else if bytes.starts_with(b"PK") {
            let package = self.packages.len();
            let first = {
                let zip = Zip::new(&bytes, Format::Usd, &self.job)?;
                let is_layer = |name: &&str| {
                    let end = name.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
                    matches!(&*end, "usd" | "usda" | "usdc")
                };
                zip.names().find(is_layer).map(str::to_string)
            };
            // The first file in it is the one it shows.
            let first = first.filter(|_| depth < 8).ok_or_else(|| {
                Error::damaged("This USD file is damaged: there is no scene in its package.")
            })?;
            self.packages.push(bytes);
            let place = Place { package: Some(package), name: first };
            let bytes = self.bytes(&place, self.job.limits.unpacked_bytes)?;
            let bytes = bytes.map_err(|_| not_usd())?;
            let number = self.layer(bytes, place.clone(), depth + 1)?;
            self.known.insert(place, Some(number));
            return Ok(number);
        } else if bytes.starts_with(b"#usda") || bytes.starts_with(b"#sdf") {
            text::read(&bytes, &self.job)?
        } else {
            return Err(not_usd());
        };
        self.layers.push(Rc::new(Loaded { layer, place }));
        Ok(self.layers.len() - 1)
    }

    /// A file's bytes, or why there are none to have.
    fn bytes(&mut self, place: &Place, most: u64) -> Result<Result<Cow<'a, [u8]>, Refusal>> {
        let Some(package) = place.package else {
            return Ok(self.siblings.read(&place.name, most).map(Cow::Owned));
        };
        let left = self.job.limits.unpacked_bytes.saturating_sub(self.unpacked);
        let found = match &self.packages[package] {
            Cow::Borrowed(bytes) => {
                Zip::new(bytes, Format::Usd, &self.job)?.file(&place.name, left.min(most))?
            }
            Cow::Owned(bytes) => {
                let zip = Zip::new(bytes, Format::Usd, &self.job)?;
                let found = zip.file(&place.name, left.min(most))?;
                found.map(|bytes| Cow::Owned(bytes.into_owned()))
            }
        };
        self.unpacked += found.as_ref().map_or(0, |bytes| bytes.len() as u64);
        Ok(found.ok_or(Refusal::Missing))
    }

    /// Where `asset` may be, as a layer at `from` says it.
    fn places(from: &Place, asset: &str) -> Vec<Place> {
        // `a.usdz[b.usda]` names a file in a zip: its first is meant.
        let asset = asset.split_once('[').map_or(asset, |(outer, _)| outer);
        let mut out = Vec::new();
        let folders = [folder_of(&from.name), ""];
        for folder in &folders[..if from.package.is_some() { 2 } else { 1 }] {
            if let Some(name) = under(folder, asset) {
                let place = Place { package: from.package, name };
                if !out.contains(&place) {
                    out.push(place);
                }
            }
        }
        out
    }

    /// The layer `asset` names; none, and a note, when it can't be had.
    fn named(&mut self, from: usize, asset: &str) -> Result<Option<usize>> {
        let from = self.layers[from].place.clone();
        let places = Self::places(&from, asset);
        let mut refusal = if places.is_empty() { Refusal::Outside } else { Refusal::Missing };
        for place in places {
            if let Some(known) = self.known.get(&place) {
                if known.is_some() {
                    return Ok(*known);
                }
                continue;
            }
            // Asked for once, there or not.
            self.known.insert(place.clone(), None);
            if self.layers.len() > self.job.limits.sibling_files {
                refusal = Refusal::TooLarge;
                break;
            }
            match self.bytes(&place, self.job.limits.file_bytes)? {
                Ok(bytes) => match self.layer(bytes, place.clone(), 1) {
                    Ok(number) => {
                        self.known.insert(place, Some(number));
                        return Ok(Some(number));
                    }
                    Err(error) if matches!(error.kind, Kind::Stopped | Kind::TooLarge) => {
                        return Err(error);
                    }
                    Err(_) => {
                        let name = shown(asset);
                        self.note(format!(
                            "{name}, which it uses, can't be read, so it isn't shown."
                        ));
                        return Ok(None);
                    }
                },
                Err(Refusal::Missing) => {}
                Err(other) => refusal = other,
            }
        }
        let name = shown(asset);
        self.has_outside |= matches!(refusal, Refusal::Outside);
        self.note(match refusal {
            Refusal::Outside => {
                "It uses files outside its folder, which aren't read or shown.".into()
            }
            Refusal::Missing => format!("{name}, which it uses, wasn't found, so it isn't shown."),
            Refusal::TooLarge => {
                format!("{name}, which it uses, is too large to read, so it isn't shown.")
            }
        });
        Ok(None)
    }

    /// A picture's bytes, as a layer names it, with a name of its own.
    pub fn picture(&mut self, from: usize, asset: &str, most: u64) -> Result<Vec<u8>, Refusal> {
        let from = self.layers[from].place.clone();
        for place in Self::places(&from, asset) {
            match self.bytes(&place, most) {
                Ok(Ok(bytes)) => return Ok(bytes.into_owned()),
                Ok(Err(Refusal::Missing)) => {}
                Ok(Err(refusal)) => return Err(refusal),
                Err(_) => return Err(Refusal::TooLarge),
            }
        }
        Err(Refusal::Missing)
    }

    /// What tells one picture from another.
    pub fn picture_key(&self, from: usize, asset: &str) -> String {
        format!("{:?}", Self::places(&self.layers[from].place, asset))
    }

    pub fn note(&mut self, sentence: String) {
        if self.notes.len() < 20 && !self.notes.contains(&sentence) {
            self.notes.push(sentence);
        }
    }

    // The tree.

    fn stack(&mut self, layer: usize) -> Result<Rc<Stack>> {
        if let Some(known) = self.stacks.get(&layer) {
            return Ok(known.clone());
        }
        let mut layers = Vec::new();
        let mut later = vec![layer];
        while let Some(layer) = later.pop() {
            if layers.contains(&layer) {
                continue;
            }
            layers.push(layer);
            let own = self.layers[layer].clone();
            let names = own.layer.field(own.layer.prims[0].fields, "subLayers", &self.job)?;
            let names = match names {
                Some(Value::Words(names)) => names,
                Some(other) => {
                    let links = other.links().explicit.unwrap_or_default();
                    links.into_iter().map(|link| link.asset).collect()
                }
                None => Vec::new(),
            };
            let mut under = Vec::new();
            for name in names {
                under.extend(self.named(layer, &name)?);
            }
            later.extend(under.into_iter().rev());
        }
        let stack = Rc::new(Stack { id: layer, layers });
        self.stacks.insert(layer, stack.clone());
        Ok(stack)
    }

    /// The tree's root: what the first layer says of the whole.
    pub fn root(&mut self) -> Result<Object> {
        let map = Map { from: String::new(), to: String::new(), is_open: true, outer: None };
        let stack = self.stack(0)?;
        Ok(Object { path: String::new(), sites: vec![top(stack, Rc::new(map))] })
    }

    /// `object`'s child, with all it brings in.
    pub fn child(&mut self, object: &Object, name: &str) -> Result<Option<Object>> {
        let sites = self.children(&object.sites, name, &mut Vec::new())?;
        let path = format!("{}/{name}", object.path);
        Ok((!sites.is_empty()).then_some(Object { path, sites }))
    }

    fn children(&mut self, sites: &[Site], name: &str, chain: &mut Chain) -> Result<Vec<Site>> {
        let mut out = Vec::new();
        for site in sites {
            let prims: Vec<(usize, usize)> = site
                .prims
                .iter()
                .filter_map(|&(layer, prim)| {
                    let own = &self.layers[layer].layer.prims[prim];
                    Some((layer, *own.by_name.get(name)?))
                })
                .collect();
            if !prims.is_empty() {
                let path = format!("{}/{name}", site.path);
                let (stack, map) = (site.stack.clone(), site.map.clone());
                self.grow(Site { stack, path, prims, map }, chain, &mut out)?;
            }
        }
        Ok(out)
    }

    /// `site`, and after it all it brings in: the classes it inherits, its
    /// chosen variants, references, payloads, what it specializes.
    fn grow(&mut self, site: Site, chain: &mut Chain, out: &mut Vec<Site>) -> Result<()> {
        self.steps += 1;
        self.job.every(self.steps)?;
        if self.steps > STEPS {
            return Err(Error::too_large(
                "This USD file brings in too much to show here, or itself again and again.",
            ));
        }
        let at = out.len();
        out.push(site);
        if chain.len() > self.job.limits.depth {
            self.note("Some of what it brings in is too deep to show.".into());
            return Ok(());
        }
        self.bring_in(at, "inheritPaths", chain, out)?;
        let mut sets: Vec<String> = Vec::new();
        for &(layer, prim) in &out[at].prims {
            for variant in &self.layers[layer].layer.prims[prim].variants {
                if !sets.contains(&variant.set) {
                    sets.push(variant.set.clone());
                }
            }
        }
        for set in sets {
            let Some(chosen) = self.chosen(out, &set)? else { continue };
            let mut prims = Vec::new();
            for &(layer, prim) in &out[at].prims {
                let variants = &self.layers[layer].layer.prims[prim].variants;
                let own = variants.iter().find(|own| own.set == set && own.name == chosen);
                prims.extend(own.map(|own| (layer, own.prim)));
            }
            if !prims.is_empty() {
                let own = &out[at];
                let (stack, path, map) = (own.stack.clone(), own.path.clone(), own.map.clone());
                // It is no reference, but variants in variants are as deep.
                chain.push((usize::MAX, set));
                self.grow(Site { stack, path, prims, map }, chain, out)?;
                chain.pop();
            }
        }
        for field in ["references", "payload", "specializes"] {
            self.bring_in(at, field, chain, out)?;
        }
        Ok(())
    }

    fn chosen(&self, sites: &[Site], set: &str) -> Result<Option<String>> {
        for (layer, prim) in sites.iter().flat_map(|site| site.prims.iter().copied()) {
            if let Some(Value::Map(chosen)) = self.field_of(layer, prim, "variantSelection")?
                && let Some((_, name)) = chosen.into_iter().find(|(own, _)| own == set)
                && let Some(name) = name.text().filter(|name| !name.is_empty())
            {
                return Ok(Some(name));
            }
        }
        Ok(None)
    }

    fn field_of(&self, layer: usize, prim: usize, field: &str) -> Result<Option<Value>> {
        let layer = &self.layers[layer].layer;
        layer.field(layer.prims[prim].fields, field, &self.job)
    }

    fn bring_in(
        &mut self,
        at: usize,
        field: &str,
        chain: &mut Chain,
        out: &mut Vec<Site>,
    ) -> Result<()> {
        let mut links = Vec::new();
        for &(layer, prim) in out[at].prims.iter().rev() {
            if let Some(value) = self.field_of(layer, prim, field)? {
                let mut own = value.links();
                let lists = [&mut own.prepended, &mut own.appended, &mut own.deleted];
                let lists = lists.into_iter().chain(own.explicit.as_mut());
                lists.flatten().for_each(|link| link.from = layer);
                links = own.over(links);
            }
        }
        for Link { asset, path, from } in links {
            let own = &out[at];
            let here = own.path.clone();
            let stack = if asset.is_empty() {
                own.stack.clone()
            } else {
                match self.named(from, &asset)? {
                    Some(layer) => self.stack(layer)?,
                    None => continue,
                }
            };
            let path = if path.is_empty() {
                let layer = &self.layers[stack.id].layer;
                let name = layer.field(layer.prims[0].fields, "defaultPrim", &self.job)?;
                match (name.and_then(Value::text), layer.prims[0].children.as_slice()) {
                    (Some(name), _) => format!("/{}", name.trim_start_matches('/')),
                    // One alone needs no saying.
                    (None, [(name, _)]) => format!("/{name}"),
                    _ => continue,
                }
            } else {
                absolute(&here, &path)
            };
            let own = &out[at];
            // A prim in itself, however far down, has no end.
            let is_inside = asset.is_empty()
                && here
                    .strip_prefix(&*path)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
            if is_inside || chain.iter().any(|(id, known)| *id == stack.id && *known == path) {
                continue;
            }
            let map = Rc::new(Map {
                from: path.clone(),
                to: here,
                is_open: asset.is_empty(),
                outer: Some(own.map.clone()),
            });
            chain.push((stack.id, path.clone()));
            let mut sites = vec![top(stack, map)];
            for name in path.split('/').filter(|part| !part.is_empty()) {
                sites = self.children(&sites, name, chain)?;
            }
            chain.pop();
            out.append(&mut sites);
        }
        Ok(())
    }

    /// The prim at a path of the whole tree.
    pub fn at(&mut self, root: &Object, path: &str) -> Result<Option<Rc<Object>>> {
        if let Some(known) = self.by_path.get(path) {
            return Ok(known.clone());
        }
        let found = match path.rsplit_once('/') {
            None => None,
            Some(("", name)) => self.child(root, name)?,
            Some((above, name)) if above.len() < 4096 => match self.at(root, above)? {
                Some(above) => self.child(&above, name)?,
                None => None,
            },
            Some(_) => None,
        };
        let found = found.map(Rc::new);
        if self.by_path.len() > 10_000 {
            self.by_path.clear();
        }
        self.by_path.insert(path.to_string(), found.clone());
        Ok(found)
    }

    /// Its children's names, in their files' order, the weakest's first.
    pub fn names(&self, object: &Object) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for (_, layer, prim) in object.prims().rev() {
            for (name, _) in &self.layers[layer].layer.prims[prim].children {
                if seen.insert(&**name) {
                    out.push(name.clone());
                }
            }
        }
        out
    }

    /// The strongest opinion on a field of the prim itself.
    pub fn field(&self, object: &Object, field: &str) -> Result<Option<Value>> {
        for (_, layer, prim) in object.prims() {
            if let Some(value) = self.field_of(layer, prim, field)? {
                return Ok(Some(value));
            }
        }
        Ok(None)
    }

    /// Whether it is there to be drawn: said to be, and no class.
    pub fn is_defined(&self, object: &Object) -> Result<bool> {
        for (_, layer, prim) in object.prims() {
            match self.field_of(layer, prim, "specifier")?.and_then(Value::text).as_deref() {
                Some("def") => return Ok(true),
                Some("class") => return Ok(false),
                _ => {}
            }
        }
        Ok(false)
    }

    /// An attribute's value and the layer that says it: the one for no time
    /// in particular, or its first in time.
    pub fn attribute(&self, object: &Object, name: &str) -> Result<Option<(Value, usize)>> {
        for (_, layer, prim) in object.prims() {
            let own = &self.layers[layer].layer;
            let Some(&fields) = own.prims[prim].properties.get(name) else { continue };
            for field in ["default", "timeSamples"] {
                match own.field(fields, field, &self.job)? {
                    None | Some(Value::Other) => {}
                    Some(Value::Blocked) => return Ok(None),
                    Some(value) => return Ok(Some((value, layer))),
                }
            }
        }
        Ok(None)
    }

    pub fn value(&self, object: &Object, name: &str) -> Result<Option<Value>> {
        Ok(self.attribute(object, name)?.map(|(value, _)| value))
    }

    /// What is said of an attribute, not its value.
    pub fn about(&self, object: &Object, name: &str, field: &str) -> Result<Option<Value>> {
        for (_, layer, prim) in object.prims() {
            let own = &self.layers[layer].layer;
            if let Some(&fields) = own.prims[prim].properties.get(name)
                && let Some(value) = own.field(fields, field, &self.job)?
            {
                return Ok(Some(value));
            }
        }
        Ok(None)
    }

    /// Where a relationship or an attribute's connection leads, as paths of
    /// the whole tree.
    pub fn targets(&self, object: &Object, name: &str) -> Result<Vec<String>> {
        let mut links = Vec::new();
        for (site, layer, prim) in object.prims().rev() {
            let own = &self.layers[layer].layer;
            let Some(&fields) = own.prims[prim].properties.get(name) else { continue };
            for field in ["targetPaths", "connectionPaths"] {
                let Some(value) = own.field(fields, field, &self.job)? else { continue };
                let mut own = value.links();
                let lists = [&mut own.prepended, &mut own.appended, &mut own.deleted];
                for list in lists.into_iter().chain(own.explicit.as_mut()) {
                    list.retain_mut(|link| {
                        let path = site.map.apply(&absolute(&site.path, &link.path));
                        path.map(|path| link.path = path).is_some()
                    });
                }
                links = own.over(links);
            }
        }
        Ok(links.into_iter().map(|link| link.path).collect())
    }
}

fn top(stack: Rc<Stack>, map: Rc<Map>) -> Site {
    let prims = stack.layers.iter().map(|layer| (*layer, 0)).collect();
    Site { stack, path: String::new(), prims, map }
}

/// `../B.size` as a prim at `/A/C` says it: `/A/B.size`.
fn absolute(here: &str, path: &str) -> String {
    if path.starts_with('/') {
        return path.to_string();
    }
    let (mut here, mut path) = (here, path);
    while let Some(rest) = path.strip_prefix("..") {
        here = here.rsplit_once('/').map_or("", |(above, _)| above);
        path = rest.strip_prefix('/').unwrap_or(rest);
    }
    match path {
        "" | "." => here.to_string(),
        path if path.starts_with('.') => format!("{here}{path}"),
        path => format!("{here}/{path}"),
    }
}

/// A file's name as a note says it.
fn shown(asset: &str) -> String {
    let name = asset.rsplit(['/', '\\']).next().unwrap_or(asset);
    name.chars().filter(|own| !own.is_control()).take(80).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_from_a_prim() {
        for (path, whole) in [
            ("/B", "/B"),
            ("../B.size", "/A/B.size"),
            ("D", "/A/C/D"),
            (".size", "/A/C.size"),
            ("../../E", "/E"),
            ("../../../..", ""),
        ] {
            assert_eq!(absolute("/A/C", path), whole);
        }
    }

    #[test]
    fn a_path_is_brought_out_of_what_brought_it_in() {
        let map = |from: &str, to: &str, is_open, outer| {
            Rc::new(Map { from: from.into(), to: to.into(), is_open, outer })
        };
        let root = map("", "", true, None);
        let file = map("/Chair", "/World/Seat", false, Some(root));
        assert_eq!(file.apply("/Chair/Wood.size").as_deref(), Some("/World/Seat/Wood.size"));
        assert_eq!(file.apply("/Chairs"), None);
        let inner = map("/Class", "/Chair/Leg", true, Some(file));
        assert_eq!(inner.apply("/Class/Wood").as_deref(), Some("/World/Seat/Leg/Wood"));
        assert_eq!(inner.apply("/Chair/Wood").as_deref(), Some("/World/Seat/Wood"));
    }
}
