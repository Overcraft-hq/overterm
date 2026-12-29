//! A collection's files made, renamed and copied as Swift's `APIWorkspace`
//! and `APIImport` make them: Bruno's own layout, a file a request and a
//! folder a folder, `seq` its place.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use overterm_api::bru::{BruFile, Pair};
use overterm_api::collection::{CONFIG_NAME, Collection};
use overterm_api::import::{ApiImport, Folder};

/// A name as a file may be called: no slashes or colons (Swift's `fileName`).
pub fn file_name(name: &str) -> String {
    let cleaned = name.trim().replace(['/', ':'], "-");
    if cleaned.is_empty() { "Untitled".to_owned() } else { cleaned }
}

/// `name.bru`, or `name 2.bru` when that is taken (Swift's `APIImport.unique`).
pub fn unique(path: &Path, is_folder: bool) -> PathBuf {
    if !path.exists() {
        return path.to_owned();
    }
    let parent = path.parent().unwrap_or(Path::new(""));
    let extension = if is_folder {
        String::new()
    } else {
        path.extension().map(|it| it.to_string_lossy().into_owned()).unwrap_or_default()
    };
    let base = if is_folder { path.file_name() } else { path.file_stem() };
    let base = base.map(|it| it.to_string_lossy().into_owned()).unwrap_or_default();
    for n in 2..1000 {
        let name = if extension.is_empty() {
            format!("{base} {n}")
        } else {
            format!("{base} {n}.{extension}")
        };
        let candidate = parent.join(name);
        if !candidate.exists() {
            return candidate;
        }
    }
    path.to_owned()
}

/// An address as the environment's variable that points there (`{{baseUrl}}/`):
/// `baseUrl` where it does, else the longest (Swift's `BrowserRequestBru.templated`).
pub fn templated(url: &str, variables: &BTreeMap<String, String>) -> String {
    let points = |(name, value): (&String, &String)| {
        let base = value.strip_suffix('/').unwrap_or(value);
        let lower = base.to_lowercase();
        let host = lower.strip_prefix("http://").or(lower.strip_prefix("https://"))?;
        let rest = url.strip_prefix(base)?;
        let is_whole = rest.is_empty() || rest.starts_with(['/', '?', '#']);
        (!host.is_empty() && is_whole).then(|| (name.clone(), base.len()))
    };
    let all: Vec<_> = variables.iter().filter_map(points).collect();
    let own = all.iter().find(|(name, _)| name == "baseUrl");
    match own.or(all.iter().rev().max_by_key(|(_, length)| *length)) {
        Some((name, length)) => format!("{{{{{name}}}}}{}", &url[*length..]),
        None => url.to_owned(),
    }
}

fn exists(path: &Path) -> io::Error {
    let name = path.file_name().map(|it| it.to_string_lossy().into_owned()).unwrap_or_default();
    io::Error::new(io::ErrorKind::AlreadyExists, format!("“{name}” is already there."))
}

/// A new request in `folder`, after the last one there.
pub fn new_request(
    collection: Option<&Collection>,
    folder: &Path,
    name: &str,
    file: Option<BruFile>,
) -> io::Result<PathBuf> {
    let path = folder.join(format!("{}.bru", file_name(name)));
    if path.exists() {
        return Err(exists(&path));
    }
    let item = collection.and_then(|it| it.item(folder));
    let last = item.and_then(|it| it.children.as_ref()?.iter().filter_map(|it| it.seq).max());
    let seq = last.unwrap_or(0) + 1;
    let file = match file {
        Some(mut file) => {
            file.set_name(name);
            file.set_seq(Some(seq));
            file
        }
        None => BruFile::new_request(name, "get", "", seq),
    };
    std::fs::write(&path, file.text())?;
    Ok(path)
}

pub fn new_folder(parent: &Path, name: &str) -> io::Result<PathBuf> {
    let folder = parent.join(file_name(name));
    if folder.exists() {
        return Err(exists(&folder));
    }
    std::fs::create_dir(&folder)?;
    let mut meta = BruFile::new();
    meta.set_pairs("meta", vec![Pair::new("name", name)], false);
    std::fs::write(folder.join("folder.bru"), meta.text())?;
    Ok(folder)
}

