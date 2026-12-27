//! A command's words with their passwords masked (Swift's
//! `Secrets.maskArguments`): the word after a secret flag (`--password`,
//! `--token`, redis-cli's `-a`, mongosh's `-p`), `--flag=value` and
//! `KEY=value` by their name, mysql's `-pvalue`, curl's `-u user:password`
//! past the colon, the passwords programs take in places of their own (a
//! registry login's `-p`, sshpass's, the LDAP tools' `-w`, Samba's
//! `user%password`, htpasswd's, openssl's `pass:`), and `//user:password@`
//! whatever the program. A shell script's words (`sh -c '…'`, `CMD-SHELL`,
//! `eval '…'`) the same, split as the shell splits them, put back in place
//! with their quotes. A `${VAR}` stays as written. The same answers as
//! Swift's (`Tests/Answers/masking/mask-arguments.jsonl`).

use std::sync::LazyLock;

use regex::Regex;

use crate::names::{PASSWORD_NAMES, is_secret, mask, words as name_words};

/// `words` with every password in them masked.
pub fn mask_arguments(words: &[String]) -> Vec<String> {
    mask_among(words, &[], 0)
}

const MONGO_CLIENTS: [&str; 2] = ["mongosh", "mongo"];
const MYSQL_CLIENTS: [&str; 8] = [
    "mysql",
    "mysqladmin",
    "mysqldump",
    "mysqlshow",
    "mysqlcheck",
    "mariadb",
    "mariadb-admin",
    "mariadb-dump",
];

enum Pending {
    /// `password`: the flag's name says a password or a token.
    Secret {
        password: bool,
    },
    Userinfo,
}

/// `outer`: the programs of the command a script's words are a word of,
/// whose flags they may be; `depth`: how many scripts the words are inside.
fn mask_among(words: &[String], outer: &[String], depth: usize) -> Vec<String> {
    let words = mask_program_passwords(words);
    let mut programs: Vec<String> = outer.to_vec();
    programs.extend(words.iter().map(|word| last_path_component(word)));
    let has = |name: &str| programs.iter().any(|program| program == name);
    let redis = has("redis-cli");
    let curl = has("curl");
    let mongo = MONGO_CLIENTS.iter().any(|it| has(it));
    let mysql = MYSQL_CLIENTS.iter().any(|it| has(it));
    let mut pending: Option<Pending> = None;
    let mut masked = Vec::with_capacity(words.len());
    for (index, word) in words.iter().enumerate() {
        // A word with a space taken as one value is masked whole; where its
        // value is kept (a path, a `${VAR}`), its words are read as a script's.
        let whole = |shown: String| {
            if shown == *word && has_blank(word) {
                mask_script(word, &programs, depth)
            } else {
                shown
            }
        };
        let script = || mask_script(word, &programs, depth);
        let shown = 'word: {
            // A flag after a flag: the first took no value.
            if let Some(wanted) = pending.take()
                && !word.starts_with("--")
            {
                break 'word match wanted {
                    Pending::Userinfo => whole(mask_userinfo(word)),
                    Pending::Secret { password: true } => whole(mask_password(word)),
                    Pending::Secret { password: false } => whole(mask_value(word)),
                };
            }
            pending = None;
            let spaced = has_blank(word);
            if word.starts_with('-') && word.chars().count() > 1 {
                let flag = word.trim_start_matches('-');
                let dashes = &word[..word.len() - flag.len()];
                if let Some((name, value)) = flag.split_once('=') {
                    if curl && name == "user" {
                        break 'word whole(format!("{dashes}{name}={}", mask_userinfo(value)));
                    }
                    if is_secret_flag(name) {
                        let value = if names_password(name) {
                            mask_password(value)
                        } else {
                            mask_value(value)
                        };
                        break 'word whole(format!("{dashes}{name}={value}"));
                    }
                    break 'word if spaced { script() } else { word.clone() };
                }
                let long = dashes.chars().count() > 1;
                if spaced {
                    // Glued, the rest of the word is the value, its spaces too.
                    if curl && !long && flag.starts_with('u') {
                        break 'word whole(format!("-u{}", mask_userinfo(&flag[1..])));
                    }
                    if mysql && !long && flag.starts_with('p') {
                        break 'word format!("-p{}", mask_password(&flag[1..]));
                    }
                    break 'word script();
                }
                if is_secret_flag(flag) {
                    pending = Some(Pending::Secret { password: names_password(flag) });
                } else if (redis && word == "-a") || (mongo && word == "-p") {
                    pending = Some(Pending::Secret { password: true });
                } else if curl && (word == "-u" || word == "--user") {
                    pending = Some(Pending::Userinfo);
                } else if curl && !long && flag.starts_with('u') {
                    break 'word format!("-u{}", mask_userinfo(&flag[1..]));
                } else if mysql && !long && flag.starts_with('p') && flag.chars().count() > 1 {
                    break 'word format!("-p{}", mask_password(&flag[1..]));
                }
                break 'word word.clone();
            }
            // In a script a value ends at its first space, as the shell reads it.
            if let Some((name, value)) = word.split_once('=')
                && !(spaced && is_script(index, &words, depth))
                && VARIABLE.is_match(name)
                && is_secret(name)
            {
                let password =
                    PASSWORD_NAMES.contains(&name.to_uppercase().as_str()) || names_password(name);
                let value = if password { mask_password(value) } else { mask_value(value) };
                break 'word whole(format!("{name}={value}"));
            }
            if spaced { script() } else { word.clone() }
        };
        masked.push(shown);
    }
    masked.iter().map(|word| mask_network_path(word)).collect()
}

static VARIABLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z_][A-Za-z0-9_]*$").expect("a pattern"));
static REFERENCE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\$(\{[A-Za-z_][A-Za-z0-9_]*\}|[A-Za-z_][A-Za-z0-9_]*)$").expect("a pattern")
});
static NETWORK_PATH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(^|=)(//[^/:@\s]*:)([^/@\s]+)(@)").expect("a pattern"));

/// `${VAR}` or `$VAR`, nothing else: a default (`${VAR:-pw}`) may be the secret itself.
pub fn is_reference(text: &str) -> bool {
    REFERENCE.is_match(text)
}

/// The shells whose `-c` takes a script.
const SCRIPT_SHELLS: [&str; 8] = ["sh", "bash", "zsh", "dash", "ksh", "mksh", "ash", "fish"];

/// Whether `words[index]` is where a shell reads a script: an argv's first
/// word, after `CMD-SHELL` or `eval`, or after a shell's options one of which
/// is `c` (`sh -c`, `bash -lc`, `zsh -c -l`), an option's value stepped over.
fn is_script(index: usize, words: &[String], depth: usize) -> bool {
    if index == 0 {
        return depth == 0;
    }
    if words[index - 1] == "CMD-SHELL" || words[index - 1] == "eval" {
        return true;
    }
    let mut before = index as isize - 1;
    let mut command = false;
    while before >= 0 {
        let at = before as usize;
        let option = if is_shell_option(&words[at]) {
            at
        } else if at > 0
            && takes_value(&words[at - 1])
            && !SCRIPT_SHELLS.contains(&last_path_component(&words[at]).as_str())
        {
            at - 1
        } else {
            break;
        };
        let word = &words[option];
        if word.starts_with('-') && !word.starts_with("--") && word[1..].contains('c') {
            command = true;
        }
        before = option as isize - 1;
    }
    command
        && before >= 0
        && SCRIPT_SHELLS.contains(&last_path_component(&words[before as usize]).as_str())
}

/// A shell's option: `-l`, `+x`, `--login`.
fn is_shell_option(word: &str) -> bool {
    word.chars().count() > 1 && (word.starts_with('-') || word.starts_with('+'))
}

/// A shell's option that takes the next word: `-o`, `+O`, a cluster ending
/// in one (`-euo pipefail`), bash's `--rcfile` and `--init-file`.
fn takes_value(word: &str) -> bool {
    if word == "--rcfile" || word == "--init-file" {
        return true;
    }
    is_shell_option(word)
        && !word.starts_with("--")
        && matches!(word.chars().last(), Some('o' | 'O'))
}

/// A flag's name that says a secret follows: the env's words, and a pass
/// (`--requirepass`, `--db-pass`).
pub fn is_secret_flag(name: &str) -> bool {
    let lower = name.to_lowercase();
    is_secret(&name.replace('-', "_")) || lower.ends_with("pass") || lower.contains("passphrase")
}

/// A secret's name that says its value is a password or a token itself, not
/// where one is kept (a FILE, PATH or DIR word): only a `${VAR}` of such a
/// value stays as written. A key's value may name a file: its path stays.
pub fn names_password(name: &str) -> bool {
    let words = name_words(name);
    let lower = name.to_lowercase();
    let has = |list: &[&str]| words.iter().any(|word| list.contains(&word.as_str()));
    if has(&["FILE", "PATH", "DIR"])
        || ["file", "path", "dir"].iter().any(|end| lower.ends_with(end))
    {
        return false;
    }
    let joined = words.concat();
    ["PASSWORD", "PASSWD", "PASSPHRASE", "APIKEY"].iter().any(|it| joined.contains(it))
        || has(&["PASS", "PWD", "TOKEN"])
        || lower.ends_with("pass")
        || lower.ends_with("token")
}

/// How many scripts deep a script is read (`zsh -c "… eval '…'"`).
const SCRIPT_DEPTH: usize = 8;

/// A shell script's words masked in place, its spacing kept: of a word that
/// changed, only what changed goes back, at the places it came from, inside
/// the word's own quotes, in one pass.
fn mask_script(script: &str, programs: &[String], depth: usize) -> String {
    // Quotes inside quotes past any real command's: masked whole.
    if depth >= SCRIPT_DEPTH {
        return mask(script);
    }
    let units: Vec<u16> = script.encode_utf16().collect();
    let words = shell_words(&units);
    let texts: Vec<String> = words.iter().map(|(text, _)| text.clone()).collect();
    let mut changed = Vec::new();
    for (index, word) in mask_among(&texts, programs, depth + 1).into_iter().enumerate() {
        if word != texts[index] {
            changed.push(edit(words[index].1, &word, &units));
        }
    }
    if changed.is_empty() {
        return script.to_owned();
    }
    let mut out: Vec<u16> = Vec::with_capacity(units.len());
    let mut cursor = 0;
    for ((start, end), text) in changed {
        out.extend_from_slice(&units[cursor..start]);
        out.extend(text.encode_utf16());
        cursor = end;
    }
    out.extend_from_slice(&units[cursor..]);
    String::from_utf16_lossy(&out)
}

fn has_blank(word: &str) -> bool {
    word.encode_utf16().any(is_blank)
}

fn is_blank(unit: u16) -> bool {
    unit == 0x20 || (0x09..=0x0D).contains(&unit)
}

/// A script's words as the shell splits them at blanks, each its text and
/// where it starts in the script's UTF-16.
fn shell_words(units: &[u16]) -> Vec<(String, usize)> {
    let mut words = Vec::new();
    let mut read = Read::default();
    let mut index = 0;
    while index < units.len() {
        if is_blank(units[index]) {
            index += 1;
            continue;
        }
        read.text.clear();
        let (end, quoted) = read.word(units, index, false);
        if quoted || !read.text.is_empty() {
            words.push((String::from_utf16_lossy(&read.text), index));
        }
        index = end;
    }
    words
}

/// Where a unit of a word's text came from: its place in the script,
/// whether a `\` came before it, and its quoted stretch (`None`: none).
#[derive(Clone, Copy)]
struct Origin {
    place: usize,
    escaped: bool,
    stretch: Option<usize>,
}

/// A quoted stretch of a word: where its quote opens (the `$` of `$'…'`),
/// where it closes (`None`: unclosed), and its units of the text.
#[derive(Clone)]
struct Stretch {
    open: usize,
    close: Option<usize>,
    units: std::ops::Range<usize>,
}

#[derive(Default)]
struct Read {
    text: Vec<u16>,
    origins: Vec<Origin>,
    stretches: Vec<Stretch>,
}

const SINGLE: u16 = 0x27;
const DOUBLE: u16 = 0x22;
const BACKSLASH: u16 = 0x5C;
const DOLLAR: u16 = 0x24;
const NEWLINE: u16 = 0x0A;

impl Read {
    /// The word from `start`: `'…'`, `"…"` (where `\` escapes `"`, `\`, `$`,
    /// `` ` `` and a newline), `$'…'` (where it escapes anything) and `\`
    /// elsewhere keep a blank in it and are taken off; unclosed, a quote runs
    /// to the end. Where it ends, and whether it had quotes.
    fn word(&mut self, units: &[u16], start: usize, keeping: bool) -> (usize, bool) {
        let mut quote: u16 = 0;
        let mut quoted = false;
        let mut index = start;
        let take = |read: &mut Read, quote: u16, at: usize, escaped: bool| {
            read.text.push(units[at]);
            if keeping {
                let stretch = if quote == 0 { None } else { read.stretches.len().checked_sub(1) };
                read.origins.push(Origin { place: at, escaped, stretch });
            }
        };
        let open = |read: &mut Read, place: usize| {
            if keeping {
                let at = read.text.len();
                read.stretches.push(Stretch { open: place, close: None, units: at..at });
            }
        };
        let close = |read: &mut Read, place: usize| {
            if keeping && let Some(last) = read.stretches.last_mut() {
                last.close = Some(place);
                last.units = last.units.start..read.text.len();
            }
        };
        while index < units.len() {
            let unit = units[index];
            let next = units.get(index + 1).copied();
            match quote {
                SINGLE => {
                    if unit == SINGLE {
                        close(self, index);
                        quote = 0;
                    } else {
                        take(self, quote, index, false);
                    }
                    index += 1;
                }
                DOUBLE => {
                    if unit == DOUBLE {
                        close(self, index);
                        quote = 0;
                        index += 1;
                    } else if unit == BACKSLASH
                        && next.is_some_and(|it| {
                            [DOUBLE, BACKSLASH, DOLLAR, 0x60, NEWLINE].contains(&it)
                        })
                    {
                        if next != Some(NEWLINE) {
                            take(self, quote, index + 1, true);
                        }
                        index += 2;
                    } else {
                        take(self, quote, index, false);
                        index += 1;
                    }
                }
                DOLLAR => {
                    if unit == SINGLE {
                        close(self, index);
                        quote = 0;
                        index += 1;
                    } else if unit == BACKSLASH && next.is_some() {
                        take(self, quote, index + 1, true);
                        index += 2;
                    } else {
                        take(self, quote, index, false);
                        index += 1;
                    }
                }
                _ => {
                    if is_blank(unit) {
                        return (index, quoted);
                    }
                    if unit == SINGLE || unit == DOUBLE {
                        open(self, index);
                        quote = unit;
                        quoted = true;
                        index += 1;
                    } else if unit == DOLLAR && (next == Some(SINGLE) || next == Some(DOUBLE)) {
                        // `$'…'`, ANSI-C's; `$"…"`, a translated "…".
                        open(self, index);
                        quote = if next == Some(SINGLE) { DOLLAR } else { DOUBLE };
                        quoted = true;
                        index += 2;
                    } else if unit == BACKSLASH && next.is_some() {
                        if next != Some(NEWLINE) {
                            take(self, quote, index + 1, true);
                        }
                        index += 2;
                    } else {
                        take(self, quote, index, false);
                        index += 1;
                    }
                }
            }
        }
        // Unclosed: its stretch runs to the end.
        if keeping
            && quote != 0
            && let Some(last) = self.stretches.last_mut()
        {
            last.units = last.units.start..self.text.len();
        }
        (index, quoted)
    }
}

/// What a word's masking puts back into its script: the part of its text that
/// changed, over the places it came from, the word's quotes kept around it. A
/// part whose ends lie in two stretches of quoting takes those whole, so no
/// quote is left open.
fn edit(start: usize, masked: &str, units: &[u16]) -> ((usize, usize), String) {
    let mut read = Read::default();
    let end = read.word(units, start, true).0;
    let (text, origins, stretches) = (&read.text, &read.origins, &read.stretches);
    let new: Vec<u16> = masked.encode_utf16().collect();
    let trail = |unit: u16| (0xDC00..=0xDFFF).contains(&unit);
    // What is alike at either end, never half a surrogate pair.
    let mut head = 0;
    while head < text.len() && head < new.len() && text[head] == new[head] {
        head += 1;
    }
    if head > 0 && head < text.len() && trail(text[head]) {
        head -= 1;
    }
    let mut tail = 0;
    while tail < text.len() - head
        && tail < new.len() - head
        && text[text.len() - 1 - tail] == new[new.len() - 1 - tail]
    {
        tail += 1;
    }
    if tail > 0 && trail(text[text.len() - tail]) {
        tail -= 1;
    }
    let mut from = head;
    let mut up_to = text.len() - tail;
    // Nothing of its text changed, only added to: the word whole.
    if from >= up_to {
        return ((start, end), masked.to_owned());
    }
    let (first, last) = (origins[from], origins[up_to - 1]);
    let mut place = if first.escaped { first.place - 1 } else { first.place };
    let mut after = last.place + 1;
    if first.stretch != last.stretch {
        if let Some(stretch) = first.stretch {
            place = stretches[stretch].open;
            from = stretches[stretch].units.start;
        }
        if let Some(stretch) = last.stretch {
            after = stretches[stretch].close.map_or(end, |close| close + 1);
            up_to = stretches[stretch].units.end;
        }
    }
    let replacement = String::from_utf16_lossy(&new[from..new.len() - (text.len() - up_to)]);
    ((place, after), replacement)
}

/// A flag's value: a `${VAR}` kept as written, a path too (`--key
/// /certs/key.pem` names a file) — not base64 a `/` starts.
fn mask_value(value: &str) -> String {
    let bare = value.trim_matches(['"', '\'']);
    if is_reference(bare) || is_path(bare) { value.to_owned() } else { mask(value) }
}

/// A value that names a file: a `/` first, and after it no base64 blob.
fn is_path(value: &str) -> bool {
    value.starts_with('/') && !is_whole_blob(&value[1..])
}

/// Whether `run` is a base64 blob whole: 32 characters or more of its
/// alphabet, `=` only at its end, a capital, a small letter and a digit.
fn is_whole_blob(run: &str) -> bool {
    let (mut upper, mut lower, mut digit, mut padding) = (false, false, false, 0);
    for c in run.chars() {
        match c {
            '=' => padding += 1,
            _ if padding > 0 => return false,
            'A'..='Z' => upper = true,
            'a'..='z' => lower = true,
            '0'..='9' => digit = true,
            '+' | '/' | '_' | '-' => {}
            _ => return false,
        }
    }
    padding <= 2 && run.chars().count() - padding >= 32 && upper && lower && digit
}

/// A value in a place that only ever holds a password: only a `${VAR}` kept
/// as written. No path: one generated password in 64 starts with `/`.
fn mask_password(value: &str) -> String {
    if is_reference(value.trim_matches(['"', '\''])) { value.to_owned() } else { mask(value) }
}

/// `user:password`: the user kept.
fn mask_userinfo(value: &str) -> String {
    match value.split_once(':') {
        Some((user, password)) => format!("{user}:{}", mask_password(password)),
        None => value.to_owned(),
    }
}

/// The last part of a path, as Swift's `lastPathComponent`: trailing slashes
/// passed over, `/` for nothing but slashes.
fn last_path_component(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return if path.is_empty() { String::new() } else { "/".to_owned() };
    }
    trimmed.rsplit('/').next().unwrap_or(trimmed).to_owned()
}

