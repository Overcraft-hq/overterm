//! The Prometheus of a cluster, asked through the cluster's own API server.
//!
//! Only where a person turned it on. Then:
//!
//! 1. [`service`] is where it is: named by the person, or looked for where the usual ways of
//!    installing it put it ([`find`]).
//! 2. [`profile`] is what it holds, asked once an hour: which metrics, scraped how often and
//!    by whom, how far back. Every query is made for that ([`query`]), for no two are set up
//!    alike and one that is scraped twice would say everything twice. A [`page`] asks for one
//!    object's numbers, the [`overview`] for a cluster's, and [`saved`] is what a person wrote.
//! 3. [`cost`] is what a query would read, before it is sent. One that a server couldn't
//!    answer in time isn't sent, and it is said what to pick instead.
//! 4. [`span`] is the time that is asked for, and how far apart the points are.
//! 5. [`turns`] sends them: four at a time, those that somebody looks at first, an agent's
//!    after those. It speaks with whoever holds the connection in the words of
//!    [`wire`](overterm_kube_rows::wire).
//! 6. [`answer`] reads what comes back, and [`kept`] keeps it, so that only the last few
//!    points are asked for again.
//!
//! [`sizing`] is what is asked once: seven days, for what a container should ask for.
//!
//! [`reads`] is all of this together: what is shown goes in, and what was read comes out.
//!
//! Every name in a query is written so that it can only be that name. What comes back may be
//! wrong or endless: nothing here panics over it, and each thing kept has an end.

pub mod answer;
pub mod cost;
pub mod find;
pub mod kept;
pub mod overview;
pub mod page;
pub mod profile;
pub mod query;
pub mod reads;
pub mod saved;
pub mod service;
pub mod shares;
pub mod sizing;
pub mod span;
pub mod turns;