/// A request's meta name and its file, or a folder and its folder.bru's name.
pub fn rename(path: &Path, is_folder: bool, name: &str) -> io::Result<PathBuf> {
    let parent = path.parent().unwrap_or(Path::new(""));
    if is_folder {
        let target = parent.join(file_name(name));
        if target != path {
            if target.exists() {
                return Err(exists(&target));
            }
            std::fs::rename(path, &target)?;
        }
        let meta = target.join("folder.bru");
        let text = std::fs::read_to_string(&meta).unwrap_or_default();
        let mut file = BruFile::parse(&text);
        file.set_name(name);
        std::fs::write(meta, file.text())?;
        return Ok(target);
    }
    let target = parent.join(format!("{}.bru", file_name(name)));
    let mut file = BruFile::parse(&std::fs::read_to_string(path)?);
    file.set_name(name);
    if target != path {
        if target.exists() {
            return Err(exists(&target));
        }
        std::fs::rename(path, &target)?;
    }
    std::fs::write(&target, file.text())?;
    Ok(target)
}

/// A copy beside it, named "<name> copy" (Swift's `duplicate`).
pub fn duplicate(path: &Path, name: &str) -> io::Result<PathBuf> {
    let mut file = BruFile::parse(&std::fs::read_to_string(path)?);
    let parent = path.parent().unwrap_or(Path::new(""));
    let mut copy = format!("{name} copy");
    let mut target = parent.join(format!("{}.bru", file_name(&copy)));
    let mut n = 2;
    while target.exists() {
        copy = format!("{name} copy {n}");
        target = parent.join(format!("{}.bru", file_name(&copy)));
        n += 1;
    }
    file.set_name(&copy);
    file.set_seq(Some(file.seq().unwrap_or(0) + 1));
    std::fs::write(&target, file.text())?;
    Ok(target)
}

/// bruno.json as Swift writes it: two spaces, keys sorted.
fn config(name: &str) -> String {
    let name = overterm_api::import::serialized(&overterm_api::import::Json::String(name.into()));
    format!(
        "{{\n  \"ignore\" : [\n    \"node_modules\",\n    \".git\"\n  ],\n  \"name\" : {name},\n  \"type\" : \"collection\",\n  \"version\" : \"1\"\n}}"
    )
}

/// A new collection at `folder` (made where it isn't): bruno.json, a Local
/// environment, nothing else (Swift's `newCollection`).
pub fn new_collection(folder: &Path, name: &str, base_url: &str) -> io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let file = folder.join(CONFIG_NAME);
    if file.exists() {
        return Err(exists(&file));
    }
    std::fs::write(&file, config(name))?;
    let environments = folder.join("environments");
    std::fs::create_dir_all(&environments)?;
    let mut local = BruFile::new();
    local.set_pairs("vars", vec![Pair::new("baseUrl", base_url)], false);
    std::fs::write(environments.join("Local.bru"), local.text())?;
    Ok(folder.to_owned())
}

/// Where a checkout's new collection goes: `bruno/`, or beside it when that
/// is taken.
pub fn new_collection_place(top: &Path, name: &str) -> PathBuf {
    let preferred = top.join("bruno");
    if preferred.exists() {
        unique(&top.join(format!("bruno-{}", file_name(name))), true)
    } else {
        preferred
    }
}

/// An import written as a collection of its own at `folder`, which must hold
/// no bruno.json yet (Swift's `writeCollection`).
pub fn write_collection(import: &ApiImport, folder: &Path) -> io::Result<PathBuf> {
    let file = folder.join(CONFIG_NAME);
    if file.exists() {
        return Err(exists(&file));
    }
    std::fs::create_dir_all(folder)?;
    std::fs::write(&file, config(&import.name))?;
    if let Some(shared) = &import.collection_file
        && shared.blocks().next().is_some()
    {
        std::fs::write(folder.join("collection.bru"), shared.text())?;
    }
    write_environments(import, folder)?;
    write(&import.root, folder, true)?;
    Ok(folder.to_owned())
}

