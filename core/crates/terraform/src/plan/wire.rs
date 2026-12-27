//! What is read of a plan, and all that is read of it. A new key is one to think
//! about: it may hold a value.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::value::RawValue;

use super::{
    Action, ActionInvocation, Check, Error, Import, OutputChange, Plan, PriorState, ResourceChange,
    Variable,
};
use crate::address;
use crate::hidden::Hidden;
use crate::json::{Json, Mark, Unreadable};
use crate::read::{Differences, Gathered, Reader, is_known_format};
use crate::state;
use crate::value::{Step, Value};

#[derive(Deserialize)]
struct WireResource<'a> {
    address: String,
    previous_address: Option<String>,
    module_address: Option<String>,
    mode: Option<String>,
    #[serde(rename = "type")]
    kind: String,
    name: String,
    #[serde(borrow)]
    index: Option<&'a RawValue>,
    provider_name: Option<String>,
    deposed: Option<String>,
    action_reason: Option<String>,
    #[serde(borrow)]
    change: WireChange<'a>,
}

/// Of a resource or an output. A mirror stands beside the value it is of.
#[derive(Deserialize)]
struct WireChange<'a> {
    actions: Vec<String>,
    #[serde(borrow)]
    before: Option<&'a RawValue>,
    #[serde(borrow)]
    after: Option<&'a RawValue>,
    #[serde(borrow)]
    after_unknown: Option<&'a RawValue>,
    #[serde(borrow)]
    before_sensitive: Option<&'a RawValue>,
    #[serde(borrow)]
    after_sensitive: Option<&'a RawValue>,
    replace_paths: Option<Vec<Vec<WireStep>>>,
    importing: Option<WireImport>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum WireStep {
    Place(usize),
    Name(String),
}

#[derive(Deserialize)]
struct WireImport {
    id: Option<String>,
    #[serde(default)]
    unknown: bool,
}

#[derive(Deserialize)]
struct WirePrior<'a> {
    terraform_version: Option<String>,
    #[serde(borrow)]
    values: Option<&'a RawValue>,
}

/// Never a default or a constant value of it: only what an expression reads.
#[derive(Deserialize, Default)]
struct WireConfiguration<'a> {
    #[serde(borrow)]
    root_module: Option<WireModule<'a>>,
}

#[derive(Deserialize)]
struct WireModule<'a> {
    #[serde(default)]
    variables: BTreeMap<String, WireVariable>,
    #[serde(borrow, default)]
    resources: Vec<WireBlock<'a>>,
    #[serde(borrow, default)]
    module_calls: BTreeMap<String, WireCall<'a>>,
    #[serde(borrow, default)]
    outputs: BTreeMap<String, WireOutput<'a>>,
}

#[derive(Deserialize)]
struct WireVariable {
    #[serde(default)]
    sensitive: bool,
    #[serde(default)]
    ephemeral: bool,
}

#[derive(Deserialize)]
struct WireBlock<'a> {
    address: String,
    #[serde(borrow, default)]
    expressions: BTreeMap<String, &'a RawValue>,
}

#[derive(Deserialize)]
struct WireCall<'a> {
    #[serde(borrow)]
    module: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct WireOutput<'a> {
    #[serde(borrow)]
    expression: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct WireValue<'a> {
    #[serde(borrow)]
    value: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct WireAction<'a> {
    address: String,
    #[serde(rename = "type")]
    kind: Option<String>,
    lifecycle_action_trigger: Option<WireTrigger>,
    #[serde(borrow)]
    config_values: Option<&'a RawValue>,
    #[serde(borrow)]
    config_sensitive: Option<&'a RawValue>,
    #[serde(borrow)]
    config_unknown: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct WireTrigger {
    action_trigger_event: Option<String>,
    triggering_resource_address: Option<String>,
}

#[derive(Deserialize)]
struct WireCheck {
    address: WireCheckAddress,
    status: String,
}

#[derive(Deserialize)]
struct WireCheckAddress {
    to_display: String,
}

