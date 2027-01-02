//! A new object from a template: a text on the page that the person edits, and that goes the
//! way of every text that is applied. The templates are the app's own, and the files that the
//! person has for it in `Kubernetes/Templates` of the app's folder: one that is called as the
//! app's own takes its place.
//!
//! One template is one object, for that is what is tried, shown and asked about. None makes a
//! Secret: its values would be typed.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{AnyElement, App, Context as Cx, Entity, FontWeight, Window, div, prelude::*, px};
use overterm_kube::Context;
use overterm_kube::change::{Act, READ_ONLY};
use overterm_kube_detail::object::Place;
use overterm_kube_detail::yaml::file::objects;
use overterm_kube_rows::discovery::Served;
use overterm_platform::{Folder, Folders, kept};
use overterm_window::{Corner, Row, RowKind};

use crate::changing::NOT_ASKED;
use crate::editing::Edit;
use crate::going::{Going, To};
use crate::page::{Over, Page, Shows};
use crate::picker::{Choice, Item, Picker, typed_namespace};
use crate::switcher::on_page;

const NOT_HERE: &str = "A new object begins over a list of objects.";
const NOT_KNOWN: &str = "What this cluster serves isn't known yet.";
const WAITS: &str = "The new object begins once it is known what this cluster serves.";
const SECRET: &str =
    "It has a Secret in it, and none is made from a template: its values would be typed.";
const NAMESPACE: &str = "${namespace}";

/// Larger than any template.
const LONGEST: u64 = 256 * 1024;
/// So many of the person's are offered, of so many files that are looked at.
const MOST: usize = 100;
const MOST_LOOKED_AT: usize = 2_000;

macro_rules! own {
    ($($name:literal),* $(,)?) => {
        [$(($name, include_str!(concat!(
            "../../../../Resources/kubernetes/templates/", $name, ".yaml"
        )))),*]
    };
}

/// The app's. One more file is there, for the Swift app: a Secret's.
const OWN: [(&str, &str); 14] = own![
    "configmap",
    "cronjob",
    "deployment",
    "horizontalpodautoscaler",
    "ingress",
    "job",
    "networkpolicy",
    "persistentvolumeclaim",
    "poddisruptionbudget",
    "resourcequota",
    "role",
    "rolebinding",
    "service",
    "serviceaccount",
];

/// What the object of one of the app's is, by its own line: nothing is filled in for that.
fn kind_of(text: &str) -> Option<&str> {
    text.lines().find_map(|it| it.strip_prefix("kind:")).map(str::trim)
}

/// Where the person has theirs.
fn folder_of(folders: &Folders) -> PathBuf {
    folders.path(Folder::Support).join("Kubernetes").join("Templates")
}

/// For the list of everything: a row for each of the app's, and one for the person's folder.
/// It opens at each press of its key, so no file is read for it: the person's own are in the
/// page's choice.
pub fn rows(page: &Entity<Page>, cx: &App) -> Vec<Row> {
    if !page.read(cx).clusters.read(cx).options().is_on {
        return Vec::new();
    }
    let new = |(name, text): (&'static str, &'static str)| {
        let does = move |window: &mut Window, cx: &mut App| {
            on_page(window, cx, move |page, _, cx| page.new_named(name, cx));
        };
        let title = format!("New Kubernetes {}", kind_of(text)?);
        let row = Row::new(RowKind::Command, format!("kubernetes.template.{name}"), title, does);
        Some(row.detail("A template on the Kubernetes page: Diff, then Apply…"))
    };
    let page = page.clone();
    let opens = move |window: &mut Window, cx: &mut App| {
        page.update(cx, |it, cx| it.open_templates_folder(window, cx));
    };
    let title = "Open Kubernetes Templates Folder";
    let folder = Row::new(RowKind::Command, "kubernetes.templates", title, opens);
    let folder =
        folder.detail("Your own templates: a YAML file there, by name, replaces Overterm's");
    OWN.into_iter().filter_map(new).chain([folder]).collect()
}

/// One that is filled in, and is one object.
#[derive(Clone, PartialEq, Eq)]
pub struct Template {
    group: String,
    /// `Deployment`.
    kind: String,
    /// The one that the text names, else the one that was shown.
    namespace: String,
    /// What its file is called, without its ending.
    name: String,
    is_the_persons: bool,
    /// For which it was filled in.
    context: String,
    text: String,
}

