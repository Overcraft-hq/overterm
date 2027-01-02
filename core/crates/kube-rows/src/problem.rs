//! Why there is no way to a cluster, from what `kubectl proxy` and the program
//! that signs a person in print.
//!
//! What a server refuses the proxy hands on as it is, a `Status` in JSON. What
//! went wrong before there was a server to ask it says itself, as a 500 in plain
//! text. [`Problem::of_answer`] tells the two apart, and what only a person can
//! put right from what ends by itself: with an expired sign-in each request
//! would run their program again, for seconds, and may open a browser each time.
//!
//! None of that text is ever in what is said here. A program that failed to sign
//! in prints what it likes, the server's answer with its token too, and masking
//! finds no password that stands in a sentence. So what is known in the text is
//! said in words of ours ([`Why`]), the rest is left out, and
//! [`Problem::command`] has a terminal say all of it.

use std::fmt;

use overterm_command_line::quote::quoted;
use overterm_masking as masking;

use crate::wire::{Heard, Occasion};

/// How a context signs in, as its `users` entry says it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum SignIn {
    /// With what is in the kubeconfig, a certificate say: nothing is run.
    #[default]
    Itself,
    /// kubelogin, in a browser.
    Browser,
    /// `aws eks get-token`.
    Aws { profile: Option<String> },
    /// Another program, by its name.
    Program(String),
}

/// What came back of a request that was sent through `kubectl proxy`.
#[derive(Clone, Copy, Debug)]
pub struct Answer<'a> {
    pub code: u16,
    /// Its `Content-Type`, as it is written.
    pub content_type: Option<&'a str>,
    /// Its body, or the start of it.
    pub body: &'a [u8],
    /// The last lines that `kubectl` and what it ran printed: a program that
    /// signs in says there why it couldn't.
    pub printed: &'a str,
}

/// Why there is no way to a cluster.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// The AWS session is over.
    AwsSignIn {
        profile: Option<String>,
    },
    /// Nobody finished the sign-in in the browser.
    SignInTimedOut,
    /// The sign-in in the browser failed.
    SignInFailed(Option<Why>),
    /// The program that signs in isn't there; what its kubeconfig says to do.
    NotInstalled {
        program: String,
        hint: Option<String>,
    },
    /// The program wants a terminal (`interactiveMode: Always`), and a proxy has
    /// none.
    NeedsTerminal,
    /// Somebody signs in at a terminal just now.
    SigningIn,
    /// The program gave no credentials.
    NoCredentials(Option<Why>),
    /// The program gave some, and the cluster took them not.
    Refused {
        program: String,
    },
    /// This context signs in in a browser, nobody has yet, and who asks is
    /// nobody a browser may be opened for.
    NobodySignedIn,
    /// The cluster wasn't reached.
    Unreachable,
    /// The cluster was reached, or something on the way, and then it went wrong.
    Broken(Option<Why>),
    NoKubectl,
    NoKubeconfig,
    /// `kubectl proxy` didn't start.
    NotStarted(Option<Why>),
    /// Other users of the computer could have asked by the connection as well, for
    /// the folder it is in is open to them.
    OpenToOthers {
        folder: String,
    },
    /// The folder's own path is too long for a socket in it.
    PathTooLong {
        folder: String,
        /// How many bytes this system lets a socket's path have.
        most: usize,
    },
    /// The way was closed while somebody waited for it to open.
    Closed,
    /// As many ways are open at once as may be, and none of them can be closed for this
    /// one. A cluster has a second one while its Prometheus is read.
    AllInUse {
        most: usize,
    },
}

/// What a program was found to have said, in words of ours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    TookTooLong,
    Expired,
    TakenBack,
    Denied,
    NotKnown,
    NobodySignedIn,
    NoCredentials,
    NoProfile,
    NoName,
    NotReached,
    NotAllowed,
    CertificateOutOfDate,
    CertificateOfAnother,
    CertificateOfNobody,
    NoTls,
    NotTls,
    Broke,
    NoContext,
    /// It ended with this code. A longer number is no code, and isn't said.
    Exit(u8),
}

