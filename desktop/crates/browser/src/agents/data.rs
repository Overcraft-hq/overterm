//! The tools on a page's dialogs, cookies and stored values, and
//! `browser_evaluate` (Swift's Stage 9 `BrowserMCP+AgentTools`): each on its
//! own tab's page, on a host the agent may use, cookie values never shown,
//! stored values read only once asked for the origin, every write asked.

use std::sync::PoisonError;
use std::time::{SystemTime, UNIX_EPOCH};

use overterm_bridge::{Act, Answer, Call, Plan, Question, ToolError, Why};
use overterm_browser::agent::{self, storages};
use overterm_browser::agent_data::{
    self, Confirmation, Cookie, Dialog, DialogKind, PAUSED_BY_DIALOG, StorageKind,
};
use overterm_browser::agent_hosts;
use overterm_browser::url::Url;
use serde_json::{Map, Value, json};

use super::{Ask, Reply, Tools, doing, what};

/// A question of the page's as an agent reads it.
fn dialog_of(it: overterm_webview::Dialog) -> Dialog {
    let kind = match it.kind {
        overterm_webview::DialogKind::Alert => DialogKind::Alert,
        overterm_webview::DialogKind::Confirm => DialogKind::Confirm,
        overterm_webview::DialogKind::Prompt => DialogKind::Prompt,
    };
    Dialog::new(kind, &it.message, it.default_text.as_deref(), &it.host)
}

fn cookie_of(it: &overterm_webview::Cookie) -> Cookie {
    Cookie {
        name: it.name.clone(),
        domain: it.domain.clone(),
        path: it.path.clone(),
        secure: it.secure,
        http_only: it.http_only,
        same_site: it.same_site.clone(),
        expires: it.expires,
    }
}

/// A confirmation as the bridge asks it.
pub(super) fn question(it: Confirmation) -> Question {
    let mut question = Question::new(it.title, it.detail, it.button);
    question.scope = Some(it.scope);
    question.production = it.production;
    question.cancel = it.cancel;
    question.destroys = it.destroys;
    question.critical = it.production;
    question
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |it| it.as_secs_f64())
}

impl Tools {
    /// The tab is pinned to production: asked every time. No tab is pinned
    /// so here yet.
    pub(super) fn production(&self, _: &Call) -> bool {
        false
    }

    pub(super) fn dialog_open(&self, call: &Call) -> Result<Option<Dialog>, ToolError> {
        match self.ask(call, Ask::Dialog)? {
            Reply::Dialog(dialog) => Ok(dialog.map(dialog_of)),
            _ => Ok(None),
        }
    }

    /// A page paused on an alert, confirm or prompt runs no script until it
    /// is answered: what the tools that need one say instead.
    pub(super) fn paused(&self, name: &str, call: &Call) -> Result<Option<String>, ToolError> {
        if !PAUSED_BY_DIALOG.contains(&name) {
            return Ok(None);
        }
        Ok(self.dialog_open(call)?.map(|it| it.blocking()))
    }

    /// The page that shows and its address, on a host the agent may use.
    fn current(&self, call: &Call, doing: &str) -> Result<Option<Url>, ToolError> {
        let page = self.on_allowed_host(call, doing)?;
        Ok(page.and_then(|it| Url::parse(&it.address)))
    }

    /// The values of the cookies that go with the page that shows.
    fn cookie_values(&self, call: &Call, url: &Url) -> Result<Vec<String>, ToolError> {
        let Reply::Cookies(all) = self.ask(call, Ask::Cookies)? else { return Ok(Vec::new()) };
        let applies =
            |it: &&overterm_webview::Cookie| agent_data::cookie_applies(&cookie_of(it), url);
        Ok(all.iter().filter(applies).map(|it| it.value.clone()).collect())
    }

    /// `text` without the values of the page's cookies.
    pub(super) fn without_cookie_values(&self, call: &Call, text: &str) -> String {
        let page = self.page(call).ok().flatten();
        let Some(url) = page.and_then(|it| Url::parse(&it.address)) else { return text.to_owned() };
        if url.host().is_none() {
            return text.to_owned();
        }
        let values = self.cookie_values(call, &url).unwrap_or_default();
        agent_data::masking(text, &values).0
    }

    pub(super) fn cookies(&self, call: &Call) -> Result<Answer, ToolError> {
        let url = self.current(call, "read the page's cookies")?;
        let Some(url) = url.filter(|it| it.host().is_some()) else {
            return Ok(Answer::text("The page has no host: no cookies go with it."));
        };
        let hosts = (self.wishes)().hosts;
        let allowed = self.gate.lock().unwrap_or_else(PoisonError::into_inner).allows(&url, &hosts);
        let page = if allowed { url.as_str().to_owned() } else { agent_hosts::shown(&url) };
        let Reply::Cookies(all) = self.ask(call, Ask::Cookies)? else {
            return Err(ToolError::refused("The browser answered something else."));
        };
        let cookies: Vec<Cookie> =
            all.iter().map(cookie_of).filter(|it| agent_data::cookie_applies(it, &url)).collect();
        Ok(Answer::text(agent_data::cookies_text(&cookies, &page, now())))
    }