/// An import written as a folder of an existing collection (Swift's
/// `writeFolder`): what the API shared — auth, headers, vars, scripts,
/// tests, docs — in the folder's folder.bru; its environments merged into
/// the collection's, nothing they set changed. The folder.
pub fn write_folder(import: &ApiImport, collection: &Path) -> io::Result<PathBuf> {
    let folder = unique(&collection.join(file_name(&import.name)), true);
    std::fs::create_dir_all(&folder)?;
    let mut meta = import.root.settings.clone().unwrap_or_default();
    if let Some(shared) = &import.collection_file {
        for block in shared.blocks() {
            let name = block.name.as_str();
            let kept = name.starts_with("auth")
                || name == "headers"
                || name.starts_with("vars")
                || name.starts_with("script:")
                || name == "tests"
                || name == "docs";
            if !kept {
                continue;
            }
            match &block.content {
                overterm_api::bru::Content::Dictionary(pairs) => {
                    meta.set_pairs(name, pairs.clone(), false)
                }
                overterm_api::bru::Content::Text(text) => meta.set_text(name, Some(text)),
                overterm_api::bru::Content::List(items) => meta.set_list(name, items.clone()),
            }
        }
    }
    meta.set_name(&import.name);
    std::fs::write(folder.join("folder.bru"), meta.text())?;
    write_environments(import, collection)?;
    write(&import.root, &folder, true)?;
    Ok(folder)
}

/// What an environment of the collection already sets otherwise than the
/// import's: left as it is, and said.
pub fn environment_conflicts(import: &ApiImport, collection: &Path) -> Vec<String> {
    let mut said = Vec::new();
    for environment in &import.environments {
        let path =
            collection.join("environments").join(format!("{}.bru", file_name(&environment.name)));
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let theirs = overterm_api::variables::Variables::map(&BruFile::parse(&text).pairs("vars"));
        for pair in environment.file.pairs("vars") {
            if let Some(value) = theirs.get(&pair.key).filter(|it| **it != pair.value) {
                said.push(format!(
                    "{} already sets {} to {value}; the imported API's is {}. It was left as it is.",
                    environment.name, pair.key, pair.value
                ));
            }
        }
    }
    said
}

fn write_environments(import: &ApiImport, collection: &Path) -> io::Result<()> {
    if import.environments.is_empty() {
        return Ok(());
    }
    let folder = collection.join("environments");
    std::fs::create_dir_all(&folder)?;
    for environment in &import.environments {
        let path = folder.join(format!("{}.bru", file_name(&environment.name)));
        let Ok(text) = std::fs::read_to_string(&path) else {
            std::fs::write(&path, environment.file.text())?;
            continue;
        };
        // One of that name is there: what it lacks is added, nothing it sets changed.
        let existing = BruFile::parse(&text);
        let mut merged = existing.clone();
        let mut have: Vec<String> = existing.pairs("vars").into_iter().map(|it| it.key).collect();
        have.extend(existing.secret_names());
        let added: Vec<Pair> = environment
            .file
            .pairs("vars")
            .into_iter()
            .filter(|it| !have.contains(&it.key))
            .collect();
        if !added.is_empty() {
            let mut vars = existing.pairs("vars");
            vars.extend(added);
            merged.set_pairs("vars", vars, false);
        }
        let secrets: Vec<String> =
            environment.file.secret_names().into_iter().filter(|it| !have.contains(it)).collect();
        if !secrets.is_empty() {
            let mut names = existing.secret_names();
            names.extend(secrets);
            merged.set_list("vars:secret", names);
        }
        if merged != existing {
            std::fs::write(&path, merged.text())?;
        }
    }
    Ok(())
}

fn write(folder: &Folder, into: &Path, is_root: bool) -> io::Result<()> {
    if !is_root {
        let mut meta = folder.settings.clone().unwrap_or_default();
        meta.set_name(&folder.name);
        std::fs::write(into.join("folder.bru"), meta.text())?;
    }
    for (index, request) in folder.requests.iter().enumerate() {
        let mut file = request.file.clone();
        file.set_seq(Some(index as i64 + 1));
        let name = file.name();
        let name = if name.is_empty() { format!("Request {}", index + 1) } else { name };
        let target = unique(&into.join(format!("{}.bru", file_name(&name))), false);
        std::fs::write(target, file.text())?;
    }
    for (index, child) in folder.folders.iter().enumerate() {
        let target = unique(&into.join(file_name(&child.name)), true);
        std::fs::create_dir_all(&target)?;
        let mut with_seq = child.clone();
        let mut meta = with_seq.settings.clone().unwrap_or_default();
        meta.set_seq(Some(index as i64 + 1));
        with_seq.settings = Some(meta);
        write(&with_seq, &target, false)?;
    }
    Ok(())
}