// Programs' own password flags.

/// Registry clients whose `login` takes the password as `-p`.
pub const REGISTRY_CLIENTS: [&str; 8] =
    ["docker", "podman", "nerdctl", "finch", "buildah", "skopeo", "oras", "cosign"];
/// The global flags that take a value — the registry clients', helm's,
/// crane's: before a subcommand, such a flag's value is no subcommand.
pub const GLOBAL_VALUED_FLAGS: &[&str] = &[
    "-c",
    "--context",
    "-H",
    "--host",
    "--config",
    "-l",
    "--log-level",
    "--tlscacert",
    "--tlscert",
    "--tlskey",
    "--cdi-spec-dir",
    "--cgroup-manager",
    "--conmon",
    "--connection",
    "--events-backend",
    "--hooks-dir",
    "--identity",
    "--imagestore",
    "--module",
    "--network-cmd-path",
    "--network-config-dir",
    "--out",
    "--root",
    "--runroot",
    "--runtime",
    "--runtime-flag",
    "--ssh",
    "--storage-driver",
    "--storage-opt",
    "--tmpdir",
    "--url",
    "--volumepath",
    "-a",
    "--address",
    "-n",
    "--namespace",
    "--snapshotter",
    "--cni-path",
    "--cni-netconfpath",
    "--data-root",
    "--host-gateway-ip",
    "--hosts-dir",
    "--bridge-ip",
    "--cdi-spec-dirs",
    "--global-dns",
    "--global-dns-opts",
    "--global-dns-search",
    "--userns-remap",
    "--cpu-profile",
    "--memory-profile",
    "--default-mounts-file",
    "--registries-conf",
    "--registries-conf-dir",
    "--short-name-alias-conf",
    "--userns-uid-map",
    "--userns-gid-map",
    "--cdi-config-dir",
    "--command-timeout",
    "--override-arch",
    "--override-os",
    "--override-variant",
    "--policy",
    "--registries.d",
    "--output-file",
    "-t",
    "--timeout",
    "--burst-limit",
    "--kube-apiserver",
    "--kube-as-group",
    "--kube-as-user",
    "--kube-ca-file",
    "--kube-context",
    "--kube-tls-server-name",
    "--kube-token",
    "--kubeconfig",
    "--qps",
    "--registry-config",
    "--repository-cache",
    "--repository-config",
    "--content-cache",
    "--platform",
];
/// `--creds user:password`, skopeo's `--src-creds` and `--dest-creds`.
pub const CREDENTIAL_FLAGS: [&str; 3] = ["--creds", "--src-creds", "--dest-creds"];
/// The OpenLDAP tools: `-w` is the bind password.
pub const LDAP_TOOLS: [&str; 10] = [
    "ldapsearch",
    "ldapmodify",
    "ldapadd",
    "ldapdelete",
    "ldapmodrdn",
    "ldappasswd",
    "ldapwhoami",
    "ldapcompare",
    "ldapexop",
    "ldapvc",
];
/// The LDAP tools' short options that take a value wherever they exist.
const LDAP_VALUED: [char; 20] = [
    'd', 'D', 'e', 'E', 'f', 'h', 'H', 'o', 'O', 'p', 'P', 'R', 'U', 'X', 'y', 'Y', 'b', 'l', 'T',
    'z',
];
/// Samba's clients: `-U user%password`.
pub const SAMBA_CLIENTS: [&str; 7] =
    ["smbclient", "rpcclient", "smbcacls", "smbcquotas", "smbget", "smbtree", "net"];
