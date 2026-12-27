//! The filters that have a name: Overterm's own, then the person's, kept in
//! a file.

use std::io;
use std::path::PathBuf;

use jiff::ZonedDateTime;
use serde_json::{Value, json};

use crate::files;
use crate::page::Section;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    pub id: String,
    pub name: String,
    pub section: Section,
    pub filter: String,
}

impl Saved {
    /// `Listening · is:listening is:exposed`.
    pub fn said(&self) -> String {
        match self.filter.as_str() {
            "" => self.section.title().to_owned(),
            filter => format!("{} · {filter}", self.section.title()),
        }
    }

    pub fn is_built_in(&self) -> bool {
        self.id.starts_with(BUILT_IN)
    }

    /// Those that everybody has.
    pub fn built_in() -> [Self; 5] {
        let own = |id: &str, name: &str, section, filter: &str| Self {
            id: format!("{BUILT_IN}{id}"),
            name: name.to_owned(),
            section,
            filter: filter.to_owned(),
        };
        [
            own("servers", "Dev Servers", Section::Processes, "role:server is:mine"),
            own("strays", "Strays", Section::LeftBehind, ""),
            own("rosetta", "Under Rosetta", Section::Processes, "is:rosetta"),
            own("awake", "Preventing Sleep", Section::Processes, "is:awake"),
            own(
                "exposed",
                "Reachable from the Network",
                Section::Listening,
                "is:listening is:exposed",
            ),
        ]
    }

    fn read(value: &Value) -> Option<Self> {
        let text = |key: &str| Some(value.get(key)?.as_str()?.to_owned());
        let section = text("section")?;
        let section = Section::ALL.into_iter().find(|one| one.word() == section)?;
        Some(Self { id: text("id")?, name: text("name")?, section, filter: text("filter")? })
    }
}

const BUILT_IN: &str = "activity.builtin.";
/// More than anybody writes by hand.
const LARGEST: u64 = 1 << 20;

/// The person's, as their file has them.
#[derive(Debug)]
pub struct SavedFilters {
    path: PathBuf,
    saved: Vec<Saved>,
    last: u64,
}