const CHANGES: &str = "resource_changes";
const DRIFT: &str = "resource_drift";
const OUTPUTS: &str = "output_changes";
const VARIABLES: &str = "variables";
const PRIOR: &str = "prior_state";
const CONFIGURATION: &str = "configuration";
const ACTIONS: &str = "action_invocations";
const CHECKS: &str = "checks";

/// The parts that are known. The last ones aren't read: what they say is said by
/// others, or may hold a value.
const KNOWN: [&str; 18] = [
    "format_version",
    "terraform_version",
    "timestamp",
    "applyable",
    "complete",
    "errored",
    CHANGES,
    DRIFT,
    OUTPUTS,
    VARIABLES,
    PRIOR,
    CONFIGURATION,
    ACTIONS,
    CHECKS,
    "planned_values",
    "relevant_attributes",
    "deferred_changes",
    "deferred_action_invocations",
];

/// A plan's parts as they stand in the JSON, those that hold a value read once.
pub(super) struct Parts<'a> {
    all: BTreeMap<String, &'a RawValue>,
    changes: Vec<WireResource<'a>>,
    drift: Vec<WireResource<'a>>,
    outputs: BTreeMap<String, WireChange<'a>>,
    variables: BTreeMap<String, WireValue<'a>>,
    prior: Option<WirePrior<'a>>,
    actions: Vec<WireAction<'a>>,
    /// These two a plan can be shown without, if it says so.
    configuration: Result<WireConfiguration<'a>, Unreadable>,
    checks: Result<Vec<WireCheck>, Unreadable>,
}

impl<'a> Parts<'a> {
    pub(super) fn of(json: &'a [u8]) -> Result<Self, Error> {
        let all: BTreeMap<String, &RawValue> = serde_json::from_slice(json)?;
        is_known_format(all.get("format_version").copied())?;
        Ok(Self {
            changes: strict(&all, CHANGES)?,
            drift: strict(&all, DRIFT)?,
            outputs: strict(&all, OUTPUTS)?,
            variables: strict(&all, VARIABLES)?,
            prior: strict(&all, PRIOR)?,
            actions: strict(&all, ACTIONS)?,
            configuration: part(&all, CONFIGURATION),
            checks: part(&all, CHECKS),
            all,
        })
    }

    /// Every value that is marked sensitive in any of them.
    pub(super) fn hidden(&self) -> Result<Hidden, Error> {
        let mut found = Gathered::default();
        for (part, changes) in [(CHANGES, &self.changes), (DRIFT, &self.drift)] {
            for change in changes.iter().map(|resource| &resource.change) {
                change.gather(false, &mut found).map_err(|_| Error::Part(part))?;
            }
        }
        for change in self.outputs.values() {
            let is_sensitive = change.is_marked_whole();
            change.gather(is_sensitive, &mut found).map_err(|_| Error::Part(OUTPUTS))?;
        }
        for (name, variable) in &self.variables {
            // Where the configuration can't be read, any of them may be marked.
            let is_sensitive = self.configuration.as_ref().map_or(true, |configuration| {
                let root = configuration.root_module.as_ref();
                let variable = root.and_then(|root| root.variables.get(name));
                variable.is_some_and(|variable| variable.sensitive)
            });
            if is_sensitive {
                found.whole(variable.value).map_err(|_| Error::Part(VARIABLES))?;
            }
        }
        for action in &self.actions {
            let gathered = found.by_mirror(action.config_values, action.config_sensitive);
            gathered.map_err(|_| Error::Part(ACTIONS))?;
        }
        // What a data source read is in no change, and marked here.
        if let Some(values) = self.prior.as_ref().and_then(|prior| prior.values) {
            state::gather(values, &mut found).map_err(|_| Error::Part(PRIOR))?;
        }
        Ok(Hidden::new(found.0))
    }

