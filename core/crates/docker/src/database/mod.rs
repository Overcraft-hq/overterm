//! A database container as the Database panel and a terminal tab meet it: its
//! own client run inside it ([`client`]), the variables its image reads
//! ([`image_env`]), the connection guessed from it ([`guess`]) or why there is
//! none ([`refusal`]), the container a saved connection came from, found
//! again ([`origin`]) and its address asked of the engine now ([`address`]),
//! and the database containers the panel's Found Here lists ([`discovery`]).
//! Pure but [`address`]: the engine is asked elsewhere.

pub mod address;
pub mod client;
pub mod discovery;
pub mod guess;
pub mod image_env;
pub mod origin;
pub mod refusal;

/// A list as `ListFormatter` says it in English: `a`, `a and b`, `a, b, and c`.
fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [one, two] => format!("{one} and {two}"),
        [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
    }
}
