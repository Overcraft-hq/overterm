//! The variables a database's image reads its user, password, database and
//! port from: `overterm-database`'s table, which a pod's spec is read by too.

pub use overterm_database::image_env::{EnvReader, ImageEnv};
