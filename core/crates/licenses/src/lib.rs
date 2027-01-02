//! What the app ships and under which licences, for its Acknowledgements page
//! to show offline (docs/rust.md, Acknowledgements).
//!
//! The list is made from Cargo.lock and the crates' own sources each time, and
//! never checked in. What this crate holds is only what can't be read there:
//!
//! - `upstream/<project>`: the texts of crates published without one, from
//!   their repository, or a note that there is none;
//! - `pinned/<part>`: what isn't a crate — Ghostty's terminal core and what is
//!   linked into it, the languages' own libraries, DuckDB's release library —
//!   good for one pin.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};
use toml::Table;

/// The program whose dependencies are what ships.
const APP: &str = "overterm-app";

/// Others' crates with a change of ours, each in its folder.
const PATCHED: &str = "desktop/patched";

/// Shorter than this a file only names a licence ("MIT OR Apache-2.0").
const SHORTEST_TEXT: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Text {
    pub title: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub group: &'static str,
    pub name: String,
    pub version: String,
    pub license: String,
    pub url: String,
    pub systems: BTreeSet<&'static str>,
    pub texts: Vec<Text>,
    pub note: Option<String>,
}

/// Texts from a project's repository, for its crates that carry none.
#[derive(Clone, Debug)]
pub struct Upstream {
    pub folder: String,
    pub crates: BTreeMap<String, String>,
    pub texts: Vec<Text>,
    pub note: Option<String>,
}

/// Writes `target/licenses`, or with `check` only looks. What is wrong is an
/// error a sentence.
pub fn run(root: &Path, check: bool) -> Result<String, Vec<String>> {
    let one = |error: String| vec![error];
    let metadata = cargo(root, &["metadata", "--format-version", "1", "--locked"]).map_err(one)?;
    let metadata: Value =
        serde_json::from_str(&metadata).map_err(|error| one(format!("cargo metadata: {error}")))?;
    let shipped = shipped(root).map_err(one)?;

    let data = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut problems = Vec::new();
    let mut items = pinned(root, &data.join("pinned"), &mut problems).map_err(one)?;
    let upstream = upstream(&data.join("upstream")).map_err(one)?;
    let mut crates = crates(&metadata, &shipped).map_err(one)?;
    fill(&mut crates, &upstream, &mut problems);
    items.extend(crates);
    if !problems.is_empty() {
        return Err(problems);
    }

    let without = items.iter().filter(|item| item.texts.is_empty()).count();
    let mut said = format!("{} parts, {without} without a licence text", items.len());
    if !check {
        let target = metadata["target_directory"].as_str().ok_or("cargo metadata: no target");
        let folder = Path::new(target.map_err(|error| one(error.into()))?).join("licenses");
        write(&items, &folder).map_err(one)?;
        said = format!("{said}: {}", folder.display());
    }
    Ok(said)
}