/// What is looked for, in small letters. The first that is found counts, so what
/// says more stands before what says less.
const KNOWN: &[(&str, Why)] = &[
    // OAuth's own words (RFC 6749, 5.2 and 4.1.2.1).
    ("invalid_grant", Why::TakenBack),
    ("access_denied", Why::Denied),
    ("invalid_client", Why::NotKnown),
    ("unauthorized_client", Why::NotKnown),
    // Go's, of a certificate.
    ("certificate has expired or is not yet valid", Why::CertificateOutOfDate),
    ("certificate is not valid for", Why::CertificateOfAnother),
    ("certificate is valid for", Why::CertificateOfAnother),
    ("not valid for any names", Why::CertificateOfAnother),
    ("doesn't contain any ip sans", Why::CertificateOfAnother),
    ("signed by unknown authority", Why::CertificateOfNobody),
    ("certificate is not trusted", Why::CertificateOfNobody),
    ("self-signed certificate", Why::CertificateOfNobody),
    ("certificate verify failed", Why::CertificateOfNobody),
    ("gave http response to https client", Why::NotTls),
    // Go's, of a way.
    ("no such host", Why::NoName),
    ("could not resolve host", Why::NoName),
    ("connection refused", Why::NotReached),
    ("network is unreachable", Why::NotReached),
    ("no route to host", Why::NotReached),
    ("could not connect to the endpoint", Why::NotReached),
    // The same on Windows, which Go has in English where the system does, and else only
    // its own name for the call.
    ("actively refused", Why::NotReached),
    ("unreachable host", Why::NotReached),
    ("unreachable network", Why::NotReached),
    ("did not properly respond", Why::TookTooLong),
    ("connectex:", Why::NotReached),
    ("deadline exceeded", Why::TookTooLong),
    ("timed out", Why::TookTooLong),
    ("timeout", Why::TookTooLong),
    // What the clouds' programs say.
    ("token has expired", Why::Expired),
    ("token is expired", Why::Expired),
    ("session has expired", Why::Expired),
    ("session is expired", Why::Expired),
    ("session associated with this profile has expired", Why::Expired),
    ("credentials have expired", Why::Expired),
    ("expiredtoken", Why::Expired),
    ("reauthentication", Why::Expired),
    ("accessdenied", Why::Denied),
    ("unable to locate credentials", Why::NoCredentials),
    ("could not find default credentials", Why::NoCredentials),
    ("no valid credential", Why::NoCredentials),
    ("the config profile", Why::NoProfile),
    ("az login", Why::NobodySignedIn),
    ("auth login", Why::NobodySignedIn),
    ("sso login", Why::NobodySignedIn),
    ("not logged in", Why::NobodySignedIn),
    ("login required", Why::NobodySignedIn),
    ("permission denied", Why::NotAllowed),
    ("access is denied", Why::NotAllowed),
    ("error: context \"", Why::NoContext),
    // The rest of a connection.
    ("x509:", Why::NoTls),
    ("tls:", Why::NoTls),
    ("connection reset", Why::Broke),
    ("forcibly closed", Why::Broke),
    ("wsarecv:", Why::Broke),
    ("wsasend:", Why::Broke),
    ("broken pipe", Why::Broke),
    ("unexpected eof", Why::Broke),
    (": eof", Why::Broke),
];

/// How Go says that there was no way, of a request of the proxy's own.
const NO_WAY: &[&str] = &[
    "dial tcp",
    "connectex:",
    "no such host",
    "i/o timeout",
    "connection refused",
    "network is unreachable",
    "no route to host",
];

