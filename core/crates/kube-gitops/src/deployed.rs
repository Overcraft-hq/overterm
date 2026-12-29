//! Which commit of the checkout runs, as far as an image's tag names one, and where that is
//! beside what is checked out.
//!
//! It is of the code that an image was built from, and says nothing of the manifests: those
//! are [`reach`](crate::reach)'s. Nothing is fetched and no registry is asked, so an image
//! that names its commit only by a label isn't known to have one.
//!
//! [`answer`] blocks: it is for a thread of its own.

use crate::checkout::Checkout;
use crate::git::{Commit, Found, Ref};
use crate::image;
use crate::reach::{Followed, Run, Stands, found, held, one};

/// So many images are held against the checkout.
pub const MOST: usize = 50;

/// An image whose tag may be a commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tagged {
    workload: String,
    image: String,
    commit: Commit,
}

/// What the checkout says to them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Deployed {
    /// `deployed a77b0d1, 4 commits behind origin/main; this branch is 2 commits ahead`.
    pub words: String,
    /// `from the image's tag (cart: …/web:main-a77b0d1)`.
    pub source: Option<String>,
    /// What runs, where the checkout has something that isn't in it or the other way round.
    pub differs_from: Option<Commit>,
    /// Whether it is only as new as the checkout's last fetch.
    pub is_of_last_fetch: bool,
}

impl Tagged {
    pub fn of(workload: &str, image: &str) -> Option<Self> {
        let commit = image::named(image.trim())?;
        Some(Self { workload: workload.into(), image: image.trim().into(), commit })
    }

    /// Digits alone are likelier the number of a build: they count where the checkout has
    /// such a commit, and nothing is said of them where it hasn't.
    fn is_number(&self) -> bool {
        self.commit.to_string().bytes().all(|byte| byte.is_ascii_digit())
    }

    fn source(&self) -> Option<String> {
        Some(format!("from the image's tag ({}: {})", self.workload, image::short(&self.image)))
    }
}

/// The branch that the others come from: as a remote has it, or as it is here.
fn trunk(checkout: &Checkout, run: &Run) -> Option<Followed> {
    let of_remotes = checkout.remotes.iter().filter_map(|it| {
        let branch = it.default_branch.as_deref()?;
        Some((Ref::of_remote(&it.name, branch)?, format!("{}/{branch}", it.name)))
    });
    let own = ["main", "master"].into_iter();
    let own = own.filter_map(|it| Some((Ref::of(&format!("refs/heads/{it}"))?, it.into())));
    let mut places = of_remotes.chain(own);
    places.find_map(|(place, name)| Some(Followed { name, at: one(run(place.verify()))? }))
}

/// The first of them that the checkout has, else what is to be said of the others.
pub fn answer(images: &[Tagged], checkout: &Checkout, stands: &Stands, run: &Run) -> Deployed {
    let not = |words: String, source| Deployed {
        words,
        source,
        differs_from: None,
        is_of_last_fetch: false,
    };
    let mut first = None;
    for it in images.iter().take(MOST) {
        let missing = match found(run(it.commit.verify())) {
            Found::One(commit) => {
                let trunk = trunk(checkout, run);
                let held = held("deployed", &commit, trunk.as_ref(), stands, run);
                return Deployed {
                    words: held.words,
                    source: it.source(),
                    differs_from: held.differs.then_some(commit),
                    is_of_last_fetch: trunk.is_some(),
                };
            }
            Found::Several => {
                format!("{} names several commits here (ambiguous)", it.commit)
            }
            Found::None => format!("commit {} is not in this checkout", it.commit.short()),
        };
        if first.is_none() && !it.is_number() {
            first = Some(not(missing, it.source()));
        }
    }
    first.unwrap_or_else(|| not("no commit found in the images' tags".into(), None))
}