/// What ends a shell command: what follows is another, with its own flags.
pub const COMMAND_SEPARATORS: [&str; 11] =
    ["&&", "||", ";", "|", "&", "|&", ";;", "(", ")", "{", "}"];

fn is_password_program(program: &str) -> bool {
    REGISTRY_CLIENTS.contains(&program)
        || LDAP_TOOLS.contains(&program)
        || SAMBA_CLIENTS.contains(&program)
        || ["helm", "crane", "sshpass", "htpasswd", "openssl"].contains(&program)
}

/// The passwords programs take in flags and places that say nothing of a
/// password, each only within its own command: a port's `-p` elsewhere, or
/// the `ssh -p 2222` sshpass runs, stays.
pub fn mask_program_passwords(words: &[String]) -> Vec<String> {
    let programs: Vec<(usize, String)> = words
        .iter()
        .enumerate()
        .map(|(index, word)| (index, last_path_component(word)))
        .filter(|(_, program)| is_password_program(program))
        .collect();
    if programs.is_empty() {
        return words.to_vec();
    }
    let ends = command_ends(words);
    let mut out = words.to_vec();
    for (start, program) in programs {
        let arguments = start + 1..ends[start];
        let program = program.as_str();
        if REGISTRY_CLIENTS.contains(&program) {
            if program == "oras" {
                // oras's `-p` is `--password` in every subcommand.
                mask_password_flag(&mut out, words, arguments.clone());
            } else {
                mask_login_password(&mut out, words, arguments.clone(), &["login"]);
            }
            mask_credentials(&mut out, words, arguments);
        } else if program == "helm" {
            mask_login_password(&mut out, words, arguments, &["registry", "login"]);
        } else if program == "crane" {
            mask_login_password(&mut out, words, arguments, &["auth", "login"]);
        } else if program == "sshpass" {
            mask_short_options(&mut out, words, arguments, &['p'], &['f', 'd', 'P'], true);
        } else if LDAP_TOOLS.contains(&program) {
            let secret: &[char] = if program == "ldappasswd" { &['w', 'a', 's'] } else { &['w'] };
            let valued: Vec<char> =
                LDAP_VALUED.iter().copied().filter(|letter| !secret.contains(letter)).collect();
            mask_short_options(&mut out, words, arguments, secret, &valued, false);
        } else if SAMBA_CLIENTS.contains(&program) {
            mask_samba_user(&mut out, words, arguments);
        } else if program == "htpasswd" {
            mask_htpasswd(&mut out, words, arguments);
        } else if program == "openssl" {
            for index in arguments.start..arguments.end.saturating_sub(1).max(arguments.start) {
                if ["-passin", "-passout"].contains(&words[index].as_str())
                    && words[index + 1].starts_with("pass:")
                {
                    out[index + 1] = format!("pass:{}", mask_word(&words[index + 1][5..]));
                } else if words[index] == "-k" {
                    // `openssl enc -k`: the passphrase itself.
                    out[index + 1] = mask_word(&words[index + 1]);
                }
            }
        }
    }
    out
}

