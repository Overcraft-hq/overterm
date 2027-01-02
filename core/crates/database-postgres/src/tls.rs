//! TLS as libpq's modes have it: Prefer and Require encrypt without checking
//! whose certificate it is; Verify Full checks it against the system's
//! certificates, or a private CA's bundle, and the host's name.

use std::sync::Arc;

use overterm_database::connection::SslMode;
use overterm_database_tls::{ClientConfig, Trust, client};

/// The client's TLS for `mode`; `None` for Disable.
pub fn config(mode: SslMode, ca_file: &str) -> Result<Option<Arc<ClientConfig>>, String> {
    let trust = match mode {
        SslMode::Disable => return Ok(None),
        SslMode::Prefer | SslMode::Require => Trust::Any { sni: true },
        SslMode::VerifyFull if ca_file.trim().is_empty() => Trust::System,
        SslMode::VerifyFull => Trust::Bundle(ca_file.trim().into()),
    };
    client(&trust).map(Some)
}