fn cargo(root: &Path, arguments: &[&str]) -> Result<String, String> {
    let program = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(program)
        .args(arguments)
        .current_dir(root)
        .output()
        .map_err(|error| format!("cargo: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo {}: {}",
            arguments[0],
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    String::from_utf8(output.stdout).map_err(|error| format!("cargo {}: {error}", arguments[0]))
}

fn system(target: &str) -> Option<&'static str> {
    [("apple-darwin", "macOS"), ("linux", "Linux"), ("windows", "Windows")]
        .into_iter()
        .find_map(|(part, system)| target.contains(part).then_some(system))
}

type Shipped = BTreeMap<(String, String), BTreeSet<&'static str>>;

/// The crates in the app and the systems they are in, for deny.toml's targets.
/// Cargo resolves it: no build script's, test's or procedural macro's crates,
/// which run in a build and are in no program.
fn shipped(root: &Path) -> Result<Shipped, String> {
    let deny = read_toml(&root.join("deny.toml"))?;
    let targets = deny
        .get("graph")
        .and_then(|graph| graph.get("targets"))
        .and_then(toml::Value::as_array)
        .ok_or("deny.toml: no graph.targets")?;
    let mut shipped = Shipped::new();
    for target in targets {
        let target = target.as_str().ok_or("deny.toml: a target that isn't text")?;
        let system = system(target).ok_or_else(|| format!("deny.toml: {target} is no system"))?;
        let edges = "normal,no-proc-macro";
        let tree = cargo(
            root,
            &[
                "tree", "--locked", "-p", APP, "-e", edges, "--target", target, "--prefix", "none",
                "-f", "{p}",
            ],
        )?;
        for (name, version) in tree.lines().filter_map(tree_line) {
            shipped.entry((name, version)).or_default().insert(system);
        }
    }
    Ok(shipped)
}

/// `memchr v2.8.4 (*)` → its name and version.
fn tree_line(line: &str) -> Option<(String, String)> {
    let mut words = line.split_whitespace();
    let name = words.next()?;
    let version = words.next()?.strip_prefix('v')?;
    Some((name.to_owned(), version.to_owned()))
}

fn crates(metadata: &Value, shipped: &Shipped) -> Result<Vec<Item>, String> {
    let mut found = BTreeSet::new();
    let mut items = Vec::new();
    for package in metadata["packages"].as_array().ok_or("cargo metadata: no packages")? {
        let field = |name: &str| package[name].as_str().unwrap_or_default().to_owned();
        let key = (field("name"), field("version"));
        let Some(systems) = shipped.get(&key) else { continue };
        if !found.insert(key.clone()) {
            return Err(format!("{} {} is there twice, from two sources", key.0, key.1));
        }
        let manifest = PathBuf::from(field("manifest_path"));
        let folder = manifest.parent().ok_or("a manifest without a folder")?;
        // Without a source it is ours, or another's that we changed.
        let is_patched = folder.parent().is_some_and(|parent| parent.ends_with(PATCHED));
        if package["source"].is_null() && !is_patched {
            continue;
        }
        let (name, version) = key;
        let url = match field("repository") {
            url if url.is_empty() => format!("https://crates.io/crates/{name}"),
            url => url,
        };
        let license = match field("license") {
            license if license.is_empty() => "see its text".to_owned(),
            license => license,
        };
        items.push(Item {
            group: "Rust crates",
            texts: texts(folder, package["license_file"].as_str())?,
            systems: systems.clone(),
            note: is_patched.then(|| "changed by Overterm".to_owned()),
            name,
            version,
            license,
            url,
        });
    }
    if let Some((name, version)) = shipped.keys().find(|key| !found.contains(key)) {
        return Err(format!("cargo metadata doesn't know {name} {version}"));
    }
    items.sort_by(|a, b| (&a.name, &a.version).cmp(&(&b.name, &b.version)));
    Ok(items)
}

/// A file that is a licence by its name, not code about one (`copying.rs`).
pub fn is_text_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let stem = ["license", "licence", "copying", "copyright", "notice", "unlicense", "ofl", "ftl"];
    let Some(rest) = stem.iter().find_map(|stem| name.strip_prefix(stem)) else { return false };
    let code = [".rs", ".c", ".h", ".cpp", ".py", ".html", ".toml", ".xml", ".json"];
    (rest.is_empty() || rest.starts_with(['-', '_', '.']))
        && !code.iter().any(|code| rest.ends_with(code))
}

/// A crate's licence texts, its own first, then those of what it carries
/// inside (FreeType in freetype-sys), titled by their path.
fn texts(folder: &Path, named: Option<&str>) -> Result<Vec<Text>, String> {
    let mut files = BTreeSet::new();
    let mut folders = vec![(folder.to_owned(), false)];
    while let Some((at, all)) = folders.pop() {
        for entry in fs::read_dir(&at).map_err(|error| format!("{}: {error}", at.display()))? {
            let entry = entry.map_err(|error| format!("{}: {error}", at.display()))?;
            let kind = entry.file_type().map_err(|error| error.to_string())?;
            let name = entry.file_name().to_string_lossy().into_owned();
            // What only its tests use isn't shipped.
            if kind.is_dir()
                && !["tests", "test", "benches", "examples", "fuzz"].contains(&name.as_str())
            {
                folders.push((entry.path(), name.eq_ignore_ascii_case("licenses")));
            } else if kind.is_file() && (all || is_text_name(&name)) {
                files.insert(entry.path());
            }
        }
    }
    // The manifest's own word for it, wherever it is in the crate.
    if let Some(path) = named.map(|named| folder.join(named)).filter(|path| path.is_file()) {
        files.insert(path);
    }
    let mut texts = Vec::new();
    for path in files {
        let bytes = fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        let inside = path.strip_prefix(folder).unwrap_or(&path);
        let title = inside.to_string_lossy().replace('\\', "/");
        texts.push(Text { title, bytes });
    }
    texts.sort_by_key(|text| (text.title.matches('/').count(), text.title.clone()));
    Ok(texts)
}

