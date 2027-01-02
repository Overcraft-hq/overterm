//! `k8s_get`: a kind's rows, as `kubectl get` prints them.

use std::sync::Arc;

use overterm_bridge::{Call, ToolError};
use overterm_kube_rows::ask::Listing;
use overterm_kube_rows::discovery::{Served, Verb};
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::row::Row;
use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::selectors::Selectors;
use overterm_kube_rows::table::{Columns, Table};

use crate::Agents;
use crate::place::{Place, name, number, text};
use crate::reads::{Failed, is_secret, selectors, singular};
use crate::text::{cell, finished, has, scrubbed, table};

const USUAL: usize = 100;
const MOST: usize = 500;
/// So many namespaces are gone through for Secrets.
const NAMESPACES: usize = 100;

/// Rows of one namespace or of several, and whether there are more.
#[derive(Default)]
struct Rows {
    columns: Arc<Columns>,
    rows: Vec<Row>,
    has_more: bool,
    remaining: Option<i64>,
}

impl From<Table> for Rows {
    fn from(table: Table) -> Self {
        let Table { columns, rows, next, remaining, .. } = table;
        Self { columns, rows, has_more: next.is_some(), remaining }
    }
}

impl Agents {
    pub(crate) fn get(&self, call: &Call) -> Result<String, ToolError> {
        let place = self.place(call)?;
        let served = self.kind(call, &place, "k8s_get", None)?;
        let kind = &served.kind;
        if !served.verbs.has(Verb::List) {
            return Err(ToolError::refused(format!("{kind} can't be listed.")));
        }
        let named = text(call, "name").map(|it| name(it, "an object's")).transpose()?;
        let most = number(call, "limit", USUAL, (1, MOST));
        let scope = if kind.namespaced { place.scope.clone() } else { Scope::all() };
        let (labels, fields) = (text(call, "label_selector"), text(call, "field_selector"));
        let by_name = named.map(|it| format!("metadata.name={it}"));
        let all: Vec<_> = fields.into_iter().chain(by_name.as_deref()).collect();
        let all = (!all.is_empty()).then(|| all.join(","));
        let picks = selectors(labels, all.as_deref());

        let names: Vec<_> = scope.names().map(ToOwned::to_owned).collect();
        let rows = match &*names {
            [] if is_secret(kind) => self.secrets(call, &place, kind, &picks, most)?,
            [] => place.rows(call, &Listing::new(kind.clone(), None).of(picks), most)?.into(),
            [one] => {
                let listing = Listing::new(kind.clone(), Some(one)).of(picks);
                place.rows(call, &listing, most)?.into()
            }
            several => in_each(call, &place, several, kind, &picks, most)?,
        };
        let shown = Shown {
            kind: &served,
            is_across: kind.namespaced && names.len() != 1,
            is_wide: call.flag("wide"),
            filter: text(call, "filter"),
            picks: labels.into_iter().chain(fields).collect(),
            name: named,
        };
        let mut lines = vec![place.header_of(&scope, Some(kind)), shown.said(&rows)];
        if is_secret(kind) {
            lines.push(
                "A Secret's keys and values are never read for an agent; the user can Show one on \
                 the Kubernetes page."
                    .into(),
            );
        }
        Ok(finished(&lines.join("\n")))
    }

    /// Secrets of all namespaces, one after the other. A list across all of them carries
    /// each one's metadata, for that says where it is; and in a Secret's stands what was
    /// applied, with its values.
    fn secrets(
        &self,
        call: &Call,
        place: &Place,
        kind: &Kind,
        picks: &Selectors,
        most: usize,
    ) -> Result<Rows, ToolError> {
        let all = Listing::new(Kind::new("", "v1", "namespaces", false), None);
        let listed = match place.rows(call, &all, MOST) {
            Err(why) if why.is_forbidden() => {
                return Err(ToolError::arguments(format!(
                    "Secrets are listed for an agent one namespace at a time, and {} doesn't list \
                     its namespaces: name a “namespace”.",
                    place.context.name
                )));
            }
            listed => listed?,
        };
        let mut names: Vec<_> = listed.rows.iter().map(|it| it.name().to_owned()).collect();
        names.sort_unstable();
        let is_cut = names.len() > NAMESPACES || listed.next.is_some();
        names.truncate(NAMESPACES);
        let rows = in_each(call, place, &names, kind, picks, most)?;
        Ok(Rows { has_more: rows.has_more || is_cut, ..rows })
    }
}