    /// Asks before reading `origin`'s values when it must; refused where the
    /// person says no (or said so this run).
    fn check_read(&self, call: &Call, origin: &str, doing: &str) -> Result<(), ToolError> {
        let production = self.production(call);
        if !production {
            let answer =
                self.storage.lock().unwrap_or_else(PoisonError::into_inner).get(origin).copied();
            match answer {
                Some(true) => return Ok(()),
                Some(false) => {
                    return Err(ToolError::refused(agent_data::storage_declined(origin)));
                }
                None => {}
            }
        }
        let allowed = match call.ask(question(agent_data::read_question(origin, doing, production)))
        {
            Ok(_) => true,
            Err(no) if no.why == Why::Declined => false,
            Err(_) => {
                return Err(ToolError::refused("Nobody answered: nothing was read."));
            }
        };
        if !production {
            self.storage
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(origin.to_owned(), allowed);
        }
        if allowed { Ok(()) } else { Err(ToolError::refused(agent_data::storage_declined(origin))) }
    }

    /// Whether `origin`'s values may be read now without asking.
    fn may_read(&self, call: &Call, origin: &str) -> bool {
        !self.production(call)
            && self.storage.lock().unwrap_or_else(PoisonError::into_inner).get(origin)
                == Some(&true)
    }

    fn read_storage(
        &self,
        call: &Call,
        values: bool,
    ) -> Result<Vec<agent_data::Storage>, ToolError> {
        let mut arguments = Map::new();
        arguments.insert("values".into(), json!(values));
        arguments.insert("limit".into(), json!(agent_data::STORAGE_KEYS));
        arguments.insert("valueLimit".into(), json!(20_000));
        let answer = self.object(call, Ask::Run(agent::script(agent::STORAGE, &arguments)))?;
        Ok(storages(&answer))
    }

    pub(super) fn storage(&self, call: &Call) -> Result<Answer, ToolError> {
        let kind = match call.text("kind").filter(|it| !it.is_empty()) {
            None => None,
            Some(word) => Some(StorageKind::from_word(word).ok_or_else(|| {
                ToolError::arguments("browser_storage's kind is local or session.")
            })?),
        };
        let values = call.flag("values");
        let key = call.text("key").filter(|it| !it.is_empty());
        let url = self.current(call, "read what the page stores")?;
        if self.page(call)?.is_none() {
            return Err(ToolError::refused("No page open: browser_navigate opens one."));
        }
        let Some(origin) = agent_data::origin(url.as_ref()) else {
            return Ok(Answer::text("The page has no web origin: it has no storage to read."));
        };
        if values {
            self.check_read(call, &origin, "read its stored values")?;
        }
        let mut all = self.read_storage(call, values)?;
        if let Some(kind) = kind {
            all.retain(|it| it.kind == kind);
        }
        Ok(Answer::text(agent_data::storage_text(&all, &origin, values, key)))
    }

    pub(super) fn plan_storage_set(&self, call: &Call) -> Result<Plan, ToolError> {
        let kind = call.text("kind").and_then(StorageKind::from_word).ok_or_else(|| {
            ToolError::arguments("browser_storage_set needs “kind”: local or session.")
        })?;
        let key = call.needs_text("key")?.to_owned();
        let remove = call.flag("remove");
        let value = if remove { None } else { call.text("value").map(ToOwned::to_owned) };
        if !remove && value.is_none() {
            return Err(ToolError::arguments(
                "browser_storage_set needs “value”, or remove: true.",
            ));
        }
        if let Some(said) = self.paused("browser_storage_set", call)? {
            return Ok(Plan::only_reads(move |_| Ok(Answer::text(said))));
        }
        let url = self.current(call, "change what the page stores")?;
        if self.page(call)?.is_none() {
            return Err(ToolError::refused("No page open: browser_navigate opens one."));
        }
        let origin = agent_data::origin(url.as_ref()).ok_or_else(|| {
            ToolError::refused("The page has no web origin: it has no storage to change.")
        })?;
        let production = self.production(call);
        let asked = agent_data::write_question(&origin, kind, &key, value.as_deref(), production);
        let declined = format!(
            "The person didn't allow changing “{key}” in {} on {origin}: nothing was changed.",
            kind.name()
        );
        let this = self.clone();
        Ok(Plan::ask(question(asked).or_says(declined), move |call, _| {
            this.driven("browser_storage_set", call, || {
                this.set_storage(call, kind, &key, value.as_deref(), &origin)
            })
        }))
    }

