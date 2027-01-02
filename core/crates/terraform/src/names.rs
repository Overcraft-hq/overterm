//! The names whose values are secret though nobody marked them.
//!
//! Two lists: a person reviewing a change must see that `key_name`, `public_key`
//! or `kms_key_id` changes, so theirs is the narrow one. For an agent hiding too
//! much costs little.

/// Whether an attribute of this name is a secret, for whoever reads it.
pub fn is_secret(name: &str) -> bool {
    /// As a whole name, or at the end of a longer one: `ssh_private_key`.
    const ENDS: [&str; 16] = [
        "password",
        "passphrase",
        "secret",
        "token",
        "pem",
        "private_key",
        "secret_key",
        "access_key",
        "secret_access_key",
        "api_key",
        "client_secret",
        "sas_token",
        "auth_token",
        "connection_string",
        "master_password",
        "admin_password",
    ];
    let name = words(name).join("_").to_lowercase();
    ENDS.iter().any(|end| match name.strip_suffix(end) {
        // A certificate alone in a `pem` is no secret; what is before it says.
        Some("") => *end != "pem",
        Some(before) => before.ends_with('_'),
        None => false,
    })
}

/// Whether an agent is kept from an attribute of this name, and all in it.
pub fn is_secret_to_agents(name: &str) -> bool {
    /// Anywhere in the name.
    const PARTS: [&str; 11] = [
        "PASSWORD",
        "PASSWD",
        "SECRET",
        "TOKEN",
        "KEY",
        "CREDENTIAL",
        "PRIVATE",
        "AUTH",
        "SESSION",
        "SALT",
        "DSN",
    ];
    /// Only as a word of its own: never in `BYPASS_CACHE` or `COMPASS_URL`.
    const WORDS: [&str; 4] = ["PASS", "PWD", "PASSPHRASE", "PIN"];
    /// These have such a word and are none.
    const HARMLESS: [&str; 6] =
        ["KEYBOARD", "PUBLIC_KEY_PATH", "AUTH_ENABLED", "MONKEY", "PWD", "OLDPWD"];
    if is_secret(name) {
        return true;
    }
    let upper = name.to_uppercase();
    if HARMLESS.contains(&&*upper) {
        return false;
    }
    upper == "SSHPASS"
        || PARTS.iter().any(|part| upper.contains(part))
        || words(name).iter().any(|word| WORDS.contains(&&*word.to_uppercase()))
}

/// A name's words: parted by what is no letter and no digit, and where a small
/// letter or a digit is followed by a capital.
fn words(name: &str) -> Vec<&str> {
    let mut words = Vec::new();
    let (mut start, mut last) = (0, None::<char>);
    for (at, letter) in name.char_indices() {
        if !letter.is_alphanumeric() {
            words.push(&name[start..at]);
            start = at + letter.len_utf8();
        } else if letter.is_uppercase()
            && last.is_some_and(|last| last.is_lowercase() || last.is_numeric())
        {
            words.push(&name[start..at]);
            start = at;
        }
        last = Some(letter);
    }
    words.push(&name[start..]);
    words.retain(|word| !word.is_empty());
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_person_sees_what_only_sounds_like_one() {
        for secret in [
            "password",
            "client_secret",
            "db_password",
            "private_key",
            "tls_pem",
            "sas_token",
            "token",
            "secret_access_key",
            "datadog_api_key",
            "ssh_private_key",
            "administratorLoginPassword",
            "clientSecret",
            "api-key",
            "DB_PASSWORD",
            "tls_passphrase",
            "primary_connection_string",
        ] {
            assert!(is_secret(secret), "{secret}");
            assert!(is_secret_to_agents(secret), "{secret}");
        }
        for name in [
            "key",
            "key_name",
            "public_key",
            "kms_key_id",
            "ssh_keys",
            "session_name",
            "auth_mode",
            "token_ttl",
            "secret_name",
            "password_length",
            "password_wo_version",
            "pem",
            "bypassword",
            "",
        ] {
            assert!(!is_secret(name), "{name}");
        }
    }

    #[test]
    fn an_agent_is_kept_from_more() {
        for name in [
            "private_key_id",
            "session_key",
            "auth_header",
            "key_name",
            "rootPwd",
            "CERT_PIN",
            "sshpass",
            "RABBITMQ_DEFAULT_PASS",
            "password_salt",
        ] {
            assert!(is_secret_to_agents(name), "{name}");
        }
        for name in ["region", "BYPASS_CACHE", "compass_url", "PASSENGER_COUNT", "monkey", "pwd"] {
            assert!(!is_secret_to_agents(name), "{name}");
        }
    }
}
