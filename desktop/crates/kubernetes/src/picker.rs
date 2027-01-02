//! `n` and `c`: a short list over the page to pick namespaces or a context from, narrowed
//! by what is typed.
//!
//! A namespace may be typed in full too. Often the server refuses to list them to somebody
//! who may read one of them.

use std::collections::BTreeSet;
use std::sync::Arc;

use overterm_kube::inside::Entry;
use overterm_kube::settings::Class;
use overterm_kube::tab::Runs;
use overterm_kube::{Context, Contexts};
use overterm_kube_detail::outside::Container;
use overterm_kube_rows::scope::Scope;
use overterm_search::fuzzy_score;

use crate::leading::Here;
use crate::snippets::Fills;
use crate::template::Template;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    Namespaces,
    Contexts,
    /// Where the same object is that one is compared with.
    Elsewhere {
        is_namespaced: bool,
    },
    /// A pod's, to go into one.
    Containers,
    /// What something was before, to go back to.
    Revisions,
    /// What a new object begins as.
    Templates,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    Scope(Scope),
    Context(String),
    /// Of the context that is shown, where none is named; and the object's own namespace.
    Elsewhere {
        context: Option<String>,
        namespace: Option<String>,
    },
    Container(Box<Entry>, String),
    Runs(Box<Runs>),
    /// One whose image is wanted here.
    Here(Here, Box<Container>),
    /// One that a saved command wants.
    Fills(Box<Fills>, String),
    /// Or why that one can't be used.
    Template(Result<Arc<Template>, String>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub choice: Choice,
    pub title: String,
    pub detail: String,
    /// Not one of the list, but what was typed.
    pub is_typed: bool,
    pub is_production: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picker {
    pub of: Of,
    items: Vec<Item>,
    /// Why the list is short, where it is.
    pub note: Option<String>,
    checked: BTreeSet<String>,
    /// Every namespace there is, where the server said so: all of them ticked are all.
    all: BTreeSet<String>,
    query: String,
    pub index: usize,
}

/// What is known of a context's namespaces.
#[derive(Clone, Debug, Default)]
pub struct Known<'a> {
    pub listed: &'a [String],
    /// The list is the server's, and whole.
    pub is_whole: bool,
    pub favourites: &'a [String],
    pub own: Option<&'a str>,
    pub note: Option<String>,
}

/// What a class is called in a sentence and beside a name.
pub fn class_title(class: Class) -> &'static str {
    match class {
        Class::Production => "Production",
        Class::Remote => "Remote",
        Class::Local => "Local",
    }
}

/// `Production · read-only`.
pub fn class_said(context: &Context) -> String {
    let may = if context.is_writable() { "writable" } else { "read-only" };
    format!("{} · {may}", class_title(context.class()))
}

/// A name that a namespace can have (RFC 1123), in small letters.
pub fn typed_namespace(text: &str) -> Option<String> {
    let name = text.trim().to_ascii_lowercase();
    let is_word = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    let is_name = (1..=63).contains(&name.len())
        && name.bytes().all(|byte| is_word(byte) || byte == b'-')
        && name.bytes().next().is_some_and(is_word)
        && name.bytes().last().is_some_and(is_word);
    is_name.then_some(name)
}

/// `a,b`: several of them, each a name.
fn typed_namespaces(text: &str) -> Option<Vec<String>> {
    let parts = text.split(',').filter(|part| !part.is_empty());
    parts.map(typed_namespace).collect::<Option<Vec<_>>>().filter(|names| !names.is_empty())
}

impl Item {
    fn namespace(name: &str, detail: &str, is_typed: bool) -> Self {
        Self {
            choice: Choice::Scope(Scope::of([name])),
            title: name.to_owned(),
            detail: detail.to_owned(),
            is_typed,
            is_production: false,
        }
    }
}

impl Item {
    fn beside(name: &str, detail: &str, is_typed: bool) -> Self {
        let choice = Choice::Elsewhere { context: None, namespace: Some(name.to_owned()) };
        Self { choice, ..Self::namespace(name, detail, is_typed) }
    }
}

