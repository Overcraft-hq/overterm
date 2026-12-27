//! One kubeconfig, as far as Overterm reads it: which contexts there are, where
//! their clusters are, and in which way each signs in, never with what.
//!
//! `kubectl` does the signing in. So the file's credentials are overwritten
//! ([`blank`]) before anything reads YAML out of it, what is read has no place
//! for one, and the bytes are wiped when it is done.

mod blank;

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use overterm_kube_rows::problem::SignIn;
use overterm_masking::url;
use saphyr_parser::{Event, Parser, ScalarStyle, StrInput};
use zeroize::Zeroizing;

/// What a kubeconfig names, in its order. A name is there as often as in the
/// file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Kubeconfig {
    /// Each with its server's address.
    pub clusters: Vec<(String, Option<String>)>,
    pub users: Vec<(String, Auth)>,
    pub contexts: Vec<(String, Names)>,
    pub current: Option<String>,
}

/// What a context puts together.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Names {
    pub cluster: String,
    pub user: String,
    pub namespace: Option<String>,
}

/// In which way a user of a kubeconfig signs in.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Auth {
    /// A program gives the credentials: `aws eks get-token`,
    /// `kubectl oidc-login`.
    Program(Program),
    /// An `auth-provider` of older days, by its name.
    Provider(String),
    /// A token, in the file or in one it names.
    Token,
    Certificate,
    Password,
    /// The file says nothing: nobody, or somebody `kubectl` can't sign in.
    #[default]
    Nothing,
}

impl Auth {
    pub fn sign_in(&self) -> SignIn {
        match self {
            Self::Program(program) => program.sign_in.clone(),
            _ => SignIn::Itself,
        }
    }
}

/// A program that signs in. Of its arguments only the AWS profile is kept, for
/// `aws sso login`: any other may be a client's secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub sign_in: SignIn,
    /// What has to be there for it to run: a full path, or a name to look for
    /// in `PATH`. For `kubectl oidc-login` it is `kubectl-oidc_login`.
    pub needs: PathBuf,
    /// It runs only at a terminal (`interactiveMode: Always`), and a proxy has
    /// none.
    pub needs_terminal: bool,
    /// What its file says to do when it isn't there (`installHint`).
    pub hint: Option<String>,
}

/// Why a file is no kubeconfig.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NotOne {
    /// Neither YAML nor JSON from this line on, which is all that is said: the
    /// line itself may hold anything.
    Broken { line: usize },
    /// YAML that is something else, a Deployment say.
    Another,
}

impl Kubeconfig {
    /// Reads `bytes`, whose credentials are gone afterwards. `folder` is the
    /// file's own: a program may be named from there.
    pub(crate) fn read(bytes: Zeroizing<Vec<u8>>, folder: &Path) -> Result<Self, NotOne> {
        let mut bytes = in_utf8(bytes);
        blank::credentials(&mut bytes);
        let text = String::from_utf8_lossy(&bytes);
        Events(Parser::new_from_str(&text)).kubeconfig(folder)
    }
}

fn is_null(text: &[u8]) -> bool {
    matches!(text, b"~" | b"null" | b"Null" | b"NULL")
}

/// PowerShell's `>` writes UTF-16 with its mark in front, and `kubectl` reads it.
fn in_utf8(bytes: Zeroizing<Vec<u8>>) -> Zeroizing<Vec<u8>> {
    let of_pair = match bytes.get(..2) {
        Some(b"\xFF\xFE") => u16::from_le_bytes,
        Some(b"\xFE\xFF") => u16::from_be_bytes,
        _ => return bytes,
    };
    let units = bytes[2..].as_chunks().0.iter().map(|pair| of_pair(*pair));
    // As long as it can get, so that it is never moved and a copy left behind.
    let mut text = Zeroizing::new(Vec::with_capacity(bytes.len() / 2 * 3));
    for character in char::decode_utf16(units) {
        let character = character.unwrap_or(char::REPLACEMENT_CHARACTER);
        text.extend_from_slice(character.encode_utf8(&mut [0; 4]).as_bytes());
    }
    text
}

/// A file's YAML as it goes by. What isn't asked for is passed over and never
/// kept, however deep it is. An alias (`*name`) is as good as nothing: `kubectl`
/// writes none.
struct Events<'a>(Parser<'a, StrInput<'a>>);

