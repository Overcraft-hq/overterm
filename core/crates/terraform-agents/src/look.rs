//! What is there, and what is wrong with it: nothing is asked of any cloud.

use std::io::Read as _;

use overterm_bridge::{Call, ToolError};
use overterm_terraform::diagnostic::{Diagnostic, Severity};
use overterm_terraform::disk::Root;
use overterm_terraform::roots::Kind;
use overterm_terraform::said::{cut, escaped};
use overterm_terraform_run::Files;

use crate::Agents;
use crate::lines::difference;
use crate::places::{At, Here, name};

/// So many diagnostics are said.
const DIAGNOSTICS: usize = 50;

impl Agents {
    pub(crate) fn roots(&self, call: &Call) -> Result<String, ToolError> {
        let here = self.here(call)?;
        let folder = here.checkout.top().file_name().unwrap_or_default().to_string_lossy();
        let folder = escaped(&folder).into_owned();
        let main = self.worktrees(call, &here).into_iter().next();
        let mut lines: Vec<String> = Vec::new();
        for root in here.roots() {
            let Some(at) = self.at(&here, &root.path) else { continue };
            let beside = main.as_ref().and_then(|main| Some((main, main.root(&root.path)?)));
            lines.push(self.root_line(&here, &at, beside.as_ref()));
        }
        if lines.is_empty() {
            return Ok(format!("No Terraform roots in {folder}."));
        }
        lines.insert(0, format!("Terraform roots of {folder} ({}):", lines.len()));
        let of_kind = |kind| here.folders.iter().filter(move |folder| folder.kind == kind);
        let modules: Vec<String> = of_kind(Kind::Module)
            .map(|module| {
                let by = here.callers.get(&module.path).into_iter().flatten();
                let by: Vec<String> = by.map(|root| name(root)).collect();
                let by = if by.is_empty() { "none".to_owned() } else { by.join(", ") };
                format!("{} (called by {by})", name(&module.path))
            })
            .collect();
        if !modules.is_empty() {
            lines.push(format!("Modules: {}", modules.join("; ")));
        }
        let units: Vec<String> = of_kind(Kind::Unit).map(|unit| name(&unit.path)).collect();
        if !units.is_empty() {
            lines
                .push(format!("Terragrunt's units, which no tool here runs: {}", units.join(", ")));
        }
        if here.is_cut {
            lines.push("There are more files than were listed: a root may be missing here.".into());
        }
        lines.push(
            "Production roots are plan-only: the person plans and applies them. No tool here \
             applies, destroys or changes state."
                .into(),
        );
        Ok(lines.join("\n"))
    }

    fn root_line(
        &self,
        here: &Here,
        at: &At,
        beside: Option<&(&overterm_terraform::disk::Checkout, Root)>,
    ) -> String {
        let kind = at.root.backend().map(|backend| backend.kind);
        let class = match kind.as_deref() {
            _ if at.mark.is_not_known => {
                "COUNTS AS PRODUCTION (it can't be told whether the person has marked it)"
            }
            _ if at.mark.is_production => "PRODUCTION (the person has marked it)",
            Some("local") => "LOCAL (its state is a file here)",
            Some(_) => "REMOTE (its state is elsewhere)",
            None => "UNKNOWN (not all of its files could be read)",
        };
        let mut line =
            format!("{} — {class} · workspace {} · {}", at.name(), at.workspace(), at.backend());
        if at.root.lacks_init {
            line.push_str(" · needs init");
        } else if !at.root.unlocked.is_empty() {
            let unlocked = escaped(&at.root.unlocked.join(", ")).into_owned();
            line.push_str(&format!(" · needs init ({unlocked} not locked)"));
        }
        if let Some(tofu) = &at.root.tofu {
            line.push_str(&format!(" · OpenTofu's ({tofu})"));
        }
        if let Some((main, root)) = beside {
            let main = main.top().file_name().unwrap_or_default().to_string_lossy();
            let main = escaped(&main);
            if let Some(drift) = locks(&at.root, root, &main) {
                line.push_str(&format!(" · lock file: {drift}"));
            }
            if at.root.has_local_state == Some(false) && root.has_local_state == Some(true) {
                line.push_str(&format!(" · no state here (it is in {main})"));
            }
        }
        let calls = here.callers.iter().filter(|(_, by)| by.contains(&at.path));
        let calls: Vec<String> = calls.map(|(module, _)| name(module)).collect();
        if !calls.is_empty() {
            line.push_str(&format!(" · calls {}", calls.join(", ")));
        }
        line
    }