/// What a file holds as an import: OpenAPI (JSON or YAML), a Postman
/// collection, a `.http` file (Swift's `APIImport.read`).
pub fn read_import(path: &Path) -> Result<ApiImport, String> {
    let name = path.file_name().map(|it| it.to_string_lossy().into_owned()).unwrap_or_default();
    let bytes = std::fs::read(path).map_err(|_| format!("{name} can't be read."))?;
    let text = String::from_utf8_lossy(&bytes);
    let extension = path.extension().map(|it| it.to_string_lossy().to_lowercase());
    if matches!(extension.as_deref(), Some("http" | "rest")) {
        let stem = path.file_stem().map(|it| it.to_string_lossy().into_owned()).unwrap_or_default();
        return Ok(overterm_api::http_file::make(&text, &stem));
    }
    let document = overterm_api::import::parse_document(&text)
        .ok_or_else(|| format!("{name} can't be read as JSON or YAML."))?;
    if overterm_api::postman::is_postman(&document) {
        return Ok(overterm_api::postman::make(&document));
    }
    if overterm_api::openapi::is_openapi(&document) {
        return Ok(overterm_api::openapi::make(&document, None));
    }
    Err(format!("{name} isn't an OpenAPI document, a Postman collection or a .http file."))
}

// MARK: Order and place

/// The requests beside the one at `path` in its folder, in the tree's order
/// (by seq, then name) — itself among them. Folders aren't reordered.
pub fn sibling_requests(
    collection: &Collection,
    path: &Path,
) -> Vec<overterm_api::collection::Item> {
    let Some(parent) = path.parent() else { return Vec::new() };
    let Some(folder) = collection.tree.find(parent) else { return Vec::new() };
    let children = folder.children.as_deref().unwrap_or_default();
    children.iter().filter(|it| !it.is_folder()).cloned().collect()
}

/// Puts the request at `path` at `index` among the requests beside it,
/// writing the meta `seq` of only those whose number changes (Swift's
/// `reorder`): the numbers they have dealt out again in the new order — a
/// swap writes two files — unless they repeat or are missing, when they are
/// 1, 2, 3… Each file's seq read from it now, not the tree's copy. The files
/// written; none when it is already there.
pub fn reorder(collection: &Collection, path: &Path, index: usize) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut fresh = Vec::new();
    for mut sibling in sibling_requests(collection, path) {
        // Gone since the tree was read: no longer beside it.
        let Ok(text) = std::fs::read_to_string(&sibling.path) else { continue };
        let file = BruFile::parse(&text);
        sibling.seq = file.seq();
        files.push((sibling.path.clone(), file));
        fresh.push(sibling);
    }
    let mut siblings = overterm_api::collection::sorted(fresh);
    let Some(from) = siblings.iter().position(|it| it.path == path) else { return Ok(Vec::new()) };
    let to = index.min(siblings.len() - 1);
    if from == to {
        return Ok(Vec::new());
    }
    let numbers: Vec<i64> = siblings.iter().filter_map(|it| it.seq).collect();
    let increasing =
        numbers.len() == siblings.len() && numbers.windows(2).all(|pair| pair[0] < pair[1]);
    let moved = siblings.remove(from);
    siblings.insert(to, moved);
    let dealt: Vec<i64> = if increasing {
        numbers
    } else {
        (1..=i64::try_from(siblings.len()).unwrap_or(i64::MAX)).collect()
    };
    let mut written = Vec::new();
    for (sibling, seq) in siblings.iter().zip(dealt) {
        if sibling.seq == Some(seq) {
            continue;
        }
        let Some((_, file)) = files.iter_mut().find(|(it, _)| *it == sibling.path) else {
            continue;
        };
        file.set_seq(Some(seq));
        std::fs::write(&sibling.path, file.text())?;
        written.push(sibling.path.clone());
    }
    Ok(written)
}

/// Where the request or folder at `path` can be moved: the collection's
/// folder and each folder in it, by the tree's names — not where it is,
/// nor (a folder) into itself or a folder of its own.
pub fn move_destinations(collection: &Collection, path: &Path) -> Vec<(PathBuf, String)> {
    let parent = path.parent().unwrap_or(path);
    let is_folder = path.is_dir();
    let mut found = Vec::new();
    fn walk(
        folder: &overterm_api::collection::Item,
        names: &mut Vec<String>,
        source: (&Path, &Path, bool),
        found: &mut Vec<(PathBuf, String)>,
    ) {
        let (path, parent, is_folder) = source;
        if is_folder && folder.path.starts_with(path) {
            return;
        }
        if folder.path != parent {
            found.push((folder.path.clone(), names.join(" / ")));
        }
        for child in folder.children.iter().flatten().filter(|it| it.is_folder()) {
            names.push(child.name.clone());
            walk(child, names, source, found);
            names.pop();
        }
    }
    walk(
        &collection.tree,
        &mut vec![collection.name.clone()],
        (path, parent, is_folder),
        &mut found,
    );
    found
}