impl Picker {
    /// All of them first, then those the person has most to do with, then the server's.
    pub fn namespaces(known: Known, shown: &Scope) -> Self {
        let everywhere = Item {
            choice: Choice::Scope(Scope::all()),
            title: "All namespaces".into(),
            detail: "0".into(),
            is_typed: false,
            is_production: false,
        };
        let mut items = vec![everywhere];
        let favourites = known.favourites.iter().map(|name| (&**name, "favourite"));
        let own = known.own.map(|name| (name, "the context's"));
        let listed = known.listed.iter().map(|name| (&**name, ""));
        let shown_ones = shown.names().map(|name| {
            (name, if known.listed.iter().any(|it| it == name) { "" } else { "typed" })
        });
        let mut had = BTreeSet::new();
        for (name, detail) in favourites.chain(own).chain(shown_ones).chain(listed) {
            if had.insert(name) {
                items.push(Item::namespace(name, detail, false));
            }
        }
        let first = shown.names().next();
        let index = items.iter().position(|item| Some(&*item.title) == first).unwrap_or(0);
        let is_whole = known.is_whole && known.note.is_none();
        Self {
            of: Of::Namespaces,
            note: known.note,
            checked: shown.names().map(Into::into).collect(),
            all: known.listed.iter().filter(|_| is_whole).cloned().collect(),
            query: String::new(),
            items,
            index,
        }
    }

    /// Every context, as the files name them.
    pub fn contexts(contexts: &Contexts, shown: Option<&str>) -> Self {
        let current = contexts.current().map(|it| &*it.name);
        let item = |context: &Context| {
            let mut detail = class_said(context);
            if context.title() != context.name {
                detail = format!("{detail} · {}", context.name);
            }
            if Some(&*context.name) == current {
                detail += " · current";
            }
            Item {
                choice: Choice::Context(context.name.clone()),
                title: context.title().to_owned(),
                detail,
                is_typed: false,
                is_production: context.is_production(),
            }
        };
        let index = contexts.iter().position(|it| Some(&*it.name) == shown).unwrap_or(0);
        let items = contexts.iter().map(item).collect();
        let (checked, all) = Default::default();
        Self { of: Of::Contexts, items, note: None, checked, all, query: String::new(), index }
    }

    /// The other contexts, then the other namespaces of the one that is shown.
    pub fn elsewhere(
        contexts: &Contexts,
        shown: &str,
        namespace: Option<&str>,
        listed: &[String],
    ) -> Self {
        let others = Self::contexts(contexts, None).items.into_iter().filter_map(|it| {
            let Choice::Context(name) = &it.choice else { return None };
            let context = Some(name.clone()).filter(|it| it != shown)?;
            let namespace = namespace.map(Into::into);
            Some(Item { choice: Choice::Elsewhere { context: Some(context), namespace }, ..it })
        });
        let beside = listed.iter().filter(|it| namespace.is_some_and(|had| had != **it));
        let beside = beside.map(|it| Item::beside(it, "another namespace here", false));
        let (checked, all) = Default::default();
        Self {
            of: Of::Elsewhere { is_namespaced: namespace.is_some() },
            items: others.chain(beside).collect(),
            note: None,
            checked,
            all,
            query: String::new(),
            index: 0,
        }
    }

    /// Which of a pod's containers to go into.
    pub fn containers(entry: Entry) -> Self {
        let item = |(at, name): (usize, &String)| Item {
            choice: Choice::Container(Box::new(entry.clone()), name.clone()),
            title: name.clone(),
            detail: if at == 0 { "kubectl's own choice".into() } else { String::new() },
            is_typed: false,
            is_production: false,
        };
        let (checked, all) = Default::default();
        Self {
            of: Of::Containers,
            items: entry.containers.iter().enumerate().map(item).collect(),
            note: None,
            checked,
            all,
            query: String::new(),
            index: 0,
        }
    }

    /// Containers by their names, the one first that `kubectl` would take.
    pub fn names(all: &[String], choice: impl Fn(&String) -> Choice) -> Self {
        let item = |name: &String| Item {
            choice: choice(name),
            title: name.clone(),
            detail: String::new(),
            is_typed: false,
            is_production: false,
        };
        let (checked, known) = Default::default();
        Self {
            of: Of::Containers,
            items: all.iter().map(item).collect(),
            note: None,
            checked,
            all: known,
            query: String::new(),
            index: 0,
        }
    }

    /// What something was before, each with what is run to go back to it.
    pub fn revisions(all: Vec<(Runs, String, String)>) -> Self {
        let item = |(runs, title, detail)| Item {
            choice: Choice::Runs(Box::new(runs)),
            title,
            detail,
            is_typed: false,
            is_production: false,
        };
        let (checked, known) = Default::default();
        Self {
            of: Of::Revisions,
            items: all.into_iter().map(item).collect(),
            note: None,
            checked,
            all: known,
            query: String::new(),
            index: 0,
        }
    }