impl<'a> Events<'a> {
    fn next(&mut self) -> Result<Event<'a>, NotOne> {
        match self.0.next_event() {
            Some(Ok((event, _))) => Ok(event),
            Some(Err(error)) => Err(NotOne::Broken { line: error.marker().line() }),
            None => Ok(Event::StreamEnd),
        }
    }

    /// Passes over all that begins with `event`.
    fn pass(&mut self, mut event: Event<'a>) -> Result<(), NotOne> {
        let mut depth = 0;
        loop {
            match event {
                Event::MappingStart(..) | Event::SequenceStart(..) => depth += 1,
                Event::MappingEnd | Event::SequenceEnd => depth -= 1,
                Event::StreamEnd => return Ok(()),
                _ => {}
            }
            if depth == 0 {
                return Ok(());
            }
            event = self.next()?;
        }
    }

    /// A text with something in it.
    fn text(&mut self, event: Event<'a>) -> Result<Option<Cow<'a, str>>, NotOne> {
        let Event::Scalar(text, style, ..) = event else {
            return self.pass(event).map(|()| None);
        };
        let is_nothing = text.is_empty() || style == ScalarStyle::Plain && is_null(text.as_bytes());
        Ok((!is_nothing).then_some(text))
    }

    fn owned(&mut self, event: Event<'a>) -> Result<Option<String>, NotOne> {
        Ok(self.text(event)?.map(Cow::into_owned))
    }

    /// Hands `read` each key of a mapping, and what its value begins with. It has
    /// to take all of the value.
    fn fields(
        &mut self,
        event: Event<'a>,
        mut read: impl FnMut(&mut Self, &str, Event<'a>) -> Result<(), NotOne>,
    ) -> Result<(), NotOne> {
        if !matches!(event, Event::MappingStart(..)) {
            return self.pass(event);
        }
        loop {
            let key = match self.next()? {
                Event::MappingEnd | Event::StreamEnd => return Ok(()),
                Event::Scalar(key, ..) => Some(key),
                other => self.pass(other).map(|()| None)?,
            };
            let value = self.next()?;
            match key {
                Some(key) => read(self, &key, value)?,
                None => self.pass(value)?,
            }
        }
    }

    /// The same for each item of a list.
    fn items(
        &mut self,
        event: Event<'a>,
        mut read: impl FnMut(&mut Self, Event<'a>) -> Result<(), NotOne>,
    ) -> Result<(), NotOne> {
        if !matches!(event, Event::SequenceStart(..)) {
            return self.pass(event);
        }
        loop {
            match self.next()? {
                Event::SequenceEnd | Event::StreamEnd => return Ok(()),
                item => read(self, item)?,
            }
        }
    }

    /// A list of `name`s, each with what stands under `field`.
    fn named<T: Default>(
        &mut self,
        list: Event<'a>,
        field: &str,
        mut read: impl FnMut(&mut Self, Event<'a>) -> Result<T, NotOne>,
    ) -> Result<Vec<(String, T)>, NotOne> {
        let mut found = Vec::new();
        self.items(list, |events, item| {
            let (mut name, mut value) = (None, T::default());
            events.fields(item, |events, key, event| {
                match key {
                    "name" => name = events.owned(event)?,
                    _ if key == field => value = read(events, event)?,
                    _ => events.pass(event)?,
                }
                Ok(())
            })?;
            found.extend(name.map(|name| (name, value)));
            Ok(())
        })?;
        Ok(found)
    }

    fn kubeconfig(&mut self, folder: &Path) -> Result<Kubeconfig, NotOne> {
        let root = loop {
            match self.next()? {
                Event::StreamStart | Event::DocumentStart(_) | Event::Nothing => {}
                event => break event,
            }
        };
        let mut found = Kubeconfig::default();
        match root {
            // An empty file is a kubeconfig too, one with nothing in it.
            Event::StreamEnd => return Ok(found),
            Event::MappingStart(..) => {}
            root => {
                let is_scalar = matches!(root, Event::Scalar(..));
                let is_nothing = self.text(root)?.is_none();
                return if is_scalar && is_nothing { Ok(found) } else { Err(NotOne::Another) };
            }
        }
        let mut kind = None;
        self.fields(root, |events, key, value| {
            match key {
                "kind" => kind = events.text(value)?,
                "current-context" => found.current = events.owned(value)?,
                "clusters" => found.clusters = events.named(value, "cluster", Self::server)?,
                "users" => {
                    let auth = |events: &mut Self, event| events.auth(event, folder);
                    found.users = events.named(value, "user", auth)?;
                }
                "contexts" => found.contexts = events.named(value, "context", Self::names)?,
                _ => events.pass(value)?,
            }
            Ok(())
        })?;
        // What stands behind it has to be YAML too, as far as the document goes.
        self.next()?;
        match kind {
            Some(kind) if kind != "Config" => Err(NotOne::Another),
            _ => Ok(found),
        }
    }

    fn server(&mut self, cluster: Event<'a>) -> Result<Option<String>, NotOne> {
        let mut server = None;
        self.fields(cluster, |events, key, value| {
            match key {
                "server" => server = events.text(value)?,
                _ => events.pass(value)?,
            }
            Ok(())
        })?;
        Ok(server.map(|server| url::without_userinfo(&server).into_owned()))
    }

    fn names(&mut self, context: Event<'a>) -> Result<Names, NotOne> {
        let mut names = Names::default();
        self.fields(context, |events, key, value| {
            match key {
                "cluster" => names.cluster = events.owned(value)?.unwrap_or_default(),
                "user" => names.user = events.owned(value)?.unwrap_or_default(),
                "namespace" => names.namespace = events.owned(value)?,
                _ => events.pass(value)?,
            }
            Ok(())
        })?;
        Ok(names)
    }

    /// Of several, the one that may want something of a person: a program before
    /// a token.
    fn auth(&mut self, user: Event<'a>, folder: &Path) -> Result<Auth, NotOne> {
        let (mut program, mut provider) = (None, None);
        let (mut has_token, mut has_certificate, mut has_password) = (false, false, false);
        self.fields(user, |events, key, value| {
            match key {
                "exec" => program = events.program(value, folder)?,
                "auth-provider" => events.fields(value, |events, key, value| {
                    match key {
                        "name" => provider = events.owned(value)?,
                        _ => events.pass(value)?,
                    }
                    Ok(())
                })?,
                "token" | "tokenFile" => has_token |= events.text(value)?.is_some(),
                "client-certificate"
                | "client-certificate-data"
                | "client-key"
                | "client-key-data" => has_certificate |= events.text(value)?.is_some(),
                "username" | "password" => has_password |= events.text(value)?.is_some(),
                _ => events.pass(value)?,
            }
            Ok(())
        })?;
        Ok(match (program, provider) {
            (Some(program), _) => Auth::Program(program),
            (None, Some(provider)) => Auth::Provider(provider),
            _ if has_token => Auth::Token,
            _ if has_certificate => Auth::Certificate,
            _ if has_password => Auth::Password,
            _ => Auth::Nothing,
        })
    }

    fn program(&mut self, exec: Event<'a>, folder: &Path) -> Result<Option<Program>, NotOne> {
        let (mut command, mut arguments, mut mode, mut hint) = (None, Vec::new(), None, None);
        self.fields(exec, |events, key, value| {
            match key {
                "command" => command = events.text(value)?,
                "args" => events.items(value, |events, item| {
                    arguments.push(events.text(item)?.unwrap_or_default());
                    Ok(())
                })?,
                "interactiveMode" => mode = events.text(value)?,
                "installHint" => hint = events.owned(value)?,
                _ => events.pass(value)?,
            }
            Ok(())
        })?;
        Ok(command.map(|command| Program {
            sign_in: SignIn::of(&command, &arguments),
            needs: needed(&command, arguments.first().map_or("", |first| first), folder),
            needs_terminal: mode.is_some_and(|mode| mode == "Always"),
            hint,
        }))
    }
}

/// The program that has to be there for `command` to run. `kubectl` is there
/// anyway, but not what its first word may name (`kubectl oidc-login`). A path
/// that isn't a full one goes on from the kubeconfig's own folder.
fn needed(command: &str, first: &str, folder: &Path) -> PathBuf {
    let is_path = command.contains(['/', std::path::MAIN_SEPARATOR]);
    let name = command.rsplit(['/', '\\']).next().unwrap_or(command);
    let is_kubectl = name.strip_suffix(".exe").unwrap_or(name) == "kubectl";
    if is_kubectl && !first.is_empty() && !first.starts_with('-') {
        return format!("kubectl-{}", first.replace('-', "_")).into();
    }
    if is_path { folder.join(command) } else { command.into() }
}
