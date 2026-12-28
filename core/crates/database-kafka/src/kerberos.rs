//! SASL GSSAPI — Kerberos — as Swift's `KafkaKerberos` signs in: the
//! ticket is the one `kinit` got on this computer (the default cache, or
//! the principal the connection names as its user); Overterm keeps no
//! password or keytab for it. The exchange is RFC 4752's: the context's
//! tokens until it is established, then the broker's wrapped offer of
//! security layers, answered "none" (Kafka offers no other).
//!
//! Through the system's GSS-API (`overterm-gssapi`): macOS's GSS.framework,
//! MIT krb5's or Heimdal's library on Linux. Windows has none — its
//! Kerberos is SSPI — and is told so when it signs in.
//!
//! GSS blocks while it asks the KDC for the broker's ticket: each step runs
//! on a blocking thread, never the runtime's own.

use overterm_database::result::DatabaseError;

/// The broker's service principal as GSS takes it: `kafka@broker-host`
/// (the connection's Kerberos service, `kafka` when empty).
pub fn service_name(service: &str, host: &str) -> String {
    let service = service.trim();
    let host = host.trim();
    let host = host.strip_prefix('[').and_then(|it| it.strip_suffix(']')).unwrap_or(host);
    format!("{}@{host}", if service.is_empty() { "kafka" } else { service })
}