/// For each word, where a command it begins would end: at the next separator,
/// or after the next word a separator is glued to (`pw;`).
pub fn command_ends(words: &[String]) -> Vec<usize> {
    let mut ends = vec![words.len(); words.len()];
    let mut end = words.len();
    for index in (0..words.len()).rev() {
        ends[index] = end;
        let word = &words[index];
        if COMMAND_SEPARATORS.contains(&word.as_str()) {
            end = index;
        } else if word.chars().count() > 1 && word.ends_with([';', '&', '|']) {
            end = index + 1;
        }
    }
    ends
}

/// After `subcommand`, the command's first operands (global flags and their
/// values skipped), its `-p`.
fn mask_login_password(
    out: &mut [String],
    words: &[String],
    arguments: std::ops::Range<usize>,
    subcommand: &[&str],
) {
    let mut start = arguments.start;
    for name in subcommand {
        match first_operand(words, start..arguments.end) {
            Some(operand) if words[operand] == *name => start = operand + 1,
            _ => return,
        }
    }
    mask_password_flag(out, words, start..arguments.end);
}

/// The first operand in `arguments`: flags skipped, and after a global valued
/// flag its value too.
fn first_operand(words: &[String], arguments: std::ops::Range<usize>) -> Option<usize> {
    let mut index = arguments.start;
    while index < arguments.end {
        let word = &words[index];
        if word == "--" {
            return (index + 1 < arguments.end).then_some(index + 1);
        }
        if !word.starts_with('-') || word.chars().count() <= 1 {
            return Some(index);
        }
        index += if GLOBAL_VALUED_FLAGS.contains(&word.as_str()) { 2 } else { 1 };
    }
    None
}