impl SavedFilters {
    /// One that can't be read is set aside, so that nothing in it is written
    /// over.
    pub fn open(path: PathBuf, now: &ZonedDateTime) -> Self {
        let read = files::read(&path, LARGEST).and_then(|bytes| {
            let Some(bytes) = bytes else { return Ok(Vec::new()) };
            let values: Vec<Value> = serde_json::from_slice(&bytes)?;
            let saved: Option<Vec<Saved>> = values.iter().map(Saved::read).collect();
            saved.ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))
        });
        let mut saved = read.unwrap_or_else(|_| {
            let _ = files::set_aside(&path, now);
            Vec::new()
        });
        saved.retain(|one| !one.is_built_in());
        Self { path, saved, last: 0 }
    }

    /// Overterm's own, then the person's by their names.
    pub fn all(&self) -> Vec<Saved> {
        let mut own = self.saved.clone();
        own.sort_by_cached_key(|one| one.name.to_lowercase());
        Saved::built_in().into_iter().chain(own).collect()
    }

    /// Under the name of one that is there, it takes its place. `None` without
    /// a name or a filter, or by the name of one of Overterm's; the error is
    /// the file's, and then nothing is changed.
    pub fn save(
        &mut self,
        name: &str,
        section: Section,
        filter: &str,
        now: &ZonedDateTime,
    ) -> io::Result<Option<Saved>> {
        let (name, filter) = (name.trim(), filter.trim());
        let is_same = |other: &str| other.to_lowercase() == name.to_lowercase();
        if name.is_empty()
            || filter.is_empty()
            || Saved::built_in().iter().any(|one| is_same(&one.name))
        {
            return Ok(None);
        }
        let place = self.saved.iter().position(|one| is_same(&one.name));
        let id = match place {
            Some(place) => self.saved[place].id.clone(),
            None => self.new_id(now),
        };
        let new = Saved { id, name: name.to_owned(), section, filter: filter.to_owned() };
        let mut saved = self.saved.clone();
        match place {
            Some(place) => saved[place] = new.clone(),
            None => saved.push(new.clone()),
        }
        self.write(saved)?;
        Ok(Some(new))
    }

    /// One of Overterm's own stays.
    pub fn remove(&mut self, id: &str) -> io::Result<()> {
        let mut saved = self.saved.clone();
        saved.retain(|one| one.id != id);
        if saved.len() == self.saved.len() { Ok(()) } else { self.write(saved) }
    }

    /// Of the time, and a number for those of one moment.
    fn new_id(&mut self, now: &ZonedDateTime) -> String {
        loop {
            self.last += 1;
            let id = format!("{:x}-{}", now.timestamp().as_millisecond(), self.last);
            if self.saved.iter().all(|one| one.id != id) {
                return id;
            }
        }
    }

    fn write(&mut self, saved: Vec<Saved>) -> io::Result<()> {
        let all: Vec<Value> = saved
            .iter()
            .map(|one| {
                let section = one.section.word();
                json!({"id": one.id, "name": one.name, "section": section, "filter": one.filter})
            })
            .collect();
        files::write(&self.path, serde_json::to_string_pretty(&all)?.as_bytes())?;
        self.saved = saved;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filter::Filter;

    fn now() -> ZonedDateTime {
        "2026-09-27T14:30:05[UTC]".parse().unwrap()
    }

    #[test]
    fn filters_are_kept_by_their_name() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Activity/filters.json");
        let mut filters = SavedFilters::open(path.clone(), &now());
        assert_eq!(filters.all(), Saved::built_in());
        let mut save = |name: &str, section, filter: &str| {
            filters.save(name, section, filter, &now()).unwrap()
        };
        for (name, filter) in [("  ", "name:node"), ("node", " "), ("strays", "name:node")] {
            assert_eq!(save(name, Section::Processes, filter), None);
        }
        let first = save("acme", Section::Processes, "name:acme-server").unwrap();
        let again = save("Acme", Section::Listening, " port:3000 ").unwrap();
        let other = save("Aardvark", Section::Processes, "is:busy").unwrap();
        assert_eq!(first.id, again.id);
        assert_ne!(first.id, other.id);
        assert_eq!(again.said(), "Listening · port:3000");

        let written = std::fs::read_to_string(&path).unwrap();
        assert!(!written.contains("builtin"), "{written}");
        let mut read = SavedFilters::open(path.clone(), &now());
        assert_eq!(read.all(), filters.all());
        let names: Vec<String> = read.all().into_iter().skip(5).map(|one| one.name).collect();
        assert_eq!(names, ["Aardvark", "Acme"]);
        read.remove("activity.builtin.exposed").unwrap();
        read.remove(&again.id).unwrap();
        assert_eq!(SavedFilters::open(path, &now()).all().len(), 6);
    }

    /// As the Swift app wrote it.
    #[test]
    fn a_file_that_cant_be_read_is_set_aside() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("filters.json");
        let text =
            r#"[{"filter": "is:busy", "id": "0B1C", "name": "Busy", "section": "processes"}]"#;
        std::fs::write(&path, text).unwrap();
        assert_eq!(SavedFilters::open(path.clone(), &now()).all()[5].id, "0B1C");
        std::fs::write(&path, r#"[{"id": "by hand""#).unwrap();
        let mut filters = SavedFilters::open(path.clone(), &now());
        assert_eq!(filters.all().len(), 5);
        filters.save("Busy", Section::Processes, "is:busy", &now()).unwrap();
        let aside = folder.path().join("filters.unreadable-2026-09-27-143005.json");
        assert!(std::fs::read_to_string(aside).unwrap().contains("by hand") && path.exists());
    }

    #[test]
    fn overterms_own_are_words_of_the_filter() {
        let built_in = Saved::built_in();
        assert_eq!(built_in[1].said(), "Left Behind");
        for one in &built_in {
            assert!(one.is_built_in());
            assert_eq!(Filter::new(&one.filter).is_empty(), one.filter.is_empty());
        }
    }
}
