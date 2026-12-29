//! A plan that a review asks for: somebody else's code, which a plan runs with the person's
//! credentials. So it is asked about each time, with all that it would run and get, its
//! modules' too. The yes is to that: all of it is read again after it. And what each plan is
//! a plan of, for whoever posts it: of which commit, and whether anything wasn't committed.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use overterm_git::status::{self, Kind};
use overterm_terraform::marked::Judged;
use overterm_terraform::review::{is_planned, is_same_commit, short};
use overterm_terraform::risks::Risk;
use overterm_terraform_run::session::Place;

use crate::known::Shared;
use crate::plan::Want;
use crate::reading::name;

#[derive(Clone, Debug)]
pub(crate) struct ForReview {
    /// `pull request #4`.
    pub of: String,
    /// The commit that is reviewed. `None` where it is what is there.
    pub commit: Option<String>,
    /// What the person has just said yes to.
    pub told: Option<Told>,
}

/// What they were shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Told {
    at: Option<Stamp>,
    workspace: String,
    is_production: bool,
    marks: Option<String>,
    risks: BTreeMap<String, BTreeSet<Risk>>,
}

/// What a checkout has in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Stamp {
    pub commit: String,
    /// The first file that a plan may be of and that isn't as it was committed.
    pub loose: Option<String>,
}

impl Stamp {
    /// `None` where git doesn't say all of it.
    pub fn now(shared: &Shared, top: &Path) -> Option<Self> {
        let commit = shared.git(top, &["rev-parse", "--verify", "--quiet", "HEAD"])?;
        let changed =
            shared.git(top, &["status", "--porcelain=v1", "-z", "--untracked-files=all"])?;
        // What git knows and is another may be in a template or a policy of any name.
        let is_loose = |kind: Kind, path: &str| kind != Kind::Untracked || is_planned(path);
        let changed = status::porcelain(&changed);
        let loose = changed.into_iter().find(|it| is_loose(it.kind, &it.path)).map(|it| it.path);
        Some(Self { commit: commit.trim().to_owned(), loose })
    }
}

/// What planning `want` would be a yes to. An error where the checkout isn't what is reviewed.
pub(crate) fn told(
    shared: &Shared,
    want: &Want,
    review: &ForReview,
    judged: &Judged,
    place: &Place,
) -> Result<Told, String> {
    let checkout = &want.overview.checkout;
    let at = Stamp::now(shared, checkout.top());
    if let Some(wanted) = &review.commit {
        let Some(at) = &at else {
            return Err("Git doesn’t say which code this checkout has: nothing is planned as the \
                        review’s."
                .to_owned());
        };
        if !is_same_commit(&at.commit, wanted) {
            return Err(format!(
                "The checkout is at {} by now, and {} at {}. Reload the review.",
                short(&at.commit),
                review.of,
                short(wanted)
            ));
        }
        if let Some(loose) = &at.loose {
            return Err(format!(
                "{} isn’t as it was committed, so a plan would be of something else than {}.",
                name(loose),
                review.of
            ));
        }
    }
    let risks = checkout.risks_by_place(&want.overview.folder(&want.path));
    Ok(Told {
        at,
        workspace: place.workspace.clone(),
        is_production: judged.mark().is_production,
        marks: judged.words(),
        risks: risks.ok_or_else(|| format!("{} can’t be read.", name(&want.path)))?,
    })
}

impl Told {
    /// Over the rest of its question.
    pub fn whose(&self, review: &ForReview) -> String {
        let at = review.commit.as_deref().map(|it| format!(" at {}", short(it)));
        format!(
            "It is the code of {}{}. Whoever wrote it, it runs as you.",
            review.of,
            at.unwrap_or_default()
        )
    }

    /// Each risk with the module that it is in.
    pub fn risks(&self) -> Vec<String> {
        let each = self.risks.iter().flat_map(|(module, risks)| {
            risks.iter().map(move |risk| match &**module {
                "" => format!("  {risk}"),
                module => format!("  In {}: {risk}", name(module)),
            })
        });
        let mut lines: Vec<String> = each.collect();
        if lines.is_empty() {
            lines.push("Nothing was found that it runs or gets beside its providers.".to_owned());
        }
        lines
    }
}