    /// Which of them is wanted on this computer.
    pub fn images(what: Here, all: Vec<Container>) -> Self {
        let item = |it: Container| Item {
            title: it.name.clone(),
            detail: it.image.clone(),
            choice: Choice::Here(what, Box::new(it)),
            is_typed: false,
            is_production: false,
        };
        let (checked, known) = Default::default();
        Self {
            of: Of::Containers,
            items: all.into_iter().map(item).collect(),
            note: None,
            checked,
            all: known,
            query: String::new(),
            index: 0,
        }
    }

    /// What a new object can begin as, in that order.
    pub fn templates(items: Vec<Item>, note: String) -> Self {
        let (checked, all) = Default::default();
        Self {
            of: Of::Templates,
            items,
            note: Some(note),
            checked,
            all,
            query: String::new(),
            index: 0,
        }
    }

    /// Another in its place: what was typed and is chosen stays.
    pub fn take(&mut self, next: Self) {
        // What was typed is first only while nothing else fits: the person chose nothing yet.
        let is_first = |item: &Item| item.is_typed && self.index == 0;
        let chosen = self.selected().filter(|item| !is_first(item)).map(|item| item.choice);
        *self = Self { query: std::mem::take(&mut self.query), ..next };
        let place = self.results().iter().position(|item| Some(&item.choice) == chosen.as_ref());
        self.index = place.unwrap_or(0);
    }

    /// Takes what became known since, and leaves what the person did.
    pub fn learn(&mut self, known: Known) {
        let shown = Scope::of(&self.checked);
        self.take(Self::namespaces(known, &shown));
    }

    pub fn set_query(&mut self, query: &str) {
        if self.query != query {
            (self.query, self.index) = (query.to_owned(), 0);
        }
    }

    /// What the query lets through, best first, and what it names itself.
    pub fn results(&self) -> Vec<Item> {
        let query = self.query.trim();
        if query.is_empty() {
            return self.items.clone();
        }
        let score = |item: &Item| Some((fuzzy_score(query, &item.title)?, item.clone()));
        let mut found: Vec<_> = self.items.iter().filter_map(score).collect();
        found.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        let mut found: Vec<_> = found.into_iter().map(|(_, item)| item).collect();
        match self.of {
            Of::Namespaces => {}
            Of::Elsewhere { is_namespaced: true } => {
                let item =
                    typed_namespace(query).map(|it| Item::beside(&it, "This namespace here", true));
                found.extend(
                    item.filter(|it| !self.items.iter().any(|had| had.choice == it.choice)),
                );
                return found;
            }
            Of::Contexts
            | Of::Elsewhere { .. }
            | Of::Containers
            | Of::Revisions
            | Of::Templates => return found,
        }
        if query.contains(',') {
            if let Some(names) = typed_namespaces(query) {
                let item = Item::namespace(&names.join(", "), "Show these namespaces", true);
                let choice = Choice::Scope(Scope::of(&names));
                found.insert(0, Item { choice, ..item });
            }
        } else if let Some(name) = typed_namespace(query) {
            let item = Item::namespace(&name, "Use this namespace", true);
            if !self.items.iter().any(|it| it.choice == item.choice) {
                // Where nothing is listed, what is typed is what is meant.
                let at = if self.note.is_some() { 0 } else { found.len() };
                found.insert(at, item);
            }
        }
        found
    }

    pub fn selected(&self) -> Option<Item> {
        self.results().into_iter().nth(self.index)
    }

    pub fn step(&mut self, by: isize) {
        let count = self.results().len() as isize;
        if count > 0 {
            self.index = (self.index as isize + by).rem_euclid(count) as usize;
        }
    }

    /// Whether it has a box, and what is in that.
    pub fn is_checked(&self, item: &Item) -> Option<bool> {
        let Choice::Scope(scope) = &item.choice else { return None };
        match scope.names().len() {
            0 => Some(self.checked.is_empty()),
            1 => Some(scope.names().all(|name| self.checked.contains(name))),
            _ => None,
        }
    }