impl SignIn {
    /// From a kubeconfig's `exec`: the program and its arguments.
    pub fn of(command: &str, arguments: &[impl AsRef<str>]) -> Self {
        let mut arguments = arguments.iter().map(AsRef::as_ref);
        let name = command.rsplit(['/', '\\']).next().unwrap_or(command);
        let name = name.strip_suffix(".exe").unwrap_or(name);
        // A program of kubectl's own is its first word.
        if name == "kubectl" {
            return match arguments.next() {
                Some("oidc-login") => Self::Browser,
                Some(word) if !word.starts_with('-') => Self::Program(format!("kubectl {word}")),
                _ => Self::Program(name.into()),
            };
        }
        match name {
            "kubectl-oidc_login" => Self::Browser,
            "aws" => {
                let mut profile = None;
                while let Some(argument) = arguments.next() {
                    profile = match argument.strip_prefix("--profile") {
                        Some("") => arguments.next(),
                        Some(rest) => rest.strip_prefix('='),
                        None => continue,
                    };
                    break;
                }
                Self::Aws { profile: profile.map(Into::into) }
            }
            _ => Self::Program(name.into()),
        }
    }

    /// The program that is run for each sign-in.
    pub fn program(&self) -> Option<&str> {
        match self {
            Self::Itself => None,
            Self::Browser => Some("kubectl oidc-login"),
            Self::Aws { .. } => Some("aws"),
            Self::Program(name) => Some(name),
        }
    }
}

impl Problem {
    /// What an answer of `kubectl proxy` means; `None` for one that is the
    /// server's own, which is an answer like any other.
    ///
    /// A 401 is the server's own too, but where a program signs in it is a
    /// failure of that: `kubectl` forgets the program's token then, and runs it
    /// again for the next request.
    pub fn of_answer(answer: Answer, sign_in: &SignIn) -> Option<Self> {
        if answer.code == 401 {
            let program = sign_in.program()?.to_owned();
            return Some(Self::Refused { program });
        }
        let is_json = |kind: &str| kind.to_ascii_lowercase().contains("json");
        if answer.code != 500 || answer.content_type.is_some_and(is_json) {
            return None;
        }
        // What is looked for stands at its start.
        let body = String::from_utf8_lossy(&answer.body[..answer.body.len().min(4096)]);
        let body = body.trim().to_lowercase();
        if body.starts_with('{') {
            return None;
        }
        let is_sign_in = body.contains("getting credentials")
            || body.starts_with("exec:")
            || body.contains("exec plugin");
        if !is_sign_in {
            let is_unreachable = NO_WAY.iter().any(|said| body.contains(said));
            let broken = || Self::Broken(Why::of(&body));
            return Some(if is_unreachable { Self::Unreachable } else { broken() });
        }
        if is_not_there(&body) {
            let program = sign_in.program().unwrap_or("The program that signs in").to_owned();
            return Some(Self::NotInstalled { program, hint: None });
        }
        // `kubectl` says that the program ended and with which code, the program
        // itself what the matter was. Its last word counts: lines of another
        // sign-in, hours ago, may stand before it.
        let why =
            Why::known(&body).or_else(|| Why::printed(answer.printed)).or_else(|| Why::of(&body));
        Some(match sign_in {
            // With no way to AWS, or a profile it doesn't know, no sign-in helps.
            SignIn::Aws { profile }
                if !matches!(why, Some(Why::NoName | Why::NotReached | Why::NoProfile)) =>
            {
                Self::AwsSignIn { profile: profile.clone() }
            }
            SignIn::Browser if why == Some(Why::TookTooLong) => Self::SignInTimedOut,
            SignIn::Browser => Self::SignInFailed(why),
            _ => Self::NoCredentials(why),
        })
    }

    /// `kubectl proxy` ended before it was ready; what it printed.
    pub fn of_start(printed: &str) -> Self {
        Self::NotStarted(Why::printed(printed))
    }

    /// The program that signs in was looked for and isn't there. `hint` is the
    /// `installHint` of its kubeconfig.
    pub fn not_installed(sign_in: &SignIn, hint: Option<&str>) -> Self {
        let hint = hint.map(|hint| masking::excerpt(hint, 300)).filter(|hint| !hint.is_empty());
        let program = sign_in.program().unwrap_or("The program that signs in").to_owned();
        Self::NotInstalled { program, hint }
    }

