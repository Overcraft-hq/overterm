//! A block of ports for each new worktree, so that two servers of one repository don't
//! want the same one. Off until the person turns it on.

use std::io;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::file::Kept;
use crate::setup::ends_line;
use crate::task::worktree_of;

/// What a repository's worktrees get.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ports {
    pub is_on: bool,
    pub size: u16,
    /// Besides `PORT`, which is always the block's first: each the next one.
    pub variables: Vec<String>,
}

impl Default for Ports {
    fn default() -> Self {
        Self { is_on: false, size: 10, variables: Vec::new() }
    }
}

impl Ports {
    pub const SIZES: RangeInclusive<u16> = 2..=100;

    /// The names in what somebody typed, with commas, spaces or lines between them.
    pub fn variables(typed: &str) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for name in typed.split(|it| matches!(it, ',' | ' ') || ends_line(it)) {
            if !name.is_empty() && name != "PORT" && !names.iter().any(|it| it == name) {
                names.push(name.to_owned());
            }
        }
        names
    }

    /// Why it can't be so.
    pub fn problem(&self) -> Option<String> {
        if !self.is_on {
            return None;
        }
        if !Self::SIZES.contains(&self.size) {
            let (least, most) = (Self::SIZES.start(), Self::SIZES.end());
            return Some(format!("A port block holds {least} to {most} ports."));
        }
        if let Some(bad) = self.variables.iter().find(|name| !is_variable(name)) {
            return Some(format!("“{bad}” isn’t a variable name a shell takes."));
        }
        let count = self.variables.len() + 1;
        (count > usize::from(self.size))
            .then(|| format!("{count} variables need a block of at least {count} ports."))
    }

    pub(crate) fn read(found: &Value) -> Self {
        let default = Self::default();
        let size = found["size"].as_u64().map(|size| u16::try_from(size).unwrap_or(u16::MAX));
        Self {
            is_on: found["enabled"].as_bool().unwrap_or_default(),
            size: size.unwrap_or(default.size),
            variables: texts(&found["variables"]),
        }
    }

    pub(crate) fn written(&self) -> Value {
        json!({"enabled": self.is_on, "size": self.size, "variables": self.variables})
    }
}

/// None of Overterm's own.
pub fn is_variable(name: &str) -> bool {
    let is_letter = |letter: char| letter.is_ascii_alphabetic() || letter == '_';
    name.starts_with(is_letter)
        && name.chars().all(|letter| is_letter(letter) || letter.is_ascii_digit())
        && !name.starts_with("OVERTERM_")
}

pub(crate) fn texts(found: &Value) -> Vec<String> {
    let list = found.as_array().map(Vec::as_slice).unwrap_or_default();
    list.iter().filter_map(|it| it.as_str().map(str::to_owned)).collect()
}

/// The ports of one worktree.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub worktree: PathBuf,
    pub repository: PathBuf,
    /// Its branch, else its folder.
    pub name: String,
    pub ports: RangeInclusive<u16>,
    pub variables: Vec<String>,
    rest: Map<String, Value>,
}

impl Block {
    /// What a shell in it is given.
    pub fn environment(&self) -> Vec<(String, String)> {
        let (first, last) = (self.ports.start(), self.ports.end());
        let named = self.variables.iter().cloned().zip(self.ports.clone().skip(1));
        let mut all = vec![("PORT".to_owned(), first.to_string())];
        all.push(("OVERTERM_PORT_RANGE".to_owned(), format!("{first}-{last}")));
        all.extend(named.map(|(name, port)| (name, port.to_string())));
        all
    }

    /// What `port` is there for. `None`: it isn't one of these, or nobody named it.
    pub fn variable(&self, port: u16) -> Option<&str> {
        let at = self.ports.clone().position(|it| it == port)?;
        match at.checked_sub(1) {
            None => Some("PORT"),
            Some(at) => self.variables.get(at).map(String::as_str),
        }
    }

    /// `42000–42009`
    pub fn span(&self) -> String {
        format!("{}–{}", self.ports.start(), self.ports.end())
    }

    /// `42000–42009: PORT 42000, API_PORT 42001`
    pub fn said(&self) -> String {
        let named = self.variables.iter().zip(self.ports.clone().skip(1));
        let named: String = named.map(|(name, port)| format!(", {name} {port}")).collect();
        format!("{}: PORT {}{named}", self.span(), self.ports.start())
    }

    fn read(found: &Value) -> Option<Self> {
        let whole = |name: &str| found[name].as_u64().and_then(|it| u16::try_from(it).ok());
        let text = |name: &str| found[name].as_str().map(str::to_owned);
        let (start, size) = (whole("start")?, whole("size").filter(|size| *size > 0)?);
        let mut rest = found.as_object()?.clone();
        rest.retain(|name, _| !NAMES.contains(&name.as_str()));
        Some(Self {
            worktree: text("worktree")?.into(),
            repository: text("repo").unwrap_or_default().into(),
            name: text("name").unwrap_or_default(),
            ports: start..=start.checked_add(size - 1)?,
            variables: texts(&found["variables"]),
            rest,
        })
    }