/// The answer to the broker's offer (RFC 4752, 3.1): its four bytes
/// unwrapped, "no security layer" picked and no authorization identity.
pub fn layer_reply(offer: &[u8]) -> Result<Vec<u8>, DatabaseError> {
    if offer.len() != 4 {
        return Err(DatabaseError::failed(
            "Kerberos: the broker's security-layer offer isn't 4 bytes.",
        ));
    }
    if offer[0] & 1 == 0 {
        return Err(DatabaseError::failed(
            "Kerberos: the broker wants a security layer (integrity or privacy) Overterm doesn't speak — use TLS for that.",
        ));
    }
    Ok(vec![1, 0, 0, 0])
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub use sign_in::Kerberos;

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod sign_in {
    use overterm_database::result::DatabaseError;
    use overterm_gssapi::{Credential, Error, Initiator, Step};

    /// Where the person gets a ticket, in the words for this system.
    const HERE: &str = if cfg!(target_os = "macos") { "this Mac" } else { "this computer" };

    /// One sign-in's security context.
    pub struct Kerberos {
        initiator: Option<Initiator>,
        target: String,
    }

    impl Kerberos {
        /// A context to `service@host` with the default ticket, or
        /// `principal`'s when it isn't empty.
        pub async fn start(
            service: &str,
            host: &str,
            principal: &str,
        ) -> Result<Kerberos, DatabaseError> {
            let target = super::service_name(service, host);
            let who = principal.trim().to_string();
            let naming = target.clone();
            let initiator = blocking(move || {
                let credential = Credential::initiate((!who.is_empty()).then_some(who.as_str()))
                    .map_err(|error| words(&ticket_for(&who), &error, true))?;
                Initiator::new(&naming, credential)
                    .map_err(|error| words(&format!("the broker's name {naming}"), &error, false))
            })
            .await?;
            Ok(Kerberos { initiator: Some(initiator), target })
        }

        /// One step: the first with no input, then each with the broker's token.
        pub async fn step(&mut self, input: Option<Vec<u8>>) -> Result<Step, DatabaseError> {
            let doing = format!("a ticket for {}", self.target);
            self.with(move |it| {
                it.step(input.as_deref()).map_err(|error| words(&doing, &error, false))
            })
            .await
        }

        /// The broker's wrapped offer, answered: the reply to send, wrapped.
        pub async fn answer(&mut self, offer: Vec<u8>) -> Result<Vec<u8>, DatabaseError> {
            self.with(move |it| {
                let offer = it
                    .unwrap(&offer)
                    .map_err(|error| words("the broker's security-layer offer", &error, false))?;
                let reply = super::layer_reply(&offer)?;
                it.wrap(&reply)
                    .map_err(|error| words("the answer to the broker's offer", &error, false))
            })
            .await
        }

        async fn with<T: Send + 'static>(
            &mut self,
            work: impl FnOnce(&mut Initiator) -> Result<T, DatabaseError> + Send + 'static,
        ) -> Result<T, DatabaseError> {
            let Some(mut initiator) = self.initiator.take() else {
                return Err(DatabaseError::failed("Kerberos: no security context."));
            };
            let (initiator, said) = tokio::task::spawn_blocking(move || {
                let said = work(&mut initiator);
                (initiator, said)
            })
            .await
            .map_err(|_| DatabaseError::failed("Kerberos: the sign-in's thread ended."))?;
            self.initiator = Some(initiator);
            said
        }
    }

    async fn blocking<T: Send + 'static>(
        work: impl FnOnce() -> Result<T, DatabaseError> + Send + 'static,
    ) -> Result<T, DatabaseError> {
        tokio::task::spawn_blocking(work)
            .await
            .map_err(|_| DatabaseError::failed("Kerberos: the sign-in's thread ended."))?
    }

    fn ticket_for(principal: &str) -> String {
        if principal.is_empty() { "a ticket".into() } else { format!("a ticket for {principal}") }
    }

    /// GSS's failure in plain words; no ticket says to run kinit.
    fn words(doing: &str, error: &Error, no_ticket: bool) -> DatabaseError {
        if let Error::Missing(why) = error {
            return DatabaseError::failed(format!("Kerberos isn't available on {HERE}: {why}."));
        }
        let said = error.said();
        if no_ticket || error.no_credential() {
            let whose = doing
                .strip_prefix("a ticket for ")
                .map(|it| format!(" for {it}"))
                .unwrap_or_default();
            return DatabaseError::failed(format!(
                "Kerberos: no valid ticket{whose} on {HERE} — run kinit in a terminal, then connect again. ({said})"
            ));
        }
        DatabaseError::failed(if said.is_empty() {
            format!("Kerberos couldn't get {doing}.")
        } else {
            format!("Kerberos couldn't get {doing} — {said}")
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn failures_in_words() {
            let gone = Error::Failed {
                major: overterm_gssapi::NO_CRED,
                minor: 0,
                said: "No credentials".into(),
            };
            assert_eq!(
                words("a ticket for kafka@b1", &gone, false).to_string(),
                format!(
                    "Kerberos: no valid ticket for kafka@b1 on {HERE} — run kinit in a terminal, then connect again. (No credentials)"
                )
            );
            let other = Error::Failed {
                major: 13 << 16,
                minor: 5,
                said: "Server not found in Kerberos database".into(),
            };
            assert_eq!(
                words("a ticket for kafka@b1", &other, false).to_string(),
                "Kerberos couldn't get a ticket for kafka@b1 — Server not found in Kerberos database"
            );
            assert_eq!(
                words("a ticket", &other, true).to_string(),
                format!(
                    "Kerberos: no valid ticket on {HERE} — run kinit in a terminal, then connect again. (Server not found in Kerberos database)"
                )
            );
            assert!(
                words("a ticket", &Error::Missing("no library".into()), true)
                    .to_string()
                    .starts_with("Kerberos isn't available on ")
            );
        }
    }
}

/// Windows: no GSS-API to sign in with.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn unavailable() -> DatabaseError {
    DatabaseError::failed(
        "Kerberos (GSSAPI) isn't available on Windows in Overterm — sign in to this broker with SCRAM, PLAIN or OAUTHBEARER.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_brokers_principal() {
        assert_eq!(service_name("", "b1.example"), "kafka@b1.example");
        assert_eq!(service_name(" kfk ", " b1 "), "kfk@b1");
        assert_eq!(service_name("kafka", "[::1]"), "kafka@::1");
    }

    #[test]
    fn the_offer_is_answered_with_no_layer() {
        assert_eq!(layer_reply(&[7, 0, 0x10, 0]).unwrap(), [1, 0, 0, 0]);
        assert!(layer_reply(&[6, 0, 0, 0]).unwrap_err().to_string().contains("use TLS"));
        assert!(layer_reply(&[1, 0, 0]).unwrap_err().to_string().contains("isn't 4 bytes"));
    }
}