    /// Whether nothing more is to be asked of the cluster before a person did
    /// something: each request would run their program for it again. Where a way
    /// is only missing for now, it isn't so: the VPN comes back.
    pub fn stops(&self) -> bool {
        match self {
            Self::AwsSignIn { .. }
            | Self::SignInTimedOut
            | Self::SignInFailed(_)
            | Self::NotInstalled { .. }
            | Self::NeedsTerminal
            | Self::SigningIn
            | Self::NoCredentials(_)
            | Self::Refused { .. }
            | Self::OpenToOthers { .. }
            | Self::PathTooLong { .. } => true,
            Self::NobodySignedIn
            | Self::Unreachable
            | Self::Broken(_)
            | Self::NoKubectl
            | Self::NoKubeconfig
            | Self::NotStarted(_)
            | Self::Closed
            | Self::AllInUse { .. } => false,
        }
    }

    /// Whether it is worth another try on that occasion. A sign-in that is
    /// needed, credentials that failed and a program that isn't there are tried
    /// again when a person asks for it and never by themselves; a way that was
    /// missing and a proxy that didn't start, whenever they may be better.
    ///
    /// Who was told [`Heard::Stopped`] keeps to that by itself. This is for
    /// whoever opens the connection.
    pub fn retries_on(&self, occasion: Occasion) -> bool {
        occasion == Occasion::Press || !self.stops()
    }

    /// What to tell a [`Follow`](crate::follow::Follow) or a
    /// [`Cluster`](crate::cluster::Cluster), with [`said`](Self::said) as the
    /// words.
    pub fn heard<'a>(&self, words: &'a str) -> Heard<'a> {
        if self.stops() { Heard::Stopped(words) } else { Heard::Broke(words) }
    }

    /// The line that puts it right in a terminal, or says there what isn't said
    /// here.
    pub fn command(&self, context: &str) -> Option<String> {
        let kubectl = |rest: &str| format!("kubectl --context {} {rest}", quoted(context));
        match self {
            Self::AwsSignIn { profile: None } => Some("aws sso login".into()),
            Self::AwsSignIn { profile: Some(profile) } => {
                Some(format!("aws sso login --profile {}", quoted(profile)))
            }
            Self::NeedsTerminal
            | Self::SigningIn
            | Self::SignInFailed(_)
            | Self::NoCredentials(_)
            | Self::Refused { .. }
            | Self::Broken(_) => Some(kubectl("get ns")),
            Self::NotStarted(_) => Some(kubectl("proxy")),
            _ => None,
        }
    }

    /// The problem in words, for a person who looks at `context`.
    pub fn said(&self, context: &str) -> String {
        let run = |to: &str| match self.command(context) {
            Some(command) => format!(" {to}: {command}"),
            None => String::new(),
        };
        let all = |what: &str, why: Option<Why>| match why {
            Some(why) => format!("{what}: {why}.{}", run("To see all it says, run")),
            None => format!("{what}.{}", run("To see why, run")),
        };
        match self {
            Self::AwsSignIn { .. } => format!("The AWS sign-in is over.{}", run("Sign in again")),
            Self::SignInTimedOut => {
                "Nobody finished the sign-in in the browser. Try again to sign in.".into()
            }
            Self::SignInFailed(why) => all("The sign-in failed", *why),
            Self::NotInstalled { program, hint } => {
                let hint = hint.as_ref().map(|hint| format!(" {hint}")).unwrap_or_default();
                format!("{program} isn't installed.{hint}")
            }
            Self::NeedsTerminal => {
                let run = run("Run this in one, then try again");
                format!("This context signs in at a terminal.{run}")
            }
            Self::SigningIn => "Finish the sign-in in the terminal, then try again.".into(),
            Self::NoCredentials(why) => all("kubectl got no credentials", *why),
            Self::Refused { program } => {
                let run = run("To see all it says, run");
                format!("The cluster refused the credentials that {program} gave (401).{run}")
            }
            Self::NobodySignedIn => {
                "This context signs in in a browser. Open it on the page to do so.".into()
            }
            Self::Unreachable => "The cluster can't be reached (VPN?).".into(),
            Self::Broken(why) => all("The connection to the cluster failed", *why),
            Self::NoKubectl => {
                "No kubectl was found. Install it, or say in Settings ▸ Kubernetes where it is."
                    .into()
            }
            Self::NoKubeconfig => "There is no kubeconfig to read.".into(),
            Self::NotStarted(why) => all("kubectl proxy didn't start", *why),
            Self::OpenToOthers { folder } => format!(
                "Other users of this computer could use the connection to the cluster, so it was \
                 closed. Take their rights on {folder} away, then try again."
            ),
            Self::PathTooLong { folder, most } => format!(
                "kubectl proxy wasn't started: {folder}, where its connection would be, has too \
                 long a path. With the connection's own name it may have {most} bytes here. Start \
                 Overterm with a shorter folder for temporary files, then try again."
            ),
            Self::Closed => {
                "The connection to the cluster was closed while it opened. Try again.".into()
            }
            Self::AllInUse { most: 1 } => "Another connection to a cluster is in use, and only \
                                           one may be open at a time (Settings ▸ Kubernetes)."
                .into(),
            Self::AllInUse { most } => format!(
                "{most} connections to clusters are in use, as many as may be open at a time \
                 (Settings ▸ Kubernetes)."
            ),
        }
    }
}

