//! The browser's tools as an agent is told of them (Swift's
//! `BrowserMCP.tools` and `BrowserAgentTools.tools`): each one's name, what
//! it says of itself, its arguments and what it does — reads, acts on the
//! page, shows another tab. Only the words: the calls are the web view's,
//! and the desktop makes each an `overterm-bridge` tool from its
//! [`Does`]. Held to Swift's (`Tests/Answers/bridge/tools.jsonl`).

use serde_json::{Value, json};

/// What a tool does, as the bridge's annotations say it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Does {
    /// Reads only, within the app.
    Reads,
    /// Reads a page, which may reach anywhere: open world.
    ReadsOutside,
    /// Changes only which tab shows, and asks nobody (the bridge's `UNASKED`).
    Shows,
    /// Takes something away within the app: a tab closed.
    Destroys,
    /// Acts on a page, which may reach anywhere.
    ActsOutside,
}

impl Does {
    /// `readOnlyHint`, `destructiveHint`, `openWorldHint`.
    pub fn hints(self) -> (bool, bool, bool) {
        match self {
            Does::Reads => (true, false, false),
            Does::ReadsOutside => (true, false, true),
            Does::Shows => (false, false, false),
            Does::Destroys => (false, true, false),
            Does::ActsOutside => (false, true, true),
        }
    }
}

/// One tool.
#[derive(Clone, Debug, PartialEq)]
pub struct Definition {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: Value,
    pub does: Does,
}

impl Definition {
    /// As `tools/list` gives it.
    pub fn described(&self) -> Value {
        let (read_only, destructive, open_world) = self.does.hints();
        json!({
            "name": self.name, "description": self.description, "inputSchema": self.schema,
            "annotations": {
                "readOnlyHint": read_only, "destructiveHint": destructive, "openWorldHint": open_world,
            },
        })
    }
}

