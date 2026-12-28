//! Why a request got no answer, in words as plain as the Swift app's.

use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// It couldn't connect: what was tried and why it failed.
    Unreachable(String),
    /// The machine is there, and nobody listens on that port.
    Refused(String),
    /// There is no such host, or its name can't be looked up now.
    NoHost(String),
    /// Given up before it was answered.
    Cancelled,
    /// No answer within the limit.
    TimedOut,
    /// The answer is longer than the limit: what was kept stops there.
    TooLarge { limit: usize },
    /// What came back isn't HTTP, or broke off: TLS refused, a reset.
    Broken(String),
    /// The server wouldn't switch protocols.
    NotUpgraded { status: u16 },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Unreachable(why) | Error::Refused(why) | Error::NoHost(why) => f.write_str(why),
            Error::Cancelled => f.write_str("cancelled"),
            Error::TimedOut => f.write_str("no answer in time"),
            Error::TooLarge { limit } => {
                write!(f, "the answer is longer than {} MB", limit / (1 << 20))
            }
            Error::Broken(why) => f.write_str(why),
            Error::NotUpgraded { status } => {
                write!(f, "the server answered {status} instead of switching protocols")
            }
        }
    }
}

impl std::error::Error for Error {}