    /// Ticks the one that is chosen, or takes that back: the namespaces to show then.
    /// Every one there is, ticked, is all of them: one watch instead of many.
    pub fn toggle(&mut self) -> Option<Scope> {
        let Choice::Scope(scope) = self.selected()?.choice else { return None };
        let names: Vec<String> = scope.names().map(Into::into).collect();
        match &names[..] {
            [] => self.checked.clear(),
            [name] if self.checked.remove(name) => {}
            [name] => {
                self.checked.insert(name.clone());
            }
            _ => self.checked = names.into_iter().collect(),
        }
        if self.checked.len() > 1 && !self.all.is_empty() && self.all.is_subset(&self.checked) {
            self.checked.clear();
        }
        Some(Scope::of(&self.checked))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(all: &[&str]) -> Vec<String> {
        all.iter().map(|it| (*it).to_owned()).collect()
    }

    fn titles(picker: &Picker) -> Vec<String> {
        picker.results().into_iter().map(|it| it.title).collect()
    }

    #[test]
    fn what_a_person_has_to_do_with_is_first() {
        let (listed, favourites) = (names(&["api", "pay", "shop"]), names(&["pay"]));
        let known = Known {
            listed: &listed,
            favourites: &favourites,
            own: Some("shop"),
            ..Known::default()
        };
        let picker = Picker::namespaces(known, &Scope::of(["api", "secret"]));
        assert_eq!(titles(&picker), ["All namespaces", "pay", "shop", "api", "secret"]);
        assert_eq!(picker.index, 3, "the first that is shown");
        let details: Vec<_> = picker.items.iter().map(|it| &*it.detail).collect();
        assert_eq!(details, ["0", "favourite", "the context's", "", "typed"]);
        let checked: Vec<_> = picker.items.iter().filter_map(|it| picker.is_checked(it)).collect();
        assert_eq!(checked, [false, false, false, true, true]);
    }

    #[test]
    fn a_name_that_isnt_listed_can_be_typed() {
        let listed = names(&["shop"]);
        let mut picker = Picker::namespaces(
            Known { listed: &listed, is_whole: true, ..Known::default() },
            &Scope::all(),
        );
        picker.set_query(" Sho ");
        assert_eq!(titles(&picker), ["shop", "sho"]);
        picker.set_query("shop");
        assert_eq!(titles(&picker), ["shop"]);
        picker.set_query("pay,Shop");
        assert_eq!(picker.selected().unwrap().choice, Choice::Scope(Scope::of(["pay", "shop"])));
        for wrong in ["-a", "a_b", "a/../b", "ş", &"a".repeat(64), "a,-b", ","] {
            picker.set_query(wrong);
            assert!(!picker.results().iter().any(|it| it.is_typed), "{wrong}");
        }
        // Nobody may list them: what is typed is what is meant.
        let known = Known { note: Some("Not allowed".into()), ..Known::default() };
        let mut picker = Picker::namespaces(known, &Scope::of(["shop"]));
        picker.set_query("sho");
        assert_eq!(picker.selected().unwrap().title, "sho");
    }

    #[test]
    fn all_that_are_ticked_are_all() {
        let listed = names(&["api", "shop"]);
        let known = Known { listed: &listed, is_whole: true, ..Known::default() };
        let mut picker = Picker::namespaces(known.clone(), &Scope::of(["api"]));
        picker.index = 2;
        assert_eq!(picker.selected().unwrap().title, "shop");
        assert_eq!(picker.toggle(), Some(Scope::all()));
        assert_eq!(picker.toggle(), Some(Scope::of(["shop"])));
        assert_eq!(picker.toggle(), Some(Scope::all()), "none is all, too");
        // The person goes on where they were while more becomes known.
        picker.set_query("sh");
        let more = names(&["api", "shell", "shop"]);
        picker.learn(Known { listed: &more, ..known });
        assert_eq!(picker.selected().unwrap().title, "shop");
        picker.step(-1);
        picker.step(5);
        assert!(picker.selected().is_some());
        // Whoever types before the list is there means what comes with it.
        let mut picker = Picker::namespaces(Known::default(), &Scope::of(["shop"]));
        picker.set_query("she");
        assert!(picker.selected().unwrap().is_typed);
        picker.learn(Known { listed: &more, ..Known::default() });
        assert_eq!(picker.selected().unwrap().title, "shell");
    }

    #[test]
    fn an_object_is_compared_with_one_that_isnt_itself() {
        let listed = names(&["shop", "tools"]);
        let contexts = Contexts::default();
        let mut picker = Picker::elsewhere(&contexts, "fake-dev", Some("shop"), &listed);
        assert_eq!(titles(&picker), ["tools"]);
        picker.set_query("pay");
        let pay = Choice::Elsewhere { context: None, namespace: Some("pay".into()) };
        assert_eq!(picker.selected().unwrap().choice, pay);
        let mut whole = Picker::elsewhere(&contexts, "fake-dev", None, &listed);
        whole.set_query("pay");
        assert!(whole.results().is_empty(), "a node is in no namespace");
    }
}