/// `-p VALUE`, `-pVALUE` and `-p=VALUE`; a long flag after `-p` means it took none.
fn mask_password_flag(out: &mut [String], words: &[String], arguments: std::ops::Range<usize>) {
    let mut index = arguments.start;
    while index < arguments.end {
        let word = &words[index];
        if word == "-p" {
            if index + 1 < arguments.end && !words[index + 1].starts_with("--") {
                out[index + 1] = mask_word(&words[index + 1]);
                index += 1;
            }
        } else if word.starts_with("-p") && !word.starts_with("--") {
            let value = &word[2..];
            let equals = if value.starts_with('=') { "=" } else { "" };
            out[index] = format!("-p{equals}{}", mask_word(&value[equals.len()..]));
        }
        index += 1;
    }
}

/// `--creds user:password` and `--creds=user:password`: the user kept.
fn mask_credentials(out: &mut [String], words: &[String], arguments: std::ops::Range<usize>) {
    let masked = |value: &str| match value.split_once(':') {
        Some((user, password)) => format!("{user}:{}", mask_word(password)),
        None => value.to_owned(),
    };
    for index in arguments.clone() {
        let word = &words[index];
        if CREDENTIAL_FLAGS.contains(&word.as_str()) {
            if index + 1 < arguments.end {
                out[index + 1] = masked(&words[index + 1]);
            }
        } else if word.starts_with("--")
            && let Some((name, value)) = word.split_once('=')
            && CREDENTIAL_FLAGS.contains(&name)
        {
            out[index] = format!("{name}={}", masked(value));
        }
    }
}