/// It may have an environment's values in it, so it is never printed.
impl fmt::Debug for Template {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Template({} {})", self.kind, self.name)
    }
}

/// All there are, whatever the cluster makes of them.
#[derive(Debug, Default)]
struct Found {
    all: Vec<Template>,
    /// The person's that can't be used: the file, and why.
    unusable: Vec<(String, String)>,
    /// What else there is to say of their folder.
    note: Option<String>,
}

/// `text` with the namespace in it: in quotes where it is a whole value, for a name of digits
/// alone would be a number, and as it is within another word or within quotes.
fn filled(text: &str, namespace: &str) -> String {
    let mut all = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(NAMESPACE) {
        all.push_str(&rest[..at]);
        rest = &rest[at + NAMESPACE.len()..];
        let before = all.rsplit('\n').next().unwrap_or_default();
        let is_open = |quote| before.matches(quote).count() % 2 == 1;
        let begins = before.ends_with([' ', '[', '{', ','])
            && before.trim_end().ends_with([':', '-', '[', '{', ',']);
        let after = rest.split('\n').next().unwrap_or_default();
        let ends = after.trim().is_empty()
            || after.starts_with(" #")
            || after.trim_start().starts_with([',', ']', '}']);
        match begins && ends && !is_open('"') && !is_open('\'') {
            true => all.push_str(&serde_json::Value::from(namespace).to_string()),
            false => all.push_str(namespace),
        }
    }
    all + rest
}

/// The object that `text` makes, or why it isn't offered.
fn read(
    text: &str,
    name: &str,
    is_the_persons: bool,
    context: &str,
    namespace: &str,
) -> Result<Template, String> {
    // As Windows may have written it, or a checkout there.
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let text = filled(&text, namespace);
    let all = objects(&text)?;
    if all.iter().any(|it| it.kind.group.is_empty() && it.kind.kind == "Secret") {
        return Err(SECRET.into());
    }
    let [one] = &all[..] else {
        return Err(format!("It has {} objects in it: a template is one.", all.len()));
    };
    Ok(Template {
        group: one.kind.group.clone(),
        kind: one.kind.kind.clone(),
        namespace: one.namespace.clone().unwrap_or_else(|| namespace.to_owned()),
        name: name.to_owned(),
        is_the_persons,
        context: context.to_owned(),
        text,
    })
}

/// A file's name as it can be shown.
fn shown(name: &str) -> String {
    let mut all = String::new();
    for it in name.chars() {
        match it.is_ascii_graphic() || it == ' ' {
            true => all.push(it),
            false => all.extend(it.escape_debug()),
        }
    }
    all
}

/// The names of the person's files, in order, and whether there are more.
fn files(folder: &Path) -> io::Result<(Vec<PathBuf>, bool)> {
    let mut entries = match std::fs::read_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Default::default()),
        entries => entries?,
    };
    let is_one = |path: &PathBuf| {
        let is_hidden = path.file_name().is_none_or(|it| it.to_string_lossy().starts_with('.'));
        let ending = path.extension().unwrap_or_default();
        !is_hidden && ["yaml", "yml"].iter().any(|it| ending.eq_ignore_ascii_case(it))
    };
    let mut all = Vec::new();
    for entry in entries.by_ref().take(MOST_LOOKED_AT) {
        all.push(entry?.path());
    }
    all.retain(is_one);
    all.sort();
    let is_more = all.len() > MOST || entries.next().is_some();
    all.truncate(MOST);
    Ok((all, is_more))
}

/// A file's text. None: it went meanwhile.
fn text_of(path: &Path) -> Result<Option<String>, String> {
    let bytes = kept::read(path, LONGEST).map_err(|error| {
        let (why, path) = (error.to_string(), path.display().to_string());
        match why.strip_prefix(&path) {
            Some(why) => format!("It{why}."),
            None => format!("It can't be read: {why}."),
        }
    })?;
    let text = bytes.map(String::from_utf8).transpose();
    text.map_err(|_| "It isn't text in UTF-8.".into())
}