    fn set_storage(
        &self,
        call: &Call,
        kind: StorageKind,
        key: &str,
        value: Option<&str>,
        origin: &str,
    ) -> Result<Answer, ToolError> {
        let this = self;
        {
            let mut arguments = Map::new();
            arguments.insert("kind".into(), json!(kind.word()));
            arguments.insert("key".into(), json!(key));
            arguments.insert("value".into(), json!(value.unwrap_or_default()));
            arguments.insert("remove".into(), json!(value.is_none()));
            let said =
                this.object(call, Ask::Run(agent::script(agent::SET_STORAGE, &arguments)))?;
            if let Some(error) = said.get("error").and_then(Value::as_str) {
                return Err(ToolError::refused(format!(
                    "{} couldn't be changed: {error}",
                    kind.name()
                )));
            }
            Ok(Answer::text(match value {
                None => format!("Removed “{key}” from {} on {origin}.", kind.name()),
                Some(_) => format!("Set “{key}” in {} on {origin}.", kind.name()),
            }))
        }
    }

    pub(super) fn plan_dialog(&self, call: &Call) -> Result<Plan, ToolError> {
        let Some(dialog) = self.dialog_open(call)? else {
            return Ok(Plan::only_reads(|_| Ok(Answer::text("No dialog is open on the page."))));
        };
        let Some(accept) = call.arguments().get("accept").and_then(Value::as_bool) else {
            return Ok(Plan::only_reads(move |_| Ok(Answer::text(dialog.described()))));
        };
        let name = "browser_dialog";
        let place = self.page(call)?.map(|it| super::agent_hosts_shown(&it.address));
        let act = Act { doing: doing(name).to_owned(), what: what(name, call), place };
        let this = self.clone();
        Ok(Plan::act(act, move |call, _| {
            this.driven(name, call, || {
                this.on_allowed_host(call, "answer the page's dialog")?;
                let text = call.text("text").map(ToOwned::to_owned);
                let kind = dialog.kind.name();
                let answer = || match this.ask(call, Ask::AnswerDialog(accept, text))? {
                    Reply::Done => Ok(()),
                    _ => Err(ToolError::refused("No dialog is open on the page.")),
                };
                let button = if accept { "OK" } else { "Cancel" };
                this.after(call, answer, |()| Some(format!("Answered the {kind} with {button}.")))
            })
        }))
    }

    pub(super) fn evaluate(&self, call: &Call) -> Result<Answer, ToolError> {
        let script = call.needs_text("script")?.to_owned();
        let url = self.current(call, "run JavaScript in the page")?;
        if self.page(call)?.is_none() {
            return Err(ToolError::refused("No page open: browser_navigate opens one."));
        }
        // Script that names cookies or storage reads what the origin keeps:
        // asked as browser_storage's values are.
        let origin = agent_data::origin(url.as_ref());
        if let Some(origin) = &origin
            && agent_data::touches_storage(&script)
        {
            self.check_read(call, origin, "run script that reads its cookies or stored values")?;
        }
        // Held past the script's return, as a click is: `location.href = …`
        // asks WebKit's policy after the script is done.
        let run = || match self.ask(call, Ask::Evaluate(script))? {
            Reply::Value(value) => Ok(value),
            _ => Err(ToolError::refused("The page didn't answer.")),
        };
        let value = match self.settling(call, run)? {
            Ok(value) => value,
            Err(said) => return Ok(Answer::text(said)),
        };
        // A script that sent the page elsewhere: what it said is that page's no more.
        self.on_allowed_host(call, "read the page")?;
        Ok(Answer::text(self.evaluated(call, value, origin.as_deref())))
    }

    /// An evaluate's value as the agent reads it: cookie values masked,
    /// stored values too unless the origin's were allowed — whatever way the
    /// script reached them.
    fn evaluated(&self, call: &Call, value: String, origin: Option<&str>) -> String {
        let Some(origin) = origin else { return value };
        let url = self.page(call).ok().flatten().and_then(|it| Url::parse(&it.address));
        let mut hidden =
            url.map(|it| self.cookie_values(call, &it).unwrap_or_default()).unwrap_or_default();
        if let Ok(stored) = self.read_storage(call, true) {
            // Allowed: what browser_storage would show — a secret-named key's value stays masked.
            let allowed = self.may_read(call, origin);
            for item in stored.iter().flat_map(|it| &it.items) {
                if (!allowed || agent_data::is_secret_key(&item.key))
                    && let Some(value) = &item.value
                {
                    hidden.push(value.clone());
                }
            }
        }
        let (text, count) = agent_data::masking(&value, &hidden);
        if count == 0 { value } else { text + &agent_data::masked_note(count) }
    }
}