    pub(super) fn plan(&self, reader: &Reader) -> Result<Plan, Error> {
        let word = |part: &str| self.all.get(part).and_then(|raw| String::deserialize(*raw).ok());
        let is_so = |part: &str| self.all.get(part).and_then(|raw| bool::deserialize(*raw).ok());
        let changes = |part, resources: &[WireResource]| {
            let read = resources.iter().map(|resource| resource.read(reader));
            read.collect::<Result<Vec<_>, _>>().map_err(|_| Error::Part(part))
        };
        let mut plan = Plan {
            terraform_version: word("terraform_version").map(|version| reader.text(&version)),
            timestamp: word("timestamp").map(|timestamp| reader.text(&timestamp)),
            is_applyable: is_so("applyable"),
            is_complete: is_so("complete").unwrap_or(true),
            has_errored: is_so("errored").unwrap_or(false),
            changes: changes(CHANGES, &self.changes)?,
            drift: changes(DRIFT, &self.drift)?,
            outputs: self
                .outputs
                .iter()
                .map(|(name, change)| change.output(name, reader))
                .collect::<Result<_, _>>()
                .map_err(|_| Error::Part(OUTPUTS))?,
            variables: Vec::new(),
            actions: self
                .actions
                .iter()
                .map(|action| action.read(reader))
                .collect::<Result<_, _>>()
                .map_err(|_| Error::Part(ACTIONS))?,
            checks: Vec::new(),
            prior_state: self.prior.as_ref().map(|prior| PriorState {
                terraform_version: prior.terraform_version.as_ref().map(|text| reader.text(text)),
            }),
            references: BTreeMap::new(),
            output_references: BTreeMap::new(),
            not_understood: self.not_understood(reader),
        };
        for check in self.checks.iter().flatten() {
            plan.checks.push(Check {
                address: reader.text(&check.address.to_display),
                status: reader.text(&check.status),
            });
        }
        let configuration = self.configuration.as_ref().ok();
        if let Some(root) = configuration.and_then(|all| all.root_module.as_ref()) {
            plan.variables.extend(root.variables.iter().map(|(name, variable)| Variable {
                name: reader.text(name),
                is_sensitive: variable.sensitive,
                is_ephemeral: variable.ephemeral,
            }));
            for (name, output) in &root.outputs {
                let read = output.expression.map(references).unwrap_or_default();
                if !read.is_empty() {
                    plan.output_references.insert(reader.text(name), reader.texts(&read));
                }
            }
            if root.references(None, reader, &mut plan.references).is_err() {
                plan.not_understood.push(CONFIGURATION.into());
            }
        }
        Ok(plan)
    }

    fn not_understood(&self, reader: &Reader) -> Vec<String> {
        let unknown = self.all.keys().filter(|part| !KNOWN.contains(&&***part));
        let mut parts = reader.texts(unknown);
        if self.configuration.is_err() {
            parts.push(CONFIGURATION.into());
        }
        if self.checks.is_err() {
            parts.push(CHECKS.into());
        }
        let words = |change: &WireChange| Action::of(&change.actions) == Action::Unknown;
        let mut changes = self.changes.iter().chain(&self.drift).map(|resource| &resource.change);
        if changes.any(words) || self.outputs.values().any(words) {
            parts.push("an action".into());
        }
        parts
    }
}

/// A part without which something that is destroyed could be missing, or a value
/// be shown that is marked there.
fn strict<'a, T: Deserialize<'a> + Default>(
    all: &BTreeMap<String, &'a RawValue>,
    name: &'static str,
) -> Result<T, Error> {
    part(all, name).map_err(|_| Error::Part(name))
}

fn part<'a, T: Deserialize<'a> + Default>(
    all: &BTreeMap<String, &'a RawValue>,
    name: &str,
) -> Result<T, Unreadable> {
    let Some(raw) = all.get(name) else { return Ok(T::default()) };
    Ok(Option::deserialize(*raw)?.unwrap_or_default())
}