/// Moves a request (its file) or a folder into `folder` of the same
/// collection (Swift's `move`): a request goes last there, its meta `seq`
/// the only line rewritten. Where it already is, nothing; into itself,
/// refused. Its new place.
pub fn move_into(collection: &Collection, path: &Path, folder: &Path) -> io::Result<PathBuf> {
    let name = path.file_name().map(|it| it.to_string_lossy().into_owned()).unwrap_or_default();
    if folder == path || folder.starts_with(path) {
        return Err(io::Error::other(format!("“{name}” can't go into itself.")));
    }
    if path.parent() == Some(folder) {
        return Ok(path.to_owned());
    }
    let target = folder.join(&name);
    if target.exists() {
        return Err(exists(&target));
    }
    let is_folder = path.is_dir();
    let last = collection
        .tree
        .find(folder)
        .and_then(|it| it.children.as_ref())
        .into_iter()
        .flatten()
        .filter(|it| !it.is_folder())
        .filter_map(|it| it.seq)
        .max()
        .unwrap_or(0);
    std::fs::rename(path, &target)?;
    if is_folder {
        return Ok(target);
    }
    let written = std::fs::read_to_string(&target).and_then(|text| {
        let mut file = BruFile::parse(&text);
        if file.seq() == Some(last + 1) {
            return Ok(());
        }
        file.set_seq(Some(last + 1));
        std::fs::write(&target, file.text())
    });
    if let Err(why) = written {
        // The seq not written: the move undone, so what is open still names
        // the file where it is. If even that fails, the move stands.
        if std::fs::rename(&target, path).is_ok() {
            return Err(why);
        }
    }
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_as_files_may_be_called() {
        assert_eq!(file_name(" a/b:c "), "a-b-c");
        assert_eq!(file_name("  "), "Untitled");
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Users.bru");
        assert_eq!(unique(&path, false), path);
        std::fs::write(&path, "").unwrap();
        assert_eq!(unique(&path, false), folder.path().join("Users 2.bru"));
    }

    #[test]
    fn a_request_and_a_folder_made_renamed_and_copied() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        new_collection(root, "Shop", "http://localhost:3000").unwrap();
        assert!(
            std::fs::read_to_string(root.join("bruno.json"))
                .unwrap()
                .contains("\"name\" : \"Shop\"")
        );
        let made = new_folder(root, "Users").unwrap();
        let collection = Collection::load(root).unwrap();
        let first = new_request(Some(&collection), &made, "List", None).unwrap();
        let collection = Collection::load(root).unwrap();
        let second = new_request(Some(&collection), &made, "Create", None).unwrap();
        let read = |path: &Path| BruFile::parse(&std::fs::read_to_string(path).unwrap());
        assert_eq!((read(&first).seq(), read(&second).seq()), (Some(1), Some(2)));
        assert!(new_request(None, &made, "List", None).is_err(), "taken");
        let renamed = rename(&second, false, "Add user").unwrap();
        assert_eq!(renamed, made.join("Add user.bru"));
        assert_eq!(read(&renamed).name(), "Add user");
        assert!(!second.exists());
        let copy = duplicate(&renamed, "Add user").unwrap();
        assert_eq!(read(&copy).name(), "Add user copy");
        let moved = rename(&made, true, "People").unwrap();
        assert_eq!(read(&moved.join("folder.bru")).name(), "People");
    }

    #[test]
    fn an_address_is_the_environments_variable() {
        let variables = |all: &[(&str, &str)]| {
            all.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect()
        };
        let at = |all: &[(&str, &str)]| templated("http://localhost:3000/", &variables(all));
        assert_eq!(at(&[]), "http://localhost:3000/");
        assert_eq!(at(&[("host", "http://localhost:3000/")]), "{{host}}/");
        let both = [("a", "http://localhost:3000"), ("baseUrl", "http://localhost:3000")];
        assert_eq!(at(&both), "{{baseUrl}}/");
        // Another port that begins as it, no address, and none of the web's.
        let others = [("a", "http://localhost:300"), ("b", "http://"), ("c", ""), ("d", "x")];
        assert_eq!(at(&others), "http://localhost:3000/");
    }
}