/// The app's and the person's. Blocks.
fn all(folder: &Path, context: &str, namespace: &str) -> Found {
    let mut found = Found::default();
    let (paths, is_more) = files(folder).unwrap_or_else(|error| {
        found.note = Some(format!("That folder can't be read: {error}."));
        Default::default()
    });
    if is_more {
        found.note = Some(format!("Only {MOST} of the files there are offered."));
    }
    for path in paths {
        let of = |it: Option<&std::ffi::OsStr>| shown(&it.unwrap_or_default().to_string_lossy());
        let text = match text_of(&path) {
            Ok(Some(text)) => Ok(text),
            Ok(None) => continue,
            Err(why) => Err(why),
        };
        let name = of(path.file_stem());
        match text.and_then(|text| read(&text, &name, true, context, namespace)) {
            Ok(it) => found.all.push(it),
            Err(why) => found.unusable.push((of(path.file_name()), why)),
        }
    }
    for (name, text) in OWN {
        let is_replaced = found.all.iter().any(|it| it.name.eq_ignore_ascii_case(name));
        if !is_replaced {
            found.all.extend(read(text, name, false, context, namespace));
        }
    }
    found
}

impl Template {
    fn served<'a>(&self, kinds: &'a [Served]) -> Option<&'a Served> {
        kinds.iter().find(|it| it.kind.group == self.group && it.name == self.kind)
    }

    /// Why none is made there, as far as it is known.
    fn refused(&self, kinds: &[Served], context: &Context) -> Option<String> {
        match self.served(kinds) {
            Some(served) => Act::refused_new(served, context),
            None => Some(format!("This cluster serves no {}.", self.kind)),
        }
    }

    /// Its text under where it would go.
    fn headed(&self, context: &Context, place: &Place) -> String {
        let production = if context.is_as_production() { "PRODUCTION · " } else { "" };
        let whose: String = context.title().chars().filter(|it| !it.is_control()).collect();
        let at = match &place.namespace {
            Some(namespace) => format!("namespace {}", shown(namespace)),
            None => "in no namespace".into(),
        };
        format!(
            "# A new {} — {production}{whose} · {at}\n\
             # In memory only. Apply… has the server try it, shows what it makes of it, and asks.\n\
             {}",
            place.title, self.text
        )
    }
}

/// What is there to choose from: those of the `kind` that shows first, and last the person's
/// that can't be used.
fn offered(found: Found, kinds: &[Served], kind: &str, context: &Context) -> Vec<Item> {
    let Found { all, mut unusable, .. } = found;
    let mut usable = Vec::new();
    for it in all {
        match it.refused(kinds, context) {
            None => usable.push(it),
            Some(why) if it.is_the_persons => unusable.push((it.name, why)),
            Some(_) => {}
        }
    }
    let is_shown =
        |it: &Template| it.served(kinds).is_some_and(|served| served.kind.to_string() == kind);
    usable.sort_by_cached_key(|it| {
        (!is_shown(it), it.kind.clone(), !it.is_the_persons, it.name.clone())
    });
    let item = |title, detail, choice| Item {
        choice: Choice::Template(choice),
        title,
        detail,
        is_typed: false,
        is_production: false,
    };
    let usable = usable.into_iter().map(|it| match it.is_the_persons {
        true => item(format!("{} — {}", it.kind, it.name), "yours".into(), Ok(Arc::new(it))),
        false => item(it.kind.clone(), String::new(), Ok(Arc::new(it))),
    });
    let unusable = unusable.into_iter().map(|(file, why)| {
        let said = format!("{file} can't be used. {why}");
        item(file, why, Err(said))
    });
    usable.chain(unusable).collect()
}