/// Whether one of them is the crate's own and more than a licence's name.
fn has_own(texts: &[Text]) -> bool {
    texts.iter().any(|text| !text.title.contains('/') && text.bytes.len() >= SHORTEST_TEXT)
}

/// `0.24` takes 0.24.1 and not 0.25.0: a patch release needs nobody here, one
/// that may have changed hands is looked at.
pub fn takes(asked: &str, version: &str) -> bool {
    version.strip_prefix(asked).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// Gives the crates without a text their project's, and says which crates have
/// neither and which entries nothing uses any more.
pub fn fill(items: &mut [Item], upstream: &[Upstream], problems: &mut Vec<String>) {
    let mut used = BTreeSet::new();
    for item in items.iter_mut().filter(|item| !has_own(&item.texts)) {
        let project = upstream.iter().find(|project| {
            project.crates.get(&item.name).is_some_and(|asked| takes(asked, &item.version))
        });
        let Some(project) = project else {
            problems.push(format!(
                "{} {} ({}) carries no licence text: add its project's to \
                 core/crates/licenses/upstream (docs/rust.md, Acknowledgements), from {}",
                item.name, item.version, item.license, item.url
            ));
            continue;
        };
        used.insert((&project.folder, item.name.clone()));
        item.note.clone_from(&project.note);
        let inside = std::mem::replace(&mut item.texts, project.texts.clone());
        item.texts.extend(inside);
    }
    for project in upstream {
        for (name, version) in &project.crates {
            if !used.contains(&(&project.folder, name.clone())) {
                problems.push(format!(
                    "upstream/{}/source.toml: the app has no {name} {version} without a text \
                     of its own any more: remove the line",
                    project.folder
                ));
            }
        }
    }
}

fn read_toml(path: &Path) -> Result<Table, String> {
    let text = fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    text.parse().map_err(|error| format!("{}: {error}", path.display()))
}

/// The folders of `upstream` or `pinned`: name, source.toml, the other files.
fn sources(folder: &Path) -> Result<Vec<(String, Table, Vec<Text>)>, String> {
    let wrong = |path: &Path, error: std::io::Error| format!("{}: {error}", path.display());
    let mut sources = Vec::new();
    for entry in fs::read_dir(folder).map_err(|error| wrong(folder, error))? {
        let path = entry.map_err(|error| wrong(folder, error))?.path();
        if !path.is_dir() {
            continue;
        }
        let mut texts = Vec::new();
        for file in fs::read_dir(&path).map_err(|error| wrong(&path, error))? {
            let file = file.map_err(|error| wrong(&path, error))?;
            let title = file.file_name().to_string_lossy().into_owned();
            if title != "source.toml" && !title.starts_with('.') {
                let bytes = fs::read(file.path()).map_err(|error| wrong(&file.path(), error))?;
                texts.push(Text { title, bytes });
            }
        }
        texts.sort_by(|a, b| a.title.cmp(&b.title));
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let source = read_toml(&path.join("source.toml"))?;
        if texts.is_empty() && !source.contains_key("note") {
            return Err(format!("{}: neither a text nor a note why not", path.display()));
        }
        sources.push((name, source, texts));
    }
    sources.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(sources)
}

fn upstream(folder: &Path) -> Result<Vec<Upstream>, String> {
    let mut projects = Vec::new();
    for (name, source, texts) in sources(folder)? {
        let mut crates = BTreeMap::new();
        for (krate, version) in source
            .get("crates")
            .and_then(toml::Value::as_table)
            .ok_or_else(|| format!("upstream/{name}/source.toml: no [crates]"))?
        {
            let version = version
                .as_str()
                .ok_or_else(|| format!("upstream/{name}/source.toml: {krate}'s version"))?;
            crates.insert(krate.clone(), version.to_owned());
        }
        let note = source.get("note").and_then(toml::Value::as_str).map(str::to_owned);
        projects.push(Upstream { folder: name, crates, texts, note });
    }
    Ok(projects)
}

/// The groups a pinned part may name (`group`), the first when it names none.
const PINNED_GROUPS: [&str; 4] = ["Terminal and runtime", "Database", "Notes", "Browser"];
const SYSTEMS: [&str; 3] = ["macOS", "Linux", "Windows"];

/// What isn't a crate, each good while its pin stands where it was read.
fn pinned(root: &Path, folder: &Path, problems: &mut Vec<String>) -> Result<Vec<Item>, String> {
    let mut items = Vec::new();
    for (name, source, texts) in sources(folder)? {
        let field = |key: &str| {
            source
                .get(key)
                .and_then(toml::Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| format!("pinned/{name}/source.toml: no {key}"))
        };
        let (file, pin) = (field("pin_file")?, field("pin")?);
        let now =
            fs::read_to_string(root.join(&file)).map_err(|error| format!("{file}: {error}"))?;
        if !now.contains(&pin) {
            problems.push(format!(
                "{file} has moved past {pin}: bring core/crates/licenses/pinned/{name} up to it"
            ));
        }
        let group = match field("group") {
            Err(_) => PINNED_GROUPS[0],
            Ok(named) => PINNED_GROUPS.into_iter().find(|it| *it == named).ok_or_else(|| {
                format!("pinned/{name}/source.toml: group {named:?} isn't one of {PINNED_GROUPS:?}")
            })?,
        };
        // Several packages of one project under one text are one part that names them.
        let packages = packages(&source);
        let note = match (packages.len(), field("note").ok()) {
            (0 | 1, note) => note,
            (_, note) => {
                let named = format!("Packages: {}.", packages.join(", "));
                Some(note.map_or(named.clone(), |note| format!("{note} {named}")))
            }
        };
        items.push(Item {
            group,
            name: field("name")?,
            version: field("version")?,
            license: field("license")?,
            url: field("url")?,
            // `only`: the one system whose program has it.
            systems: match field("only") {
                Ok(one) => SYSTEMS.into_iter().filter(|it| *it == one).collect(),
                Err(_) => SYSTEMS.into(),
            },
            texts,
            note,
        });
    }
    Ok(items)
}

/// The npm packages a pinned part stands for, each as `name@version`.
fn packages(source: &Table) -> Vec<&str> {
    let packages = source.get("packages").and_then(toml::Value::as_array);
    packages.into_iter().flatten().filter_map(toml::Value::as_str).collect()
}

/// index.json and the texts beside it, a text many share written once.
fn write(items: &[Item], folder: &Path) -> Result<(), String> {
    let wrong = |error: std::io::Error| format!("{}: {error}", folder.display());
    if folder.exists() {
        fs::remove_dir_all(folder).map_err(wrong)?;
    }
    fs::create_dir_all(folder).map_err(wrong)?;
    let (index, files) = layout(items);
    for (name, bytes) in files {
        fs::write(folder.join(name), bytes).map_err(wrong)?;
    }
    let index = serde_json::to_string_pretty(&index).map_err(|error| error.to_string())?;
    fs::write(folder.join("index.json"), index + "\n").map_err(wrong)
}

/// The index, and the files it names with what they hold.
pub fn layout(items: &[Item]) -> (Value, BTreeMap<String, &[u8]>) {
    let mut written: HashMap<&[u8], String> = HashMap::new();
    let mut files = BTreeMap::new();
    let mut index = Vec::new();
    for item in items {
        let mut texts = Vec::new();
        for text in &item.texts {
            let file = written.entry(&text.bytes).or_insert_with(|| {
                let name = format!("{:04}.txt", files.len() + 1);
                files.insert(name.clone(), text.bytes.as_slice());
                name
            });
            texts.push(json!({ "title": text.title, "file": format!("licenses/{file}") }));
        }
        index.push(json!({
            "group": item.group,
            "name": item.name,
            "version": item.version,
            "license": item.license,
            "url": item.url,
            "systems": item.systems,
            "texts": texts,
            "note": item.note,
        }));
    }
    (Value::Array(index), files)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(title: &str, length: usize) -> Text {
        Text { title: title.into(), bytes: vec![b'x'; length] }
    }

    fn item(name: &str, version: &str, texts: Vec<Text>) -> Item {
        Item {
            group: "Rust crates",
            name: name.into(),
            version: version.into(),
            license: "MIT".into(),
            url: "https://example.com".into(),
            systems: ["Linux"].into(),
            texts,
            note: None,
        }
    }

    fn project(name: &str, version: &str) -> Upstream {
        Upstream {
            folder: "project".into(),
            crates: [(name.to_owned(), version.to_owned())].into(),
            texts: vec![text("LICENSE", 900)],
            note: Some("from its repository".into()),
        }
    }

    #[test]
    fn licences_are_known_by_name() {
        for name in ["LICENSE", "LICENSE-MIT", "license.md", "COPYING.LIB", "LICENCE_1_0.txt"] {
            assert!(is_text_name(name), "{name}");
        }
        for name in ["copying.rs", "license.toml", "licensed.txt", "ftlzw.c", "README.md"] {
            assert!(!is_text_name(name), "{name}");
        }
    }

    #[test]
    fn a_pinned_part_names_its_group_or_is_the_runtimes() {
        let crate_folder = Path::new(env!("CARGO_MANIFEST_DIR"));
        let root = crate_folder.join("../../..");
        let mut problems = Vec::new();
        let items = pinned(&root, &crate_folder.join("pinned"), &mut problems).unwrap();
        assert_eq!(problems, Vec::<String>::new());
        let group = |name: &str| items.iter().find(|it| it.name == name).map(|it| it.group);
        assert_eq!(group("DuckDB"), Some("Database"));
        assert_eq!(group("DOMPurify"), Some("Notes"));
        let on = |name: &str| items.iter().find(|it| it.name == name).map(|it| it.systems.len());
        assert_eq!((on("DuckDB"), on("DOMPurify")), (Some(3), Some(1)));
        assert_eq!(group("Zig's standard library and runtime"), Some("Terminal and runtime"));
    }

    /// Where npm put what `from` asks for: beside it, or in a folder above.
    fn installed(lock: &Value, from: &str, name: &str) -> Option<String> {
        let mut at = from;
        loop {
            let slash = if at.is_empty() { "" } else { "/" };
            let path = format!("{at}{slash}node_modules/{name}");
            if lock["packages"].get(&path).is_some() {
                return Some(path);
            }
            if at.is_empty() {
                return None;
            }
            at = at.rfind("/node_modules/").map_or("", |end| &at[..end]);
        }
    }

    #[test]
    fn each_package_in_excalidraws_bundle_is_there_once() {
        let crate_folder = Path::new(env!("CARGO_MANIFEST_DIR"));
        let lock = crate_folder.join("../../../Scripts/excalidraw/package-lock.json");
        let lock: Value = serde_json::from_str(&fs::read_to_string(lock).unwrap()).unwrap();
        // Scripts/excalidraw/build.mjs leaves the first out; the others are Excalidraw's
        // own build tools, which it lists as if it needed them.
        let left_out = ["@excalidraw/mermaid-to-excalidraw", "sass", "cross-env"];
        let mut bundled = BTreeSet::new();
        let mut paths = vec![String::new()];
        let mut seen = BTreeSet::new();
        while let Some(path) = paths.pop() {
            let package = &lock["packages"][&path];
            for name in package["dependencies"].as_object().into_iter().flat_map(|it| it.keys()) {
                let Some(found) = installed(&lock, &path, name) else { continue };
                if !left_out.contains(&name.as_str()) && seen.insert(found.clone()) {
                    let version = lock["packages"][&found]["version"].as_str().unwrap();
                    bundled.insert(format!("{name}@{version}"));
                    paths.push(found);
                }
            }
        }
        assert!(bundled.len() > 50, "{bundled:?}");

        let sources = sources(&crate_folder.join("pinned")).unwrap();
        let mut named: Vec<String> = Vec::new();
        for (_, source, _) in &sources {
            named.extend(packages(source).into_iter().map(str::to_owned));
        }
        named.sort();
        assert_eq!(named, bundled.into_iter().collect::<Vec<_>>());
    }

    #[test]
    fn a_patch_release_needs_nobody() {
        assert!(takes("0.24", "0.24.1") && takes("4", "4.1.0") && takes("0.24.1", "0.24.1"));
        assert!(!takes("0.24", "0.25.0") && !takes("0.2", "0.24.1"));
    }

    #[test]
    fn a_crate_with_no_text_is_refused_until_its_project_is_there() {
        let mut problems = Vec::new();
        // One names its licence only, one has the text of what it carries.
        let bare = [
            item("short", "1.0.0", vec![text("LICENSE", 17)]),
            item("inside", "1.0.0", vec![text("vendored/LICENSE", 900)]),
        ];
        fill(&mut bare.clone(), &[], &mut problems);
        assert_eq!(problems.len(), 2, "{problems:?}");

        problems.clear();
        let mut items = bare[1..].to_vec();
        fill(&mut items, &[project("inside", "1")], &mut problems);
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!(items[0].texts[0].title, "LICENSE");
        assert_eq!(items[0].texts[1].title, "vendored/LICENSE");
        assert!(items[0].note.is_some());
    }

    #[test]
    fn a_line_nothing_uses_is_refused() {
        let mut problems = Vec::new();
        let mut items = [item("own", "1.0.0", vec![text("LICENSE", 900)])];
        fill(&mut items, &[project("own", "1")], &mut problems);
        assert!(problems[0].contains("remove the line"), "{problems:?}");
        assert!(items[0].note.is_none());
    }

    #[test]
    fn a_crate_we_changed_is_others_still() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap();
        let package = |name: &str, folder: &str| {
            let manifest = root.join(folder).join("Cargo.toml");
            json!({ "name": name, "version": "1.1.0", "source": null, "license": "Apache-2.0",
                "manifest_path": manifest, "repository": "https://example.com" })
        };
        let packages = [
            package("gpui-base", "desktop/patched/gpui-base"),
            package("overterm-text", "core/crates/text"),
        ];
        let shipped = ["gpui-base", "overterm-text"]
            .map(|name| ((name.to_owned(), "1.1.0".to_owned()), BTreeSet::from(["macOS"])));
        let items = crates(&json!({ "packages": packages }), &shipped.into()).expect("read");
        let [item] = &items[..] else { panic!("only the one that isn't ours: {items:?}") };
        assert_eq!((item.name.as_str(), item.license.as_str()), ("gpui-base", "Apache-2.0"));
        assert_eq!(item.note.as_deref(), Some("changed by Overterm"));
        assert!(has_own(&item.texts));
    }

    #[test]
    fn a_text_two_share_is_written_once() {
        let items = [
            item("a", "1.0.0", vec![text("LICENSE", 300)]),
            item("b", "1.0.0", vec![text("COPYING", 300), text("NOTICE", 400)]),
        ];
        let (index, files) = layout(&items);
        assert_eq!(files.len(), 2);
        assert_eq!(index[0]["texts"][0]["file"], index[1]["texts"][0]["file"]);
        assert_eq!(index[1]["texts"][0]["title"], "COPYING");
    }

    #[test]
    fn cargos_tree_is_read() {
        let key = |name: &str, version: &str| Some((name.to_owned(), version.to_owned()));
        assert_eq!(tree_line("memchr v2.8.4 (*)"), key("memchr", "2.8.4"));
        assert_eq!(tree_line("spirv v0.4.0+sdk-1.4"), key("spirv", "0.4.0+sdk-1.4"));
        assert_eq!(tree_line(""), None);
    }
}
