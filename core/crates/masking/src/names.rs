//! Which names hold a secret, and their values masked (Swift's `Secrets`:
//! `isSecret`, `isSecretColumn`, `maskURL`, `scrub`): an env's, a column's,
//! an address's password. The same answers as Swift's
//! (`Tests/Answers/masking`).

use std::sync::LazyLock;

use regex::Regex;

use crate::MASK;

/// A name with one of these in it holds a secret.
pub const WORDS: [&str; 11] = [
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
/// Secret only as a whole word of the name (`_`, `-`, `.` or a camel-case
/// hump around it): `RABBITMQ_DEFAULT_PASS`, `MYSQL_PWD`, Helm's `rootPwd`,
/// never `BYPASS_CACHE` or `COMPASS_URL`.
pub const TOKEN_WORDS: [&str; 4] = ["PASS", "PWD", "PASSPHRASE", "PIN"];
/// Names that carry those words and are no secret: the shell's `PWD`.
pub const HARMLESS: [&str; 6] =
    ["KEYBOARD", "PUBLIC_KEY_PATH", "AUTH_ENABLED", "MONKEY", "PWD", "OLDPWD"];
/// Secret names none of the words find: `sshpass -e` reads `SSHPASS`.
pub const SECRET_NAMES: [&str; 1] = ["SSHPASS"];
/// Names that hold a password and nothing else though no word of theirs says so.
pub const PASSWORD_NAMES: [&str; 2] = ["SSHPASS", "REDISCLI_AUTH"];

/// Whether an env's name, a field's, a flag's says its value is secret.
pub fn is_secret(name: &str) -> bool {
    let upper = name.to_uppercase();
    if HARMLESS.contains(&upper.as_str()) {
        return false;
    }
    SECRET_NAMES.contains(&upper.as_str())
        || WORDS.iter().any(|word| upper.contains(word))
        || words(name).iter().any(|word| TOKEN_WORDS.contains(&word.as_str()))
}

const SECRET_COLUMN_WORDS: [&str; 13] = [
    "PASSWORD",
    "PASSWD",
    "PWD",
    "PASSPHRASE",
    "SECRET",
    "TOKEN",
    "SALT",
    "CREDENTIAL",
    "CREDENTIALS",
    "APIKEY",
    "DSN",
    "OTP",
    "TOTP",
];
const KEY_KINDS: [&str; 8] =
    ["API", "PRIVATE", "SECRET", "ACCESS", "SIGNING", "ENCRYPTION", "SESSION", "LICENSE"];
const ABOUT_SECRET: [&str; 25] = [
    "ID",
    "COUNT",
    "COUNTS",
    "AT",
    "ON",
    "TYPE",
    "KIND",
    "EXPIRES",
    "EXPIRY",
    "EXPIRATION",
    "LENGTH",
    "LEN",
    "CHANGED",
    "UPDATED",
    "CREATED",
    "SET",
    "REQUIRED",
    "ENABLED",
    "POLICY",
    "NAME",
    "PREFIX",
    "HINT",
    "LAST4",
    "USED",
    "LIMIT",
];

/// Whether a result's column holds what an agent mustn't read:
/// `password_hash`, `api_token`, `privateKey`, by its words, never a part
/// of one (`author`, `primary_key`). A column about one (`token_count`,
/// `api_key_id`) isn't one.
pub fn is_secret_column(name: &str) -> bool {
    let words = words(name);
    let has = |list: &[&str]| words.iter().any(|word| list.contains(&word.as_str()));
    if has(&ABOUT_SECRET) {
        return false;
    }
    has(&SECRET_COLUMN_WORDS) || (has(&["KEY"]) && has(&KEY_KINDS))
}

/// A name's words, uppercased: split at whatever isn't a letter or a digit,
/// and where an uppercase letter follows a lowercase one or a digit.
pub fn words(name: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut after_lower = false;
    let flush = |current: &mut String, words: &mut Vec<String>| {
        if !current.is_empty() {
            words.push(current.to_uppercase());
        }
        current.clear();
    };
    for c in name.chars() {
        if !(c.is_alphabetic() || c.is_numeric()) {
            flush(&mut current, &mut words);
            after_lower = false;
            continue;
        }
        if c.is_uppercase() && after_lower {
            flush(&mut current, &mut words);
        }
        current.push(c);
        after_lower = c.is_lowercase() || c.is_numeric();
    }
    flush(&mut current, &mut words);
    words
}

/// A value masked: always as long, so it says nothing of its length; empty stays empty.
pub fn mask(value: &str) -> String {
    if value.is_empty() { String::new() } else { MASK.to_owned() }
}

static URL_PASSWORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"://[^:/?#@\s]*:([^/?#@\s]+)@").expect("a pattern"));
static URL_PASSWORDS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(://[^:/?#@\s]*:)([^/?#@\s]+)(@)").expect("a pattern"));

/// `postgres://user:pass@host/db` with all but the password: the first
/// address's. A userinfo holds no `/`, `?` or `#`, so a port and a later `@`
/// are no password; Redis's `redis://:pass@host` has no user.
pub fn mask_url(value: &str) -> String {
    let Some(password) = URL_PASSWORD.captures(value).and_then(|it| it.get(1)) else {
        return value.to_owned();
    };
    format!("{}{MASK}{}", &value[..password.start()], &value[password.end()..])
}

/// Every address's password in `text`: a log line may name two databases.
pub fn mask_urls(text: &str) -> String {
    if !text.contains("://") {
        return text.to_owned();
    }
    URL_PASSWORDS.replace_all(text, format!("${{1}}{MASK}${{3}}").as_str()).into_owned()
}

/// An env's value as it may be shown: masked whole where its name is
/// secret, else its address's password.
pub fn masked(name: &str, value: &str) -> String {
    if is_secret(name) { mask(value) } else { mask_url(value) }
}

/// The secret values of an env, to take out of other text; but `besides`,
/// which the text says anyway (a dev stack's password is often its image's
/// name), and values shorter than four.
pub fn values<'a>(env: &'a [(String, String)], besides: &[&str]) -> Vec<&'a str> {
    env.iter()
        .filter(|(name, value)| {
            is_secret(name) && value.chars().count() >= 4 && !besides.contains(&value.as_str())
        })
        .map(|(_, value)| value.as_str())
        .collect()
}

/// `text` with each of `values` masked, the longest first.
pub fn redact(text: &str, values: &[&str]) -> String {
    let mut sorted: Vec<&str> = values.to_vec();
    sorted.sort_by_key(|value| std::cmp::Reverse(value.chars().count()));
    sorted
        .into_iter()
        .filter(|value| !value.is_empty())
        .fold(text.to_owned(), |text, value| text.replace(value, MASK))
}

/// What an agent may read of `text`: the env's secret values (but
/// `keeping`'s) and every address's password taken out.
pub fn scrub_env(text: &str, env: &[(String, String)], keeping: &[&str]) -> String {
    mask_urls(&redact(text, &values(env, keeping)))
}
