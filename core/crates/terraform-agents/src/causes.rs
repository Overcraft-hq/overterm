//! Why a plan replaces or destroys something, down to the line that says so, and whether this
//! branch wrote that line. The files are read as they are now.

use std::collections::BTreeMap;

use overterm_bridge::Call;
use overterm_terraform::agent::ForAgent;
use overterm_terraform::cause::{Chains, ChangedLines};
use overterm_terraform::plan::Plan;
use overterm_terraform_run::session::PlanRun;

use crate::Agents;
use crate::places::Here;

impl Agents {
    /// By the address of what is replaced or destroyed.
    pub(crate) fn causes(
        &self,
        call: &Call,
        here: &Here,
        run: &PlanRun,
        plan: &ForAgent<Plan>,
    ) -> BTreeMap<String, String> {
        if !plan.changes.iter().any(|change| change.action.is_risky()) {
            return BTreeMap::new();
        }
        let root = &run.place().root;
        let sources = here.checkout.sources(root, run.files());
        let changed = self.changed(call, here, root).unwrap_or_default();
        Chains::of(plan, &sources, &changed).by_address(plan)
    }

    /// What this branch has written in the root's folder, whether it is committed or not.
    fn changed(&self, call: &Call, here: &Here, root: &str) -> Option<ChangedLines> {
        let base = self.base(call, here)?;
        let began = self.git(call, &here.checkout, &["merge-base", "HEAD", &base])?;
        let asked = ChangedLines::arguments(began.trim(), root);
        Some(ChangedLines::read(&self.git(call, &here.checkout, &asked)?))
    }
}