/// A getopt program's short options: a secret one's value masked, glued or
/// the next word. `valued` take a value of their own; any other letter is a
/// switch. `operand_ends`: the first operand ends the options.
fn mask_short_options(
    out: &mut [String],
    words: &[String],
    arguments: std::ops::Range<usize>,
    secret: &[char],
    valued: &[char],
    operand_ends: bool,
) {
    let mut index = arguments.start;
    while index < arguments.end {
        let word = &words[index];
        if word == "--" {
            return;
        }
        if !word.starts_with('-') || word.starts_with("--") || word.chars().count() <= 1 {
            if operand_ends {
                return;
            }
            index += 1;
            continue;
        }
        let letters: Vec<char> = word.chars().skip(1).collect();
        let mut skips_next = false;
        for (position, letter) in letters.iter().enumerate() {
            let glued = position + 1 < letters.len();
            if secret.contains(letter) {
                if glued {
                    let shown: String = letters[..=position].iter().collect();
                    let rest: String = letters[position + 1..].iter().collect();
                    out[index] = format!("-{shown}{}", mask_word(&rest));
                } else if index + 1 < arguments.end {
                    out[index + 1] = mask_word(&words[index + 1]);
                    skips_next = true;
                }
                break;
            }
            if valued.contains(letter) {
                skips_next = !glued;
                break;
            }
        }
        index += if skips_next { 2 } else { 1 };
    }
}