impl Page {
    /// `T`: which template it is to be. No request is made for it.
    pub fn open_templates(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        if self.shows != Shows::List {
            return self.say(NOT_HERE, cx);
        }
        let Some((context, namespace)) = self.begins_in(cx) else { return };
        let folder = folder_of(self.clusters.read(cx).platform().folders());
        let reads = cx.background_executor().spawn(async move {
            let found = all(&folder, &context, &namespace);
            (found, folder, context)
        });
        cx.spawn_in(window, async move |this, cx| {
            let (found, folder, context) = reads.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.offer_templates(found, &folder, &context, window, cx);
            });
        })
        .detach();
    }

    /// The context and the namespace that a new object would be made in. None: it says why
    /// there can't be one.
    fn begins_in(&mut self, cx: &mut Cx<Self>) -> Option<(String, String)> {
        let looks = self.looks.as_ref()?;
        if !looks.context.is_writable() {
            self.say(READ_ONLY, cx);
            return None;
        }
        let (own, scope) = (looks.context.opens_in(), &looks.scope);
        let namespace = scope.one(own).or(own).unwrap_or("default").to_owned();
        if typed_namespace(&namespace).as_ref() != Some(&namespace) {
            let why = format!("“{}” isn't a name that a namespace can have.", shown(&namespace));
            self.say(why, cx);
            return None;
        }
        Some((looks.context.name.clone(), namespace))
    }

    /// The one that is called so, from elsewhere in the window: at once, or as soon as it is
    /// known what the cluster serves. Without a context it says why there is none.
    fn new_named(&mut self, name: &'static str, cx: &mut Cx<Self>) {
        if let Some(why) = self.moved(cx).map(Context::moved) {
            return self.say(why, cx);
        }
        let is_read = self.clusters.read(cx).is_read;
        if let Some(why) = self.says_nothing(cx).filter(|_| is_read) {
            return self.say(why, cx);
        }
        if self.looks.is_some() && self.begins_in(cx).is_none() {
            return;
        }
        let context = self.looks.as_ref().map(|it| it.context.name.clone()).unwrap_or_default();
        self.going = Some(Going { context, namespace: String::new(), to: To::New(name) });
        self.say(WAITS, cx);
        self.arrive(cx);
    }

    /// What the cluster serves is known. The person's own file of that name takes its place, as
    /// it does among those that are offered.
    pub(crate) fn begin_named(&mut self, name: &'static str, cx: &mut Cx<Self>) {
        self.says = None;
        let Some((context, namespace)) = self.begins_in(cx) else { return };
        let folder = folder_of(self.clusters.read(cx).platform().folders());
        let reads = cx.background_executor().spawn(async move {
            let Found { all, unusable, .. } = all(&folder, &context, &namespace);
            let is_it = |it: &str| it.eq_ignore_ascii_case(name);
            let stem = |file: &str| file.rsplit_once('.').is_some_and(|it| is_it(it.0));
            let theirs = unusable.into_iter().find(|it| stem(&it.0));
            (all.into_iter().find(|it| is_it(&it.name)), theirs)
        });
        cx.spawn(async move |this, cx| {
            let (Some(template), theirs) = reads.await else { return };
            let _ = this.update(cx, |this, cx| {
                this.begin_with(Arc::new(template), cx);
                if let Some((file, why)) = theirs.filter(|_| this.says.is_none()) {
                    this.say(format!("Overterm's: your {file} can't be used. {why}"), cx);
                }
            });
        })
        .detach();
    }

    /// As [`new_from`](Self::new_from), from whatever the page shows.
    fn begin_with(&mut self, template: Arc<Template>, cx: &mut Cx<Self>) {
        // Who left the page meanwhile wants none.
        let Some(looks) = self.looks.as_ref().filter(|_| self.is_shown) else { return };
        if looks.context.name != template.context {
            return self.say(NOT_ASKED, cx);
        }
        let Some(discovery) = &looks.discovery else { return self.say(NOT_KNOWN, cx) };
        if let Some(why) = template.refused(discovery.kinds(), &looks.context) {
            return self.say(why, cx);
        }
        let then = template.clone();
        if self.holds(None, |it, cx| it.begin_with(then, cx), cx) {
            return;
        }
        self.over = None;
        if self.shows != Shows::List {
            let kind = self.kind.clone();
            self.leave_detail(cx);
            self.show_kind(&kind, cx);
        }
        self.new_from(template, cx);
    }

    /// Shows the folder of the person's own in the system's file manager, made if it isn't
    /// there.
    fn open_templates_folder(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        let platform = self.clusters.read(cx).platform().clone();
        // Both wait for the system.
        let shows = cx.background_executor().spawn(async move {
            let folder = folder_of(platform.folders());
            let made = platform.folders().make(Folder::Support);
            made.and_then(|_| std::fs::create_dir_all(&folder))
                .map_err(|error| format!("{} can't be made: {error}.", folder.display()))?;
            platform.openers().reveal(&folder).map_err(|error| error.to_string())
        });
        cx.spawn_in(window, async move |this, cx| {
            let Err(why) = shows.await else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                // The page may not be on screen.
                let corner = Corner { title: "Kubernetes".into(), words: why.into(), open: None };
                let _ = this.window.clone().update(cx, |it, cx| {
                    it.show_corner(corner, |_, _, _| (), window, cx);
                });
            });
        })
        .detach();
    }

    fn offer_templates(
        &mut self,
        found: Found,
        folder: &Path,
        context: &str,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        let is_free = self.is_shown && self.over.is_none() && self.shows == Shows::List;
        let looks = self.looks.as_ref().filter(|it| is_free && it.context.name == context);
        let Some(looks) = looks else { return };
        let Some(discovery) = &looks.discovery else { return self.say(NOT_KNOWN, cx) };
        let yours = format!("Your own are the YAML files in {}.", folder.display());
        let note = [Some(yours), found.note.clone()].into_iter().flatten().collect::<Vec<_>>();
        let items = offered(found, discovery.kinds(), &self.kind, &looks.context);
        let picker = Picker::templates(items, note.join(" "));
        let (field, _hears) = self.asks("New from a template — a kind, or your own", window, cx);
        self.over = Some(Over::Picker { picker, field, _hears });
        cx.notify();
    }

    /// Its text in the detail's place.
    pub fn new_from(&mut self, template: Arc<Template>, cx: &mut Cx<Self>) {
        let then = template.clone();
        if self.holds(None, |it, cx| it.new_from(then, cx), cx) {
            return;
        }
        let Some(looks) = &self.looks else { return };
        if self.shows != Shows::List || looks.context.name != template.context {
            return self.say(NOT_ASKED, cx);
        }
        let kinds = looks.discovery.as_ref().map(|it| it.kinds()).unwrap_or_default();
        let Some(served) = template.served(kinds) else { return self.say(NOT_KNOWN, cx) };
        let namespace = Some(&*template.namespace);
        let place = Place::new(served.kind.clone(), &served.name, namespace, "");
        let text = template.headed(&looks.context, &place);
        if !self.may(Act::Apply, std::slice::from_ref(&place), cx) {
            return;
        }
        self.leave_detail(cx);
        self.in_window(|it, window, cx| it.edit_new(place, text, window, cx), cx);
    }

    pub fn new_drawn(&self, edit: &Edit, cx: &mut Cx<Self>) -> AnyElement {
        let title = div().flex_none().px(px(12.0)).pt(px(10.0)).pb(px(6.0));
        let title = title.font_weight(FontWeight::SEMIBOLD).text_color(self.theme.text);
        div()
            .debug_selector(|| "new object".into())
            .size_full()
            .flex()
            .flex_col()
            .child(title.child(format!("New {}", edit.place.title)))
            .child(div().flex_1().min_h_0().child(self.edit_drawn(edit, cx)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SERVICE: &str = "apiVersion: v1\nkind: Service\nmetadata:\n  name: web\n";
    const A_SECRET: &str = "apiVersion: v1\nkind: Secret\nmetadata: {name: key}\n";

    fn one(text: &str) -> Result<Template, String> {
        read(text, "mine", true, "fake-dev", "shop")
    }

    #[test]
    fn each_of_the_apps_own_is_one_object_of_the_namespace() {
        for (name, text) in OWN {
            // As a checkout on Windows may have it.
            for text in
                [text.replace("\r\n", "\n"), text.replace("\r\n", "\n").replace('\n', "\r\n")]
            {
                let it = read(&text, name, false, "fake-dev", "42").unwrap();
                assert_eq!(it.kind.to_lowercase(), name);
                assert_eq!(it.namespace, "42", "{name}");
                assert!(!it.text.contains(['$', '\r']), "{name}");
            }
        }
    }

    #[test]
    fn the_namespace_is_one_value_wherever_it_stands() {
        let all = [
            ("namespace: ${namespace}", "namespace: \"42\""),
            ("namespace: ${namespace} # here", "namespace: \"42\" # here"),
            ("- ${namespace}", "- \"42\""),
            ("{namespace: ${namespace}, a: b}", "{namespace: \"42\", a: b}"),
            ("[${namespace},${namespace}]", "[\"42\",\"42\"]"),
            ("namespace: \"${namespace}\"", "namespace: \"42\""),
            ("a: 'in ${namespace}'", "a: 'in 42'"),
            ("a: \"it: ${namespace} , b\"", "a: \"it: 42 , b\""),
            ("host: web.${namespace}.example.com", "host: web.42.example.com"),
            ("host: ${namespace}.example.com", "host: 42.example.com"),
            ("run: echo ${HOME} ${namespace}", "run: echo ${HOME} 42"),
        ];
        for (text, wanted) in all {
            assert_eq!(filled(text, "42"), wanted);
        }
    }

    #[test]
    fn no_secret_comes_by_a_template() {
        let list = "apiVersion: v1\nkind: List\nitems:\n- {apiVersion: v1, kind: Secret, \
                    metadata: {name: key}}\n";
        let behind = format!("{SERVICE}---\n{A_SECRET}");
        let quoted = A_SECRET.replace("Secret", "\"\\x53ecret\"");
        let named = "apiVersion: v1\na: &it Secret\nkind: *it\nmetadata: {name: key}\n";
        for text in [A_SECRET, list, &behind, &quoted, named, &A_SECRET.replace('\n', "\r\n")] {
            assert_eq!(one(text).unwrap_err(), SECRET, "{text}");
        }
        // And another group's kind of that name is none.
        assert!(one(&A_SECRET.replace("v1", "acme.io/v1")).is_ok());
        assert!(OWN.iter().all(|it| !it.1.contains("kind: Secret")));
    }

    #[test]
    fn what_isnt_one_object_says_why() {
        let why = |text: &str| one(text).unwrap_err();
        let two = format!("{SERVICE}---\n{}", SERVICE.replace("web", "api"));
        assert_eq!(why(&two), "It has 2 objects in it: a template is one.");
        assert_eq!(why("# nothing\n"), "There is no object in it.");
        assert!(why("name: {{ .Values.name }}\n").contains("chart's template"));
        let it = one(&format!("\u{feff}{SERVICE}")).unwrap();
        assert_eq!((&*it.namespace, &*it.text), ("shop", SERVICE));
        let there = one(&format!("{SERVICE}  namespace: pay\n")).unwrap();
        assert_eq!(there.namespace, "pay", "its own stays");
        assert!(!format!("{it:?}").contains("apiVersion"));
    }

    #[test]
    fn the_persons_files_are_bounded_and_none_is_dropped_silently() {
        let folder = tempfile::tempdir().unwrap();
        let own = || all(&folder.path().join("none"), "fake-dev", "shop");
        assert_eq!((own().all.len(), own().unusable.len(), own().note), (OWN.len(), 0, None));
        let put = |name: &str, text: &[u8]| std::fs::write(folder.path().join(name), text).unwrap();
        put("service.YML", SERVICE.as_bytes());
        put("job.yaml", b"a: [1");
        put("key.yaml", A_SECRET.as_bytes());
        put("latin.yaml", b"a: \xff");
        put("long.yaml", &vec![b'#'; LONGEST as usize + 1]);
        put("notes.txt", b"nothing");
        put(".hidden.yaml", b"nothing");
        std::fs::create_dir(folder.path().join("folder.yaml")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(folder.path().join("service.YML"), folder.path().join("z.yaml"))
            .unwrap();
        let found = all(folder.path(), "fake-dev", "shop");
        let named = |name: &str| found.all.iter().filter(|it| it.name == name).collect::<Vec<_>>();
        let [service] = named("service")[..] else { panic!("one of them") };
        assert!(service.is_the_persons && !named("job")[0].is_the_persons);
        let why = |name: &str| &found.unusable.iter().find(|it| it.0 == name).unwrap().1;
        assert_eq!(why("key.yaml"), SECRET);
        assert_eq!(why("long.yaml"), "It is too large.");
        assert_eq!(why("latin.yaml"), "It isn't text in UTF-8.");
        assert!(why("job.yaml").starts_with("Line "), "{}", why("job.yaml"));
        #[cfg(unix)]
        assert_eq!((&**why("folder.yaml"), &**why("z.yaml")).0, "It is no plain file.");
        assert_eq!(found.unusable.len(), if cfg!(unix) { 6 } else { 5 });
        assert_eq!(found.note, None);
        (0..MOST).for_each(|it| put(&format!("a{it}.yaml"), SERVICE.as_bytes()));
        let found = all(folder.path(), "fake-dev", "shop");
        assert_eq!(found.all.iter().filter(|it| it.is_the_persons).count(), MOST);
        assert!(found.note.unwrap().starts_with("Only 100 of the files"));
    }
}