impl<'a> WireChange<'a> {
    fn is_marked_whole(&self) -> bool {
        let mirrors = [self.before_sensitive, self.after_sensitive];
        mirrors.into_iter().flatten().any(|mirror| mirror.get() == "true")
    }

    fn gather(&self, is_whole: bool, found: &mut Gathered) -> Result<(), Unreadable> {
        for (value, mirror) in
            [(self.before, self.before_sensitive), (self.after, self.after_sensitive)]
        {
            match is_whole {
                true => found.whole(value)?,
                false => found.by_mirror(value, mirror)?,
            }
        }
        Ok(())
    }

    /// The two values under `name`, and what differs between them.
    fn values(&self, name: &str, reader: &Reader) -> Result<Values, Unreadable> {
        let (before, after) = (Json::of(self.before)?, Json::of(self.after)?);
        let mirrors = (Json::of(self.before_sensitive)?, Json::of(self.after_sensitive)?);
        let unknown = Json::of(self.after_unknown)?;
        let (hidden_before, hidden_after) =
            (Mark::of(&mirrors.0, &before), Mark::of(&mirrors.1, &after));
        let unknown = Mark::of(&unknown, &after);
        let mut differences = Differences::default();
        differences.between((&before, hidden_before), (&after, hidden_after), unknown);
        let shown = |value: &Json, sensitive: Mark, unknown: Mark| {
            let is_there = !value.is_null() || sensitive.is_whole() || unknown.is_whole();
            is_there.then(|| reader.value(value, sensitive, unknown, name))
        };
        Ok(Values {
            before: shown(&before, hidden_before, Mark::None),
            after: shown(&after, hidden_after, unknown),
            differences,
        })
    }

    fn output(&self, name: &str, reader: &Reader) -> Result<OutputChange, Unreadable> {
        let is_sensitive = self.is_marked_whole();
        let values = self.values(name, reader)?;
        Ok(OutputChange {
            name: reader.text(name),
            action: Action::of(&self.actions),
            is_sensitive,
            before: values.before.filter(|_| !is_sensitive),
            after: values.after.filter(|_| !is_sensitive),
        })
    }
}

struct Values {
    before: Option<Value>,
    after: Option<Value>,
    differences: Differences,
}

impl WireResource<'_> {
    fn read(&self, reader: &Reader) -> Result<ResourceChange, Unreadable> {
        let change = &self.change;
        let action = Action::of(&change.actions);
        let is_data = self.mode.as_deref() == Some("data");
        let import = change.importing.as_ref().map(|import| match &import.id {
            Some(id) => Import::Id(reader.text(id)),
            None if import.unknown => Import::Later,
            None => Import::Identity,
        });
        // Most of a plan is what stays as it is, with all its values.
        let values = match action {
            Action::None => {
                Values { before: None, after: None, differences: Differences::default() }
            }
            _ => change.values("", reader)?,
        };
        let replace_paths = change.replace_paths.iter().flatten().map(|path| {
            let steps: Vec<Step> = path.iter().map(WireStep::step).collect();
            reader.path(&steps)
        });
        let module = self.module_address.as_deref();
        let without_keys = module.map(address::without_keys);
        let block = [
            without_keys.as_deref(),
            is_data.then_some("data"),
            Some(&self.kind),
            Some(&self.name),
        ];
        let block: Vec<&str> = block.into_iter().flatten().collect();
        Ok(ResourceChange {
            address: reader.text(&self.address),
            block: reader.text(&block.join(".")),
            previous_address: self.previous_address.as_ref().map(|text| reader.text(text)),
            module: module.map(|text| reader.text(text)),
            is_data,
            kind: reader.text(&self.kind),
            name: reader.text(&self.name),
            index: reader.index(self.index),
            provider: self.provider_name.as_ref().map(|text| reader.text(text)).unwrap_or_default(),
            deposed: self.deposed.as_ref().map(|text| reader.text(text)),
            action,
            reason: self.action_reason.as_ref().map(|text| reader.text(text)),
            replace_paths: replace_paths.collect(),
            import,
            before: values.before,
            after: values.after,
            changed: values.differences.paths.iter().map(|path| reader.path(path)).collect(),
            more_changed: values.differences.are_more,
        })
    }
}