    fn written(&self) -> Value {
        let mut all = self.rest.clone();
        let known = [
            json!(self.name),
            json!(self.repository.to_string_lossy()),
            json!(self.ports.len()),
            json!(self.ports.start()),
            json!(self.variables),
            json!(self.worktree.to_string_lossy()),
        ];
        all.extend(NAMES.into_iter().map(str::to_owned).zip(known));
        Value::Object(all)
    }
}

const NAMES: [&str; 6] = ["name", "repo", "size", "start", "variables", "worktree"];

/// Where the blocks are: above what frameworks take by themselves (3000, 5173, 8080), and
/// not where the system takes its ports for connections from, which on Linux is 32768 and
/// up, and elsewhere 49152.
pub const RANGE: RangeInclusive<u16> =
    if cfg!(target_os = "linux") { 20000..=26999 } else { 42000..=48999 };

/// The lowest block that is free in `within`: nobody's, and nothing listens there now.
pub fn free(
    size: u16,
    taken: &[RangeInclusive<u16>],
    within: RangeInclusive<u16>,
    is_busy: impl Fn(u16) -> bool,
) -> Option<RangeInclusive<u16>> {
    let mut start = *within.start();
    loop {
        let block = start..=start.checked_add(size.checked_sub(1)?)?;
        if block.end() > within.end() {
            return None;
        }
        let crosses =
            |it: &&RangeInclusive<u16>| it.start() <= block.end() && block.start() <= it.end();
        let after = taken.iter().find(crosses).map(|it| *it.end());
        match after.or_else(|| block.clone().rev().find(|port| is_busy(*port))) {
            Some(last) => start = last.checked_add(1)?,
            None => return Some(block),
        }
    }
}

/// The blocks that worktrees have, in a file.
#[derive(Debug)]
pub struct Blocks {
    file: Kept,
    all: Vec<Block>,
    unread: Vec<Value>,
}

impl Blocks {
    pub fn open(file: impl Into<PathBuf>) -> Self {
        let (file, found) = Kept::open(file.into(), "port blocks", Value::is_array);
        let mut it = Self { file, all: Vec::new(), unread: Vec::new() };
        for one in found.iter().flat_map(|list| list.as_array().into_iter().flatten()) {
            match Block::read(one) {
                Some(block) => it.all.push(block),
                None => it.unread.push(one.clone()),
            }
        }
        it
    }

    pub fn note(&self) -> Option<&str> {
        self.file.note()
    }

    pub fn all(&self) -> &[Block] {
        &self.all
    }

    /// The block of the worktree that `folder` is in.
    pub fn around(&self, folder: &Path) -> Option<&Block> {
        let worktree = worktree_of(folder, self.all.iter().map(|it| it.worktree.as_path()))?;
        self.all.iter().find(|it| it.worktree == worktree)
    }

    /// A block for `worktree`: the one that it has, else a free one. `None`: there is none,
    /// or it isn't to have any.
    pub fn reserve(
        &mut self,
        worktree: &Path,
        repository: &Path,
        name: &str,
        ports: &Ports,
        is_busy: impl Fn(u16) -> bool,
    ) -> io::Result<Option<&Block>> {
        if !ports.is_on || ports.problem().is_some() {
            return Ok(None);
        }
        let at = match self.all.iter().position(|it| it.worktree == worktree) {
            Some(at) => at,
            None => {
                let taken: Vec<_> = self.all.iter().map(|it| it.ports.clone()).collect();
                let Some(free) = free(ports.size, &taken, RANGE, is_busy) else { return Ok(None) };
                self.all.push(Block {
                    worktree: worktree.to_owned(),
                    repository: repository.to_owned(),
                    name: name.to_owned(),
                    ports: free,
                    variables: ports.variables.clone(),
                    rest: Map::new(),
                });
                self.write()?;
                self.all.len() - 1
            }
        };
        Ok(Some(&self.all[at]))
    }

    /// Gives back that of a worktree which goes.
    pub fn release(&mut self, worktree: &Path) -> io::Result<()> {
        self.keep(|block| block.worktree != worktree)
    }

    /// And those of worktrees that somebody deleted ([`overterm_platform::is_deleted`]).
    pub fn forget_deleted(&mut self, is_deleted: impl Fn(&Path) -> bool) -> io::Result<()> {
        self.keep(|block| !is_deleted(&block.worktree))
    }

    fn keep(&mut self, stays: impl Fn(&Block) -> bool) -> io::Result<()> {
        let before = self.all.len();
        self.all.retain(stays);
        if self.all.len() == before { Ok(()) } else { self.write() }
    }

    fn write(&self) -> io::Result<()> {
        let all = self.all.iter().map(Block::written).chain(self.unread.iter().cloned());
        self.file.write(&Value::Array(all.collect()))
    }

    /// For whoever looks at what listens here.
    pub fn summary(&self) -> Option<String> {
        summary(&self.all)
    }
}

/// The blocks in one line, the lowest first. None of none.
pub fn summary(blocks: &[Block]) -> Option<String> {
    let mut all: Vec<&Block> = blocks.iter().collect();
    all.sort_by_key(|it| *it.ports.start());
    let said: Vec<String> = all.iter().map(|it| format!("{} {}", it.span(), it.name)).collect();
    (!said.is_empty()).then(|| format!("Port blocks reserved by New Task: {}.", said.join(", ")))
}
