//! What goes between those here who ask a server and whoever holds the
//! connection to it.
//!
//! Who asks (a [`Follow`](crate::follow::Follow), a
//! [`Cluster`](crate::cluster::Cluster)) has no connection, no clock and no
//! chance of its own. One loop drives each:
//!
//! 1. `next(now)` until it says nothing more: each [`Step`] is a request to
//!    send, or one to close.
//! 2. Sleep until `wakes()`, or until something is heard of a request.
//! 3. `heard(request, …, now)`, and from the top.
//!
//! What is heard of a request that was closed is passed over, so nobody has to
//! see to it that a connection says nothing after it was closed.

use std::time::Duration;

use crate::ask::Ask;

/// The time, as it is handed in.
#[derive(Clone, Copy, Debug)]
pub struct Now {
    /// Since some moment that stays the same: it never goes back, whatever is
    /// done to the clock. Waits are counted by it.
    pub since: Duration,
    /// Milliseconds since 1970, which ages are counted by.
    pub clock: i64,
}

/// One request of those who ask, by its number: no two of the same one are
/// alike.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Request(pub(crate) u64);

impl Request {
    /// The one to come after this: for one who asks and isn't of this crate.
    pub fn after(self) -> Self {
        Self(self.0 + 1)
    }
}

/// What whoever holds the connection is to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Send it. `streams`: its answer goes on for minutes, and is handed on as
    /// it comes.
    Ask { request: Request, ask: Ask, streams: bool },
    /// Nothing more is wanted of it: close its connection, if that isn't over
    /// by itself by then.
    Close(Request),
}

/// What is heard of a request.
#[derive(Clone, Copy, Debug)]
pub enum Heard<'a> {
    /// A whole answer: any to a request that doesn't stream, a refusal to one
    /// that does. Only a server's own: `kubectl proxy` answers for itself when it
    /// couldn't ask one, and [`Problem`](crate::problem::Problem) tells.
    Answer {
        code: u16,
        /// Its `Retry-After`, as it is written.
        retry_after: Option<&'a str>,
        body: &'a [u8],
    },
    /// The server took a request that streams: its answer begins.
    Began,
    /// Some of a stream, wherever it is cut.
    Bytes(&'a [u8]),
    /// The stream came to its end, as streams do.
    Ended,
    /// There is no answer, or no more of it, for the connection couldn't be
    /// made or broke. Why, in words: worth asking again, and it is.
    Broke(&'a str),
    /// Nothing can be asked before a person has done something, sign in say:
    /// why, in words. Each request would only run their program for it again,
    /// so nothing is asked until someone says so.
    Stopped(&'a str),
    /// The answer is longer than any that is taken, and would be again. Who asked for
    /// several objects at once may ask for fewer; for anybody else it is
    /// [`Stopped`](Self::Stopped).
    TooLong(&'a str),
}

/// Why something is tried again before its time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Occasion {
    /// A person asked for it: Try Again, Refresh.
    Press,
    /// The window came to the front.
    Front,
    /// The computer is in another network, or in one again.
    Network,
}

/// How long to wait before asking again. Each time longer, and never as long as
/// another: many watches that a server dropped at once would otherwise all come
/// back at once, and again.
#[derive(Clone, Debug)]
pub(crate) struct Chance(u64);

/// The first wait, at the longest.
const FIRST: Duration = Duration::from_millis(200);
/// The longest `Retry-After` that is heeded: a number too much would be a list
/// that never comes back.
const LONGEST_ASKED: Duration = Duration::from_secs(60);

impl Chance {
    pub(crate) fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// Between 0 and 1 (splitmix64: made to spread, not to be a secret).
    fn part(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1_u64 << 53) as f64
    }

    /// Between `least` and `most`.
    pub(crate) fn between(&mut self, least: Duration, most: Duration) -> Duration {
        least + most.saturating_sub(least).mul_f64(self.part())
    }

    /// A seed for somebody else's.
    pub(crate) fn seed(&mut self) -> u64 {
        self.part().to_bits()
    }

    /// The wait after the `tries`th failure in a row, `longest` at most; as
    /// long as the server asked for, if it did.
    pub(crate) fn wait(
        &mut self,
        tries: u32,
        longest: Duration,
        asked: Option<Duration>,
    ) -> Duration {
        let whole = FIRST.saturating_mul(1 << tries.saturating_sub(1).min(16)).min(longest);
        let ours = self.between(whole / 2, whole);
        let asked = asked.unwrap_or_default().min(LONGEST_ASKED);
        ours.max(self.between(asked, asked + asked / 4))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONGEST: Duration = Duration::from_secs(5);

    #[test]
    fn a_wait_grows_to_its_longest_and_is_never_the_same() {
        let mut chance = Chance::new(7);
        for tries in 0..100 {
            let whole = Duration::from_millis(100 << tries.clamp(1, 20)).min(LONGEST);
            let waits: Vec<_> = (0..200).map(|_| chance.wait(tries, LONGEST, None)).collect();
            assert!(waits.iter().all(|wait| (whole / 2..=whole).contains(wait)), "{tries}");
            let mut apart = waits.clone();
            apart.sort();
            apart.dedup();
            assert_eq!(apart.len(), waits.len(), "{tries}");
        }
    }

    #[test]
    fn a_server_that_says_how_long_is_heeded_but_not_for_ever() {
        let mut chance = Chance::new(7);
        for (asked, least, most) in
            [(0, 0.1, 0.2), (1, 1.0, 1.25), (20, 20.0, 25.0), (u64::MAX, 60.0, 75.0)]
        {
            for _ in 0..100 {
                let wait = chance.wait(1, LONGEST, Some(Duration::from_secs(asked)));
                assert!((least..=most).contains(&wait.as_secs_f64()), "{asked}: {wait:?}");
            }
        }
        // Not sooner than without: a server that says 0 again and again.
        assert!(chance.wait(9, LONGEST, Some(Duration::ZERO)) >= LONGEST / 2);
    }
}