    pub(crate) fn format(&self, call: &Call) -> Result<String, ToolError> {
        /// Of the files that aren't formatted, and of one that is read.
        const FILES: usize = 20;
        const LARGEST: u64 = 1 << 20;
        let here = self.here(call)?;
        let path = here.named(call, "tf_fmt_check", true)?;
        let folder = name(&path);
        let terraform = self.terraform(call, &here, &path)?;
        let failed = |why| Ok(format!("{folder}: terraform fmt failed: {why}"));
        let files = match call.wait(terraform.unformatted(Files::OfTheFolder))? {
            Ok(files) => files,
            Err(why) => return failed(why.to_string()),
        };
        if files.is_empty() {
            return Ok(format!("{folder}: formatted — terraform fmt changes nothing."));
        }
        let mut out = format!("{folder}: not formatted. terraform fmt would change:\n");
        for file in files.iter().take(FILES) {
            let named = if path.is_empty() { file.clone() } else { format!("{path}/{file}") };
            let mut text = String::new();
            let read = here.checkout.open_file(&named).ok().map(|it| it.take(LARGEST));
            let is_read = read.is_some_and(|mut it| it.read_to_string(&mut text).is_ok());
            let shown = escaped(&named).into_owned();
            if !is_read {
                out.push_str(&format!("{shown} (it can't be shown)\n"));
                continue;
            }
            match call.wait(terraform.format(&text))? {
                Ok(formatted) => {
                    let difference = difference(&text, &formatted);
                    out.push_str(&format!("--- {shown}\n+++ {shown}\n{difference}"));
                }
                Err(why) => out.push_str(&format!("{shown}: {why}\n")),
            }
        }
        if files.len() > FILES {
            out.push_str(&format!("… and {} more files\n", files.len() - FILES));
        }
        Ok(out)
    }

    pub(crate) fn validate(&self, call: &Call) -> Result<String, ToolError> {
        let here = self.here(call)?;
        let at = self.root(call, &here, "tf_validate")?;
        at.is_terraforms()?;
        let at = self.after_init(call, &here, at)?;
        let folder = at.name();
        // First: it may take long to find, and nothing starts long after the look.
        let terraform = self.terraform(call, &here, &at.path)?;
        if let Some(why) = self.may_start(call, &here, &at)? {
            return Ok(format!(
                "{folder} needs init: {why}. Ask the person to run terraform init there — no tool \
                 runs it."
            ));
        }
        let validation = match call.wait(terraform.validate())? {
            Ok(validation) => validation,
            Err(why) => return Ok(format!("{folder}: validate failed: {why}")),
        };
        let all = &validation.diagnostics;
        if let Some(asks) = all.iter().find(|one| one.asks_for_init()) {
            return Ok(format!("{folder} needs init: {}. Ask the person.", escaped(&asks.summary)));
        }
        if all.is_empty() {
            let is_valid = validation.is_valid && validation.unread == 0;
            let said = if is_valid { "valid" } else { "not valid, and why can't be read" };
            return Ok(format!("{folder}: {said}."));
        }
        let errors = all.iter().filter(|one| one.severity == Severity::Error).count();
        let warnings = all.len() - errors;
        let mut lines = vec![format!("{folder}: {errors} error(s), {warnings} warning(s).")];
        lines.extend(all.iter().take(DIAGNOSTICS).map(diagnosed));
        if let more @ 1.. = all.len().saturating_sub(DIAGNOSTICS) + validation.unread {
            lines.push(format!("… and {more} more"));
        }
        Ok(lines.join("\n"))
    }
}

/// "error: Unsupported argument — main.tf:3:5", and its detail under it.
pub(crate) fn diagnosed(one: &Diagnostic) -> String {
    const LONGEST: usize = 600;
    let severity = if one.severity == Severity::Error { "error" } else { "warning" };
    let mut line = format!("{severity}: {}", escaped(&one.summary));
    if let Some(file) = &one.file {
        line.push_str(&format!(" — {}", escaped(file)));
        if let Some(start) = one.start {
            line.push_str(&format!(":{}:{}", start.line, start.column));
        }
    }
    if !one.detail.is_empty() {
        let detail = one.detail.split_whitespace().collect::<Vec<_>>().join(" ");
        line.push_str(&format!("\n  {}", cut(&escaped(&detail), LONGEST)));
    }
    line
}

/// "aws 5.80.0 here, 6.2.0 in main".
fn locks(here: &Root, there: &Root, main: &str) -> Option<String> {
    let there = there.locked.as_ref()?;
    let differs = here.locked.iter().flatten().filter_map(|one| {
        let other = there.iter().find(|other| other.provider == one.provider)?;
        let (ours, theirs) = (one.version.as_deref()?, other.version.as_deref()?);
        let kind = escaped(&one.provider.kind);
        (ours != theirs)
            .then(|| format!("{kind} {} here, {} in {main}", escaped(ours), escaped(theirs)))
    });
    let differs: Vec<String> = differs.collect();
    (!differs.is_empty()).then(|| differs.join("; "))
}
