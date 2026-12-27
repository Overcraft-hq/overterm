//! What the API server says when it refuses: its `Status`, as an answer's body
//! or as an event of a watch.

use std::fmt;

use serde::de::{DeserializeSeed, MapAccess, SeqAccess};

use crate::json::{self, Given, Key, Take};
use crate::url;

/// The server's refusal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    /// HTTP's: 403, 404, 410, 429…; 0 where nothing answered.
    pub code: u16,
    /// `Expired`, `Forbidden`, `NotFound`…
    pub reason: Option<String>,
    pub message: String,
    pub causes: Vec<Cause>,
    /// How many seconds a 429 asks to wait.
    pub retry_after: Option<u32>,
}

/// One of a refusal's `details.causes`: which field, and what is wrong with it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cause {
    pub reason: String,
    pub message: String,
    pub field: String,
}

/// Longer than any message worth reading.
const MESSAGE: usize = 4 * 1024;
const CAUSES: usize = 100;

impl Status {
    /// From an answer that is no success: its code, its `Retry-After`, its body.
    pub fn of_answer(code: u16, retry_after: Option<&str>, body: &[u8]) -> Self {
        let mut fields = StatusFields::default();
        let text = String::from_utf8_lossy(&body[..body.len().min(1024 * 1024)]);
        let read = Given(&mut fields).deserialize(&mut serde_json::Deserializer::from_str(&text));
        if read.is_err() || !text.trim_start().starts_with('{') {
            // A proxy between here and the server answers in plain words.
            let said = url::without_credentials(json::cut(text.trim(), 400)).into_owned();
            fields = StatusFields {
                message: Some(said).filter(|said| !said.is_empty()),
                ..StatusFields::default()
            };
        }
        fields.code = Some(code.into());
        Self { retry_after: retry_after.and_then(|text| text.trim().parse().ok()), ..fields.read() }
    }

    /// Nothing answered, or what did made no sense; `why`, in words.
    pub fn unanswered(why: &str) -> Self {
        let message = url::without_credentials(json::cut(why.trim(), 400)).into_owned();
        Self { code: 0, reason: None, message, causes: Vec::new(), retry_after: None }
    }

    /// The resource version, or the place of a next page, is too old: the list
    /// has to be asked for again.
    pub fn is_gone(&self) -> bool {
        self.code == 410
    }

    pub fn is_forbidden(&self) -> bool {
        self.code == 403
    }

    /// The server is busy or failing for now, or there is no way to it: worth
    /// asking again.
    pub fn is_passing(&self) -> bool {
        matches!(self.code, 0 | 408 | 429 | 500..600)
    }
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Status {}

/// A `Status` as its keys come.
#[derive(Default)]
pub(crate) struct StatusFields {
    code: Option<i64>,
    reason: Option<String>,
    message: Option<String>,
    causes: Vec<Cause>,
}

impl StatusFields {
    pub(crate) fn takes(&self, key: &str) -> bool {
        matches!(key, "code" | "reason" | "message" | "details")
    }

    pub(crate) fn take<'de, A: MapAccess<'de>>(
        &mut self,
        key: &str,
        object: &mut A,
    ) -> Result<(), A::Error> {
        match key {
            "code" => self.code = json::whole(json::raw(object)?).or(self.code),
            "reason" => self.reason = json::owned(object, MESSAGE)?,
            "message" => self.message = json::owned(object, MESSAGE)?,
            _ => object.next_value_seed(Given(Details(&mut self.causes)))?,
        }
        Ok(())
    }

    pub(crate) fn read(self) -> Status {
        let code = self.code.and_then(|code| u16::try_from(code).ok()).unwrap_or(500);
        let mut message =
            self.message.or_else(|| self.reason.clone()).unwrap_or_else(|| format!("HTTP {code}"));
        // What the message leaves out: which budget stops an eviction, say.
        for cause in &self.causes {
            if !cause.message.is_empty()
                && !message.contains(&cause.message)
                && message.len() < MESSAGE
            {
                message = message + " " + &cause.message;
            }
        }
        Status { code, reason: self.reason, message, causes: self.causes, retry_after: None }
    }
}

impl<'de> Take<'de> for &mut StatusFields {
    fn object<A: MapAccess<'de>>(self, mut object: A) -> Result<(), A::Error> {
        while let Some(Key(key)) = object.next_key()? {
            if self.takes(&key) { self.take(&key, &mut object)? } else { json::skip(&mut object)? }
        }
        Ok(())
    }
}

struct Details<'a>(&'a mut Vec<Cause>);

impl<'de> Take<'de> for Details<'_> {
    fn object<A: MapAccess<'de>>(self, mut object: A) -> Result<(), A::Error> {
        while let Some(Key(key)) = object.next_key()? {
            if key == "causes" {
                object.next_value_seed(Given(Causes(self.0)))?
            } else {
                json::skip(&mut object)?
            }
        }
        Ok(())
    }
}

struct Causes<'a>(&'a mut Vec<Cause>);

impl<'de> Take<'de> for Causes<'_> {
    fn list<A: SeqAccess<'de>>(self, mut list: A) -> Result<(), A::Error> {
        loop {
            let mut cause = Cause::default();
            if list.next_element_seed(Given(&mut cause))?.is_none() {
                return Ok(());
            }
            if self.0.len() < CAUSES {
                self.0.push(cause);
            }
        }
    }
}

impl<'de> Take<'de> for &mut Cause {
    fn object<A: MapAccess<'de>>(self, mut object: A) -> Result<(), A::Error> {
        while let Some(Key(key)) = object.next_key()? {
            match &*key {
                "reason" => self.reason = json::owned(&mut object, MESSAGE)?.unwrap_or_default(),
                "message" => self.message = json::owned(&mut object, MESSAGE)?.unwrap_or_default(),
                "field" => self.field = json::owned(&mut object, MESSAGE)?.unwrap_or_default(),
                _ => json::skip(&mut object)?,
            }
        }
        Ok(())
    }
}