impl WireStep {
    fn step(&self) -> Step {
        match self {
            Self::Place(place) => Step::Place(*place),
            Self::Name(name) => Step::Name(name.clone()),
        }
    }
}

impl WireAction<'_> {
    fn read(&self, reader: &Reader) -> Result<ActionInvocation, Unreadable> {
        let (config, sensitive, unknown) = (
            Json::of(self.config_values)?,
            Json::of(self.config_sensitive)?,
            Json::of(self.config_unknown)?,
        );
        let marks = (Mark::of(&sensitive, &config), Mark::of(&unknown, &config));
        let trigger = self.lifecycle_action_trigger.as_ref().map(|trigger| {
            let of = trigger.triggering_resource_address.as_ref().map(|of| format!("of {of}"));
            let words: Vec<String> =
                trigger.action_trigger_event.iter().cloned().chain(of).collect();
            reader.text(&words.join(" "))
        });
        Ok(ActionInvocation {
            address: reader.text(&self.address),
            kind: self.kind.as_ref().map(|kind| reader.text(kind)).unwrap_or_default(),
            trigger,
            config: self
                .config_values
                .is_some()
                .then(|| reader.value(&config, marks.0, marks.1, "")),
        })
    }
}

impl WireModule<'_> {
    /// What every attribute in it and in the modules it calls reads.
    fn references(
        &self,
        module: Option<&str>,
        reader: &Reader,
        found: &mut BTreeMap<String, BTreeMap<String, Vec<String>>>,
    ) -> Result<(), Unreadable> {
        let inside = |address: &str| match module {
            Some(module) => format!("{module}.{address}"),
            None => address.to_owned(),
        };
        for block in &self.resources {
            let read = block.expressions.iter().filter_map(|(attribute, expression)| {
                let read = references(expression);
                (!read.is_empty()).then(|| (reader.text(attribute), reader.texts(&read)))
            });
            let read: BTreeMap<_, _> = read.collect();
            if !read.is_empty() {
                found.insert(reader.text(&inside(&block.address)), read);
            }
        }
        for (name, call) in &self.module_calls {
            let Some(called) = call.module else { continue };
            // A module in a module in a module: how deep is bounded by the name.
            let name = inside(&format!("module.{name}"));
            if name.matches("module.").count() > MOST_MODULES {
                return Err(Unreadable);
            }
            WireModule::deserialize(called)?.references(Some(&name), reader, found)?;
        }
        Ok(())
    }
}

/// How many modules are read one inside another.
const MOST_MODULES: usize = 32;

/// What an attribute reads, in the order it is written: an expression's own
/// references, or those of all in a nested block. A constant value is passed
/// over.
fn references(expression: &RawValue) -> Vec<String> {
    #[derive(Deserialize)]
    struct Expression {
        references: Option<Vec<String>>,
        constant_value: Option<IgnoredAny>,
    }
    fn gather(raw: &RawValue, left: usize, found: &mut Vec<String>) {
        let Some(left) = left.checked_sub(1) else { return };
        match raw.get().as_bytes().first() {
            Some(b'{') => match Expression::deserialize(raw) {
                Ok(Expression { references: Some(all), .. }) => found.extend(all),
                Ok(Expression { constant_value: Some(_), .. }) => {}
                _ => {
                    let block = BTreeMap::<String, &RawValue>::deserialize(raw).unwrap_or_default();
                    block.values().for_each(|inner| gather(inner, left, found));
                }
            },
            Some(b'[') => {
                let blocks = Vec::<&RawValue>::deserialize(raw).unwrap_or_default();
                blocks.iter().for_each(|inner| gather(inner, left, found));
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    gather(expression, 16, &mut found);
    let mut seen = BTreeSet::new();
    found.retain(|one| seen.insert(one.clone()));
    found
}