impl Why {
    /// What is known in `text`, which is in small letters, and be it only how a
    /// program ended.
    fn of(text: &str) -> Option<Self> {
        Self::known(text).or_else(|| {
            let (_, code) = text.rsplit_once("exit code ").or(text.rsplit_once("exit status "))?;
            let digits = code.bytes().take_while(u8::is_ascii_digit).count();
            code[..digits].parse().ok().map(Self::Exit)
        })
    }

    /// The last thing known in what was printed, of which only the end is looked
    /// through.
    fn printed(text: &str) -> Option<Self> {
        let end = text.ceil_char_boundary(text.len().saturating_sub(16 * 1024));
        text[end..].lines().rev().find_map(|line| Self::known(&line.to_lowercase()))
    }

    fn known(text: &str) -> Option<Self> {
        KNOWN.iter().find(|(said, _)| text.contains(said)).map(|(_, why)| *why)
    }
}

impl fmt::Display for Why {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Self::TookTooLong => "it took too long",
            Self::Expired => "the sign-in has expired",
            Self::TakenBack => "the sign-in is over, or was taken back",
            Self::Denied => "access was denied",
            Self::NotKnown => "who signs people in doesn't know this program",
            Self::NobodySignedIn => "nobody is signed in",
            Self::NoCredentials => "there are no credentials on this computer",
            Self::NoProfile => "the profile it names isn't on this computer",
            Self::NoName => "a server's name wasn't found",
            Self::NotReached => "a server wasn't reached",
            Self::NotAllowed => "a file or a program may not be used",
            Self::CertificateOutOfDate => {
                "the server's certificate is out of date, or this computer's clock is wrong"
            }
            Self::CertificateOfAnother => "the server's certificate is for another address",
            Self::CertificateOfNobody => "nobody this computer trusts signed the certificate",
            Self::NoTls => "no secure connection came about",
            Self::NotTls => "the server doesn't speak HTTPS",
            Self::Broke => "the connection broke",
            Self::NoContext => "the kubeconfig has no such context",
            Self::Exit(code) => return write!(f, "its program ended with {code}"),
        })
    }
}

/// Whether `kubectl` says of a program that it isn't there: in its own words, or
/// in those of the system. Only in its answer: a program that is there prints
/// "no such file" of files of its own.
fn is_not_there(body: &str) -> bool {
    let first = body.lines().next().unwrap_or(body).trim_end();
    body.contains("executable file not found")
        || body.contains("not found in $path")
        || body.contains("not found in %path%")
        || body.contains("no such file or directory")
        || body.contains("cannot find the file specified")
        || (first.contains("executable ") && first.ends_with(" not found"))
}
