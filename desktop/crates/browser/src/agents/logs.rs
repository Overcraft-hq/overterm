//! `browser_console`, `browser_network` and `browser_network_request`
//! (Swift's `BrowserMCP.network`, `BrowserRequestDetail`): the page's own
//! console and requests, its tab's pages only, on a host the agent may read;
//! credentials masked, a request's body only once asked for its host.

use std::sync::PoisonError;

use overterm_bridge::{Answer, Call, ToolError, Why};
use overterm_browser::agent_hosts;
use overterm_browser::network::{self, BodyState, Filter, UNAVAILABLE};
use overterm_browser::url::Url;
use serde_json::Value;

use super::data::question;
use super::{Ask, NetworkReading, Reply, Tools};

impl Tools {
    pub(super) fn console(&self, call: &Call) -> Result<Answer, ToolError> {
        self.on_allowed_host(call, "read the page's console")?;
        let Reply::Value(text) = self.ask(call, Ask::Console(call.flag("errors_only"), 200))?
        else {
            return Err(ToolError::refused("The browser answered something else."));
        };
        Ok(Answer::text(if text.is_empty() { "(nothing logged)".to_owned() } else { text }))
    }

    /// The log a call asks for, on a host the agent may read; none where no
    /// page is open.
    fn reading(&self, call: &Call) -> Result<Option<NetworkReading>, ToolError> {
        let index = match call.whole("tab") {
            None => None,
            Some(index) => Some(usize::try_from(index).map_err(|_| {
                ToolError::refused(format!("No tab {index}: browser_tabs lists them."))
            })?),
        };
        let Reply::Network(reading) = self.ask(call, Ask::Network(index))? else {
            return Err(ToolError::refused("The browser answered something else."));
        };
        if reading.is_none()
            && let Some(index) = index
            && let Reply::Pages(pages, _) = self.ask(call, Ask::Pages)?
            && index >= pages.len()
        {
            return Err(ToolError::refused(format!("No tab {index}: browser_tabs lists them.")));
        }
        if let Some(url) = reading.as_ref().and_then(|it| Url::parse(&it.address)) {
            self.allowed(call, &url, "read the page's network log")?;
        }
        Ok(reading)
    }

    /// An address as the agent reads it in a list: whole on a host it may
    /// use, else without its query, fragment or credentials.
    fn shown_address(&self) -> impl Fn(&str) -> String + use<> {
        let gate = self.gate.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let hosts = (self.wishes)().hosts;
        move |address: &str| match Url::parse(address) {
            Some(url) if gate.allows(&url, &hosts) => address.to_owned(),
            Some(url) => agent_hosts::shown(&url),
            None => address.to_owned(),
        }
    }

    pub(super) fn network(&self, call: &Call) -> Result<Answer, ToolError> {
        let Some(reading) = self.reading(call)? else {
            return Ok(Answer::text("No page open: nothing has been requested."));
        };
        if !reading.available {
            return Ok(Answer::text(UNAVAILABLE));
        }
        let shown = self.shown_address();
        let page = page_of(&reading, &shown);
        if let Some(id) = call.whole("id") {
            let request = reading.log.requests().iter().find(|it| it.id as i64 == id);
            let Some(request) = request else {
                return Err(ToolError::refused(format!(
                    "No request #{id} in the log of {page} — browser_network lists them."
                )));
            };
            return Ok(Answer::text(network::agent_detail(request, &shown, true)));
        }
        let filter = Filter {
            text: call.text("filter").unwrap_or_default().to_owned(),
            failed_only: call.flag("failed_only"),
        };
        let limit = call.whole("limit").unwrap_or(100).clamp(1, 500) as usize;
        Ok(Answer::text(network::agent_list(&reading.log, &page, &filter, limit, &shown)))
    }

    pub(super) fn network_request(&self, call: &Call) -> Result<Answer, ToolError> {
        let Some(id) = call.whole("id") else {
            return Err(ToolError::arguments(
                "browser_network_request needs “id”: a request's #id from browser_network.",
            ));
        };
        let Some(reading) = self.reading(call)? else {
            return Ok(Answer::text("No page open: nothing has been requested."));
        };
        if !reading.available {
            return Ok(Answer::text(UNAVAILABLE));
        }
        let shown = self.shown_address();
        let page = page_of(&reading, &shown);
        let request = reading.log.requests().iter().find(|it| it.id as i64 == id);
        let Some(request) = request else {
            return Err(ToolError::refused(format!(
                "No request #{id} in the log of {page} — browser_network lists them."
            )));
        };
        let wants = call.arguments().get("body").and_then(Value::as_bool).unwrap_or(true);
        let BodyState::Text(text, _) = network::body_state(request) else {
            return Ok(Answer::text(network::agent_request(request, &shown, None)));
        };
        if !wants {
            return Ok(Answer::text(network::agent_request(request, &shown, None)));
        }
        // Sent to a host the agent may not use: that host is asked too.
        if let Some(url) = Url::parse(&request.url) {
            self.allowed(call, &url, "read the body of a request the page sent there")?;
        }
        self.check_body(call, request, &page)?;
        let body = network::agent_body(&text, request.request_header("Content-Type"));
        Ok(Answer::text(network::agent_request(request, &shown, Some(&body))))
    }

    /// Asks before a body sent to the request's host is read, when it must
    /// be; refused where the person says no (or said so this run).
    fn check_body(
        &self,
        call: &Call,
        request: &network::Request,
        page: &str,
    ) -> Result<(), ToolError> {
        let host = network::body_key(&request.url);
        let production = self.production(call);
        if !production {
            let answer =
                self.bodies.lock().unwrap_or_else(PoisonError::into_inner).get(&host).copied();
            match answer {
                Some(true) => return Ok(()),
                Some(false) => return Err(ToolError::refused(network::body_declined(&host))),
                None => {}
            }
        }
        let asked = question(network::body_question(request, &host, page, production));
        let allowed = match call.ask(asked) {
            Ok(_) => true,
            Err(no) if no.why == Why::Declined => false,
            Err(_) => return Err(ToolError::refused("Nobody answered: nothing was read.")),
        };
        if !production {
            self.bodies
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(host.clone(), allowed);
        }
        if allowed { Ok(()) } else { Err(ToolError::refused(network::body_declined(&host))) }
    }
}

/// The page a log is of, as the agent reads it.
fn page_of(reading: &NetworkReading, shown: &dyn Fn(&str) -> String) -> String {
    if reading.address.is_empty() {
        "about:blank".to_owned()
    } else {
        network::masked_url(&shown(&reading.address))
    }
}