/// Every browser tool, in the order Swift lists them.
pub fn definitions() -> Vec<Definition> {
    vec![
        Definition {
            name: "browser_navigate",
            description: "Open a URL (or localhost:3000, :3000) in the browser and return the page's snapshot.",
            schema: json!({"properties": {"url": {"description": "The address, as you'd type it in a browser.", "type": "string"}}, "required": ["url"], "type": "object"}),
            does: Does::ActsOutside,
        },
        Definition {
            name: "browser_snapshot",
            description: "The page now: title, URL, visible text, and the controls you can act on, each with a ref (e1, e2…) and its state (checked, disabled, expanded, selected…) — through open shadow roots and same-origin frames; a password or secret field says only whether it is filled.",
            schema: json!({"properties": {}, "required": [], "type": "object"}),
            does: Does::ReadsOutside,
        },
        Definition {
            name: "browser_click",
            description: "Click a control by its ref from the latest snapshot; returns the snapshot after.",
            schema: json!({"properties": {"ref": {"description": "A ref from browser_snapshot, like e3.", "type": "string"}}, "required": ["ref"], "type": "object"}),
            does: Does::ActsOutside,
        },
        Definition {
            name: "browser_type",
            description: "Type into a field (replacing its value) by ref; submit: press Enter / submit its form after.",
            schema: json!({"properties": {"ref": {"description": "A ref from browser_snapshot.", "type": "string"}, "submit": {"description": "Press Enter after typing.", "type": "boolean"}, "text": {"description": "What to type.", "type": "string"}}, "required": ["ref", "text"], "type": "object"}),
            does: Does::ActsOutside,
        },
        Definition {
            name: "browser_screenshot",
            description: "A screenshot of what the browser shows (PNG). Password and secret fields, token-shaped text and the tab's secret env values are boxed out; the reply says how many regions.",
            schema: json!({"properties": {}, "required": [], "type": "object"}),
            does: Does::ReadsOutside,
        },
        Definition {
            name: "browser_console",
            description: "What the page logged: console calls, uncaught errors, failed loads.",
            schema: json!({"properties": {"errors_only": {"description": "Only errors and warnings.", "type": "boolean"}}, "required": [], "type": "object"}),
            does: Does::ReadsOutside,
        },
        Definition {
            name: "browser_network",
            description: "The page's network requests (memory only, kept since it loaded): method, status, type, time and address, failed ones (errors, 4xx, 5xx) first. Credential headers and values are masked; bodies are never included. Give an id for one request's headers; browser_network_request gives its body (asked).",
            schema: json!({"properties": {"failed_only": {"description": "Only the requests that failed.", "type": "boolean"}, "filter": {"description": "Only requests whose address, method, status or type contains this.", "type": "string"}, "id": {"description": "One request's detail, by its #id from the list.", "type": "integer"}, "limit": {"description": "At most this many of each section, newest kept (default 100).", "type": "integer"}, "tab": {"description": "A browser tab's index from browser_tabs; the current one if left out.", "type": "integer"}}, "required": [], "type": "object"}),
            does: Does::ReadsOutside,
        },
        Definition {
            name: "browser_evaluate",
            description: "Run JavaScript in the page and return its value (await works). Script that names cookies or storage is asked first, once per origin (every time on a production-pinned tab); cookie values are masked in what it returns, and stored values too unless the origin's were allowed.",
            schema: json!({"properties": {"script": {"description": "An expression or statements; the last value is returned.", "type": "string"}}, "required": ["script"], "type": "object"}),
            does: Does::ActsOutside,
        },
        Definition {
            name: "browser_back",
            description: "Go back a page.",
            schema: json!({"properties": {}, "required": [], "type": "object"}),
            does: Does::ActsOutside,
        },
        Definition {
            name: "browser_reload",
            description: "Reload the page.",
            schema: json!({"properties": {}, "required": [], "type": "object"}),
            does: Does::ActsOutside,
        },
        Definition {
            name: "browser_tabs",
            description: "The browser's tabs: index, title and address; * marks the one the other tools act on.",
            schema: json!({"properties": {}, "required": [], "type": "object"}),
            does: Does::ReadsOutside,
        },
        Definition {
            name: "browser_tab_new",
            description: "Open a new tab (and a URL in it, if given); it becomes the one the tools act on.",
            schema: json!({"properties": {"url": {"description": "What to open, as typed in a browser. Optional.", "type": "string"}}, "required": [], "type": "object"}),
            does: Does::ActsOutside,
        },
        Definition {
            name: "browser_tab_select",
            description: "Switch to a tab by its index from browser_tabs; returns its snapshot.",
            schema: json!({"properties": {"index": {"description": "The tab's index.", "type": "integer"}}, "required": ["index"], "type": "object"}),
            does: Does::Shows,
        },
        Definition {
            name: "browser_tab_close",
            description: "Close a tab by its index from browser_tabs.",
            schema: json!({"properties": {"index": {"description": "The tab's index.", "type": "integer"}}, "required": ["index"], "type": "object"}),
            does: Does::Destroys,
        },
        Definition {
            name: "browser_wait",
            description: "Wait until the page shows something, then return its snapshot: a CSS selector present (or gone), a text visible (or gone), the address containing a text, the page loaded, or the network idle. Bounded: at most 30 s (default 10). Ends early when the page opens a dialog.",
            schema: json!({"properties": {"gone": {"description": "Wait for the selector or text to disappear instead.", "type": "boolean"}, "load": {"description": "Wait for the page's load to finish.", "type": "boolean"}, "network_idle": {"description": "Wait until no request has been in flight for half a second.", "type": "boolean"}, "selector": {"description": "A CSS selector; looked for through open shadow roots and same-origin frames.", "type": "string"}, "text": {"description": "Text to find on the page (exact, case-sensitive).", "type": "string"}, "timeout": {"description": "Seconds, at most 30 (default 10).", "type": "number"}, "url": {"description": "Wait until the page's address contains this (a navigation).", "type": "string"}}, "required": [], "type": "object"}),
            does: Does::ReadsOutside,
        },
        Definition {
            name: "browser_scroll",
            description: "Scroll the page, or a scrollable element by ref: a direction and amount, to an edge, or an element into view (ref alone). Returns where it is and the snapshot.",
            schema: json!({"properties": {"amount": {"description": "Pixels; most of a screen if left out.", "type": "number"}, "direction": {"description": "Which way.", "enum": ["up", "down", "left", "right"], "type": "string"}, "ref": {"description": "An element from browser_snapshot: scrolled into view, or scrolled itself with direction/to.", "type": "string"}, "to": {"description": "Scroll to an edge.", "enum": ["top", "bottom", "left", "right"], "type": "string"}}, "required": [], "type": "object"}),
            does: Does::ActsOutside,
        },
        Definition {
            name: "browser_hover",
            description: "Move the pointer over an element by ref, through the page's own pointer and mouse events (mouseover, mouseenter, mousemove), and return the snapshot — menus and tooltips that open on hover. CSS :hover styles don't apply: the events come from script, not the system.",
            schema: json!({"properties": {"ref": {"description": "A ref from browser_snapshot.", "type": "string"}}, "required": ["ref"], "type": "object"}),
            does: Does::ActsOutside,
        },
        Definition {
            name: "browser_press",
            description: "Press a key in the page — Enter, Escape, Tab, ArrowDown, Backspace, a character, or with modifiers like Control+a or Shift+Tab — on the focused element or a ref (focused first). Sent as the page's own keyboard events: Enter submits a field's form, Tab moves focus, a character is typed into a field; the page can tell them from a person's. Returns the snapshot.",
            schema: json!({"properties": {"key": {"description": "The key, as KeyboardEvent.key names it, with + for modifiers (Control, Shift, Alt, Meta).", "type": "string"}, "ref": {"description": "An element to focus first; the focused one if left out.", "type": "string"}}, "required": ["key"], "type": "object"}),
            does: Does::ActsOutside,
        },
        Definition {
            name: "browser_select",
            description: "Choose an option of a <select> by ref, by its value or its label; several for a multiple select. Returns the snapshot.",
            schema: json!({"properties": {"ref": {"description": "The select's ref from browser_snapshot.", "type": "string"}, "values": {"description": "The options' values or labels.", "items": {"type": "string"}, "type": "array"}}, "required": ["ref", "values"], "type": "object"}),
            does: Does::ActsOutside,
        },
        Definition {
            name: "browser_dialog",
            description: "The page's open alert, confirm or prompt: without arguments, what it says; with accept, answer it (OK or Cancel; text for a prompt) and return the snapshot after.",
            schema: json!({"properties": {"accept": {"description": "true for OK, false for Cancel.", "type": "boolean"}, "text": {"description": "A prompt's answer (with accept).", "type": "string"}}, "required": [], "type": "object"}),
            does: Does::ActsOutside,
        },
        Definition {
            name: "browser_cookies",
            description: "The page's cookies: name, domain, path, flags and expiry — never their values. HttpOnly cookies aren't listed (the page's own script can't read them either).",
            schema: json!({"properties": {}, "required": [], "type": "object"}),
            does: Does::ReadsOutside,
        },
        Definition {
            name: "browser_storage",
            description: "The page's localStorage and sessionStorage: their keys, and their sizes. values: true reads the values too — asked once for the page's origin until Overterm quits (every time on a tab pinned to production), and masked where they look secret.",
            schema: json!({"properties": {"key": {"description": "Only this key.", "type": "string"}, "kind": {"description": "One of the two; both if left out.", "enum": ["local", "session"], "type": "string"}, "values": {"description": "Read the values too (asked).", "type": "boolean"}}, "required": [], "type": "object"}),
            does: Does::ReadsOutside,
        },
        Definition {
            name: "browser_network_request",
            description: "One request of the page's network log by its #id from browser_network: its timing, its headers (credentials masked) and its request body — asked once per host until Overterm quits (every time on a tab pinned to production), then masked where it looks secret. Response bodies aren't recorded.",
            schema: json!({"properties": {"body": {"description": "Read the request body too (asked; default true). false: headers only, nothing asked.", "type": "boolean"}, "id": {"description": "The request's #id from browser_network.", "type": "integer"}, "tab": {"description": "A browser tab's index from browser_tabs; the current one if left out.", "type": "integer"}}, "required": ["id"], "type": "object"}),
            does: Does::ReadsOutside,
        },
        Definition {
            name: "browser_storage_set",
            description: "Set or remove a key in the page's localStorage or sessionStorage. Always asked first, naming the tab, the agent, the origin and the key.",
            schema: json!({"properties": {"key": {"description": "The key.", "type": "string"}, "kind": {"description": "Which storage.", "enum": ["local", "session"], "type": "string"}, "remove": {"description": "Remove the key instead.", "type": "boolean"}, "value": {"description": "The value to set; leave out with remove.", "type": "string"}}, "required": ["kind", "key"], "type": "object"}),
            does: Does::ActsOutside,
        },
    ]
}
