//! A connection guessed from where a database runs — a container, a pod — and
//! not yet saved: what goes to the Database panel's form.

use crate::connection::Connection;

/// The id of a connection guessed and not yet saved: saving gives it one.
pub const UNSAVED_ID: &str = "00000000-0000-0000-0000-000000000000";

#[derive(Clone, Debug, PartialEq)]
pub struct Guess {
    pub connection: Connection,
    /// From the env, a container's or the Secrets a pod's names — goes to the form,
    /// then the keychain; never anywhere else.
    pub password: Option<String>,
    /// Said in the form: what the env keeps in a secret's file, left to type.
    pub note: Option<String>,
}