/// `-U user%password`, glued, `--user` and `--user=`: the user kept.
fn mask_samba_user(out: &mut [String], words: &[String], arguments: std::ops::Range<usize>) {
    let masked = |value: &str| match value.split_once('%') {
        Some((user, password)) => format!("{user}%{}", mask_word(password)),
        None => value.to_owned(),
    };
    for index in arguments.clone() {
        let word = &words[index];
        if word == "-U" || word == "--user" {
            if index + 1 < arguments.end {
                out[index + 1] = masked(&words[index + 1]);
            }
        } else if let Some(value) = word.strip_prefix("--user=") {
            out[index] = format!("--user={}", masked(value));
        } else if let Some(value) = word.strip_prefix("-U") {
            out[index] = format!("-U{}", masked(value));
        }
    }
}

/// `htpasswd -b [file] user password`: the operand after the user (`-n` has no
/// file). The first operand, or `--`, ends the options; `-C` and `-r` take a value.
fn mask_htpasswd(out: &mut [String], words: &[String], arguments: std::ops::Range<usize>) {
    let (mut batch, mut display) = (false, false);
    let mut index = arguments.start;
    while index < arguments.end {
        let word = &words[index];
        if word == "--" {
            index += 1;
            break;
        }
        if !word.starts_with('-') || word.chars().count() <= 1 {
            break;
        }
        index += 1;
        let letters: Vec<char> = word.chars().skip(1).collect();
        for (position, letter) in letters.iter().enumerate() {
            match letter {
                'b' => batch = true,
                'n' => display = true,
                _ => {}
            }
            if *letter == 'C' || *letter == 'r' {
                if position == letters.len() - 1 {
                    index += 1;
                }
                break;
            }
        }
    }
    let password = index + if display { 1 } else { 2 };
    if batch && password < arguments.end {
        out[password] = mask_word(&words[password]);
    }
}

/// A password word masked, a separator glued to it kept: `pw;` is `••••••;`.
fn mask_word(word: &str) -> String {
    let separator: String = word.chars().rev().take_while(|c| ";&|".contains(*c)).collect();
    let count = separator.chars().count();
    if count == 0 || count >= word.chars().count() {
        return mask_password(word);
    }
    let kept = &word[..word.len() - separator.len()];
    format!("{}{}", mask_password(kept), separator.chars().rev().collect::<String>())
}

/// `//user:password@server/share`, SMB's form, at a word's start or a value's.
pub fn mask_network_path(word: &str) -> String {
    if !word.contains("//") {
        return word.to_owned();
    }
    NETWORK_PATH
        .replace_all(word, format!("${{1}}${{2}}{}${{4}}", crate::MASK).as_str())
        .into_owned()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    fn owned(words: &[&str]) -> Vec<String> {
        words.iter().map(|it| (*it).to_owned()).collect()
    }

    #[test]
    fn a_long_command_is_masked_in_one_pass() {
        let mut words = vec!["ld".to_owned()];
        words.extend((0..20_000).map(|n| format!("obj{n}.o")));
        words.extend(owned(&["docker", "login", "-p", "made-up-pw"]));
        let started = Instant::now();
        let masked = mask_arguments(&words);
        assert_eq!(masked.last().map(String::as_str), Some(crate::MASK));
        assert_eq!(masked.len(), words.len());
        assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
    }

    #[test]
    fn a_heredoc_of_thousands_of_lines_is_put_back_in_one_pass() {
        let lines: Vec<String> =
            (0..3_000).map(|n| format!("echo acme line {n} of five")).collect();
        let heredoc = format!(
            "cat > /tmp/acme.txt <<EOF\n{}\nEOF\nredis-cli -a Zq8vX2mN7pL4 ping",
            lines.join("\n")
        );
        let started = Instant::now();
        let masked = mask_arguments(&owned(&["/bin/zsh", "-c", "-l", &heredoc]));
        assert_eq!(masked[3], heredoc.replace("Zq8vX2mN7pL4", crate::MASK));
        assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
    }

    #[test]
    fn scripts_inside_scripts_are_masked_whole_past_a_depth() {
        let mut script = "PGPASSWORD=made-up-pw psql".to_owned();
        for _ in 0..10 {
            script = format!("eval '{}'", script.replace('\'', "'\\''"));
        }
        let masked = mask_arguments(&owned(&["sh", "-c", &script]));
        assert!(!masked[2].contains("made-up-pw"), "{}", masked[2]);
    }
}
