//! What the person may do in a cluster, asked once and one namespace after another, by a way
//! of its own: these are POSTs, though they change nothing. Who holds a role is read as all
//! else is.

use futures::channel::mpsc::UnboundedSender;
use overterm_kube_rows::slots::For;
use overterm_kube_rows::status::Status;

use super::Ways;
use super::changes::Came;
use crate::access::{Holders, MOST_BINDINGS, Rules, asks_rules, asks_who, lists, who};
use crate::change::said;
use crate::{Context, Only};

/// The longest answer that is read.
const LONGEST: usize = 16 << 20;

/// What came of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tells {
    /// Whom the cluster takes the person for.
    Who(String),
    /// The namespace at this place, or why it isn't known.
    Rules(usize, Result<Rules, String>),
}

impl Ways {
    /// What the person may do in each of `namespaces`, told as it comes. One that is
    /// dropped asks no more.
    pub fn tells_access(
        &self,
        context: &Context,
        namespaces: Vec<String>,
        tells: UnboundedSender<Tells>,
    ) -> impl Future<Output = ()> + Send + 'static {
        let (ways, context) = (self.clone(), context.clone());
        async move {
            let all: Vec<_> = namespaces.iter().map(|it| asks_rules(it)).collect();
            let way = ways.alone(&context, Only::of(&asks_who(), &all)).await;
            let mut way = way.map_err(|problem| problem.said(&context.name));
            if let Ok(way) = &way
                && let Came::Success(body) =
                    ways.sends(way.as_ref(), &context, asks_who(), LONGEST).await
                && let Some(who) = who(&body)
            {
                let _ = tells.unbounded_send(Tells::Who(who));
            }
            for (at, request) in all.into_iter().enumerate() {
                let rules = match &way {
                    Err(why) => Err(why.clone()),
                    Ok(open) => match ways.sends(open.as_ref(), &context, request, LONGEST).await {
                        Came::Success(body) => {
                            Rules::read(&body).ok_or_else(|| "The answer has no rules.".into())
                        }
                        Came::Refused(status) => Err(said(&status) + "."),
                        // Who doesn't answer isn't asked ten times.
                        Came::NotSent(why) | Came::Lost(why) => {
                            way = Err(why.clone());
                            Err(why)
                        }
                    },
                };
                if tells.unbounded_send(Tells::Rules(at, rules)).is_err() {
                    return;
                }
            }
        }
    }

    /// Every role that a binding of the cluster or of `namespaces` names, those of all where
    /// there are none; and what of them couldn't be read.
    pub fn holders(
        &self,
        context: &Context,
        namespaces: &[String],
    ) -> impl Future<Output = (Holders, Vec<String>)> + Send + 'static {
        let (ways, context, lists) = (self.clone(), context.clone(), lists(namespaces));
        async move {
            let (mut all, mut notes) = (Holders::default(), Vec::new());
            for (ask, title, place) in lists {
                let answer = ways.get_at_most(LONGEST, &context, For::Asked, ask).await;
                let not = match answer {
                    Err(why) => why.said(&context.name),
                    Ok(it) if (200..300).contains(&it.code) => match all.take(title, &it.body) {
                        Some(false) => continue,
                        Some(true) => {
                            notes.push(format!(
                                "There are more than {MOST_BINDINGS} {title}s in {place}: only \
                                 the first are read."
                            ));
                            continue;
                        }
                        None => "the answer is no list".into(),
                    },
                    Ok(it) => {
                        said(&Status::of_answer(it.code, it.retry_after.as_deref(), &it.body))
                    }
                };
                let not = not.trim_end_matches('.');
                notes.push(format!("{title}s in {place} couldn't be read: {not}."));
            }
            (all, notes)
        }
    }
}