/// The rows of `names`, one namespace after the other, until there are `most`. One that
/// refuses is left out: the others' are there still.
fn in_each(
    call: &Call,
    place: &Place,
    names: &[String],
    kind: &Kind,
    picks: &Selectors,
    most: usize,
) -> Result<Rows, ToolError> {
    let mut all = Rows::default();
    for namespace in names {
        if all.rows.len() >= most {
            all.has_more = true;
            break;
        }
        let listing = Listing::new(kind.clone(), Some(namespace)).of(picks.clone());
        let table = match place.rows(call, &listing, most - all.rows.len()) {
            Err(why) if why.is_forbidden() => continue,
            table => table?,
        };
        if all.columns.is_empty() {
            all.columns = table.columns;
        }
        all.rows.extend(table.rows);
        all.has_more |= table.next.is_some();
    }
    Ok(all)
}

struct Shown<'a> {
    kind: &'a Served,
    /// Of more than one namespace: a row says which.
    is_across: bool,
    is_wide: bool,
    filter: Option<&'a str>,
    picks: Vec<&'a str>,
    name: Option<&'a str>,
}

impl Shown<'_> {
    fn said(&self, of: &Rows) -> String {
        let columns = of.columns.iter().enumerate();
        let columns: Vec<_> = columns.filter(|it| self.is_wide || it.1.priority == 0).collect();
        let mut heads: Vec<_> = columns.iter().map(|it| it.1.name.to_uppercase()).collect();
        if self.is_across {
            heads.insert(0, "NAMESPACE".into());
        }
        // Masked before the filter looks at them.
        let row = |row: &Row| {
            let namespace = self.is_across.then(|| row.namespace().unwrap_or(""));
            let cells = columns.iter().map(|(at, _)| row.cell(*at).text);
            namespace.into_iter().chain(cells).map(|it| cell(&scrubbed(it))).collect()
        };
        let mut rows: Vec<Vec<String>> = of.rows.iter().map(row).collect();
        if let Some(filter) = self.filter {
            rows.retain(|it| has(&it.join(" "), filter));
        }
        if rows.is_empty() {
            return self.nothing();
        }
        let mut said = table(&heads, &rows);
        if of.has_more {
            let more = of.remaining.map_or("More".into(), |it| format!("{it} more"));
            said = format!(
                "{said}\n… {more} not listed: narrow it (label_selector, field_selector, a \
                 namespace) or raise limit."
            );
        }
        said
    }

    fn nothing(&self) -> String {
        let mut said = match self.name {
            Some(name) => format!("No {} “{name}”", singular(self.kind)),
            None => format!("No {}", self.kind.kind.resource),
        };
        if !self.picks.is_empty() {
            said = format!("{said} matching {}", self.picks.join(", "));
        }
        if let Some(filter) = self.filter {
            said = format!("{said} with “{filter}”");
        }
        said + "."
    }
}

impl Place {
    /// The one row of an object, for one that isn't asked for itself.
    pub(crate) fn row(
        &self,
        call: &Call,
        kind: &Kind,
        namespace: &str,
        name: &str,
    ) -> Result<Option<(Arc<Columns>, Row)>, Failed> {
        let field = format!("metadata.name={name}");
        let picks = selectors(None, Some(&field));
        let listing = Listing::new(kind.clone(), Some(namespace)).of(picks);
        let table = self.rows(call, &listing, 1)?;
        Ok(table.rows.into_iter().next().map(|row| (table.columns, row)))
    }
}
