//! An answer's words: masked, and no longer than an agent can take.

use overterm_kube_rows::time;
use overterm_masking as masking;
use serde_json::Value;

/// As long as an answer may be, in characters.
pub(crate) const LONGEST: usize = 60_000;
/// A cell of a row.
const CELL: usize = 200;

/// Without addresses' passwords and names, and what has the look of a credential.
pub(crate) fn scrubbed(text: &str) -> String {
    masking::scrub(&masking::url::without_credentials(&masking::names::mask_urls(text)))
        .into_owned()
}

/// Every answer's last step.
pub(crate) fn finished(text: &str) -> String {
    beginning(&scrubbed(text), LONGEST)
}

/// The first `most` characters.
pub(crate) fn beginning(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        None => text.to_owned(),
        Some((at, _)) => {
            let left = text[at..].chars().count();
            format!("{}\n… ({left} more characters left out)", &text[..at])
        }
    }
}

/// The last `most`: of a log those count.
pub(crate) fn end(text: &str, most: usize) -> String {
    let left = text.chars().count().saturating_sub(most);
    if left == 0 {
        return text.to_owned();
    }
    let at = text.char_indices().nth(left).map_or(0, |it| it.0);
    format!("… (the first {left} characters left out)\n{}", &text[at..])
}

/// The first `most` bytes, or a few less: no letter is cut in two.
pub(crate) fn cut(text: &str, most: usize) -> &str {
    &text[..text.floor_char_boundary(most)]
}

/// One line of at most `most` characters.
pub(crate) fn short(text: &str, most: usize) -> String {
    let lines: Vec<_> = text.lines().filter(|it| !it.is_empty()).map(str::trim).collect();
    let flat = lines.join(" ");
    match flat.char_indices().nth(most) {
        None => flat,
        Some((at, _)) => format!("{} …", &flat[..at]),
    }
}

pub(crate) fn cell(text: &str) -> String {
    let flat = text.replace('\n', " ");
    match flat.char_indices().nth(CELL) {
        None => flat,
        Some((at, _)) => format!("{}…", &flat[..at]),
    }
}

/// Whether `text` has `words` in it, in capitals or not.
pub(crate) fn has(text: &str, words: &str) -> bool {
    text.to_lowercase().contains(&words.to_lowercase())
}

/// Rows under their heads, as `kubectl` lays them out.
pub(crate) fn table(heads: &[String], rows: &[Vec<String>]) -> String {
    let mut widths: Vec<_> = heads.iter().map(|it| it.chars().count()).collect();
    for row in rows {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = (*width).max(cell.chars().count());
        }
    }
    let line = |cells: &[String]| {
        let last = cells.len().saturating_sub(1);
        let padded = cells.iter().zip(&widths).enumerate().map(|(at, (cell, width))| match at {
            _ if at == last => cell.clone(),
            _ => format!("{cell:<width$}"),
        });
        padded.collect::<Vec<_>>().join("   ").trim().to_owned()
    };
    let lines: Vec<_> =
        std::iter::once(line(heads)).chain(rows.iter().map(|it| line(it))).collect();
    lines.join("\n")
}

/// `5m`: how long ago `at` was, as `kubectl` says an age.
pub(crate) fn age(at: i64, now: i64) -> String {
    time::said(((now - at) / 1_000).max(0))
}

/// `2026-01-01T00:00:00Z`.
pub(crate) fn stamp(at: i64) -> String {
    let seconds = at.div_euclid(1_000);
    jiff::Timestamp::from_second(seconds).map(|it| it.to_string()).unwrap_or_default()
}

/// `30s`, `10m`, `2h`, `1d` and `90` in seconds.
pub(crate) fn duration(text: &str) -> Option<i64> {
    let text = text.trim().to_lowercase();
    let (number, scale) = match text.char_indices().next_back()? {
        (at, 's') => (&text[..at], 1),
        (at, 'm') => (&text[..at], 60),
        (at, 'h') => (&text[..at], 3_600),
        (at, 'd') => (&text[..at], 86_400),
        _ => (&*text, 1),
    };
    number.parse::<i64>().ok().filter(|it| *it > 0)?.checked_mul(scale)
}

pub(crate) fn plural(count: usize, of: &str) -> String {
    format!("{count} {of}{}", if count == 1 { "" } else { "s" })
}

// Fields of any shape.

pub(crate) fn said(value: &Value) -> Option<&str> {
    value.as_str().filter(|it| !it.is_empty())
}

pub(crate) fn whole(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => {
            number.as_i64().or_else(|| number.as_f64().map(|number| number as i64))
        }
        Value::String(text) => text.parse().ok(),
        _ => None,
    }
}

pub(crate) fn count(value: &Value) -> i64 {
    whole(value).unwrap_or(0)
}

pub(crate) fn each(list: &Value) -> impl Iterator<Item = &Value> {
    list.as_array().into_iter().flatten().filter(|it| it.is_object())
}

pub(crate) fn time_of(value: &Value) -> Option<i64> {
    time::parse(value.as_str()?)
}

/// What an object's text goes through: the values of its own and its template's environment
/// that look secret are masked wherever they stand, but for names that the answer says
/// anyway; then what every answer loses.
pub(crate) struct Masker {
    environment: Vec<(String, String)>,
    names: Vec<String>,
}

impl Masker {
    pub fn of(object: &Value) -> Self {
        // A CronJob's is one deeper.
        let job = &object["spec"]["jobTemplate"]["spec"]["template"];
        let template = if job.is_object() { job } else { &object["spec"]["template"] };
        let mut environment = Vec::new();
        let mut names: Vec<String> = Vec::new();
        let id = &object["metadata"];
        names.extend([&id["name"], &id["namespace"]].into_iter().filter_map(said).map(Into::into));
        for spec in [&object["spec"], &template["spec"]] {
            names.extend(said(&spec["nodeName"]).map(Into::into));
            for key in ["initContainers", "containers", "ephemeralContainers"] {
                for container in each(&spec[key]) {
                    let set = each(&container["env"]).filter_map(|it| {
                        Some((it["name"].as_str()?.to_owned(), it["value"].as_str()?.to_owned()))
                    });
                    environment.extend(set);
                    if key != "ephemeralContainers" {
                        names.extend(said(&container["name"]).map(Into::into));
                        names.extend(said(&container["image"]).into_iter().flat_map(image));
                    }
                }
            }
        }
        Self { environment, names }
    }

    /// Of `object`, too.
    pub fn and(mut self, object: &Value) -> Self {
        let other = Self::of(object);
        self.environment.extend(other.environment);
        self.names.extend(other.names);
        self
    }

    pub fn mask(&self, text: &str) -> String {
        let keeping: Vec<_> = self.names.iter().map(|it| &**it).collect();
        scrubbed(&masking::names::scrub_env(text, &self.environment, &keeping))
    }
}

/// The repository of an image and its parts: a database's password is its image's name
/// often enough.
fn image(image: &str) -> Vec<String> {
    let repository = image.split('@').next().unwrap_or(image);
    let repository = match repository.rsplit_once(':') {
        Some((before, tag)) if !tag.contains('/') => before,
        _ => repository,
    };
    let parts = repository.split('/').filter(|it| !it.is_empty()).map(Into::into);
    std::iter::once(repository.to_owned()).chain(parts).collect()
}
