//! What a server says it can do, and what we say we can.

use std::path::Path;

use serde_json::{Value, json};

use crate::place::Encoding;
use crate::uri;

/// How a server wants to hear of an edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Sync {
    Nothing,
    /// The whole text each time.
    #[default]
    Whole,
    /// What changed.
    Changes,
}

/// A server's `capabilities`, as far as we use them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Abilities {
    pub(crate) encoding: Encoding,
    pub(crate) opens: bool,
    pub(crate) sync: Sync,
    pub(crate) saves: bool,
    pub(crate) save_has_text: bool,
    /// The letters after which it wants to be asked; nothing if it has no
    /// completion.
    pub(crate) completion: Option<Vec<String>>,
    /// The same, and those that matter while a signature is shown.
    pub(crate) signature: Option<(Vec<String>, Vec<String>)>,
    pub(crate) hover: bool,
    pub(crate) definition: bool,
    pub(crate) references: bool,
    pub(crate) symbols: bool,
    pub(crate) formatting: bool,
    pub(crate) folding: bool,
    pub(crate) rename: bool,
}

impl Abilities {
    pub(crate) fn read(value: &Value) -> Self {
        let has = |name: &str| value[name] == true || value[name].is_object();
        let letters = |value: &Value| {
            let letters = value.as_array().into_iter().flatten();
            letters.filter_map(Value::as_str).map(str::to_owned).collect::<Vec<_>>()
        };
        let kind = |value: &Value, otherwise: Sync| match value.as_u64() {
            Some(0) => Sync::Nothing,
            Some(1) => Sync::Whole,
            Some(2) => Sync::Changes,
            _ => otherwise,
        };
        let sync = &value["textDocumentSync"];
        let (opens, kind, saves) = match sync.is_object() {
            true => (
                sync["openClose"] == true,
                kind(&sync["change"], Sync::Nothing),
                sync["save"] == true || sync["save"].is_object(),
            ),
            // A number, or not said at all: the first servers had no words
            // for the rest.
            false => (true, kind(sync, Sync::Whole), true),
        };
        let completion = &value["completionProvider"];
        let signature = &value["signatureHelpProvider"];
        Self {
            encoding: match value["positionEncoding"].as_str() {
                Some("utf-8") => Encoding::Utf8,
                _ => Encoding::Utf16,
            },
            opens,
            sync: kind,
            saves,
            save_has_text: sync["save"]["includeText"] == true,
            completion: completion.is_object().then(|| letters(&completion["triggerCharacters"])),
            signature: signature.is_object().then(|| {
                let triggers = letters(&signature["triggerCharacters"]);
                (triggers, letters(&signature["retriggerCharacters"]))
            }),
            hover: has("hoverProvider"),
            definition: has("definitionProvider"),
            references: has("referencesProvider"),
            symbols: has("documentSymbolProvider"),
            formatting: has("documentFormattingProvider"),
            folding: has("foldingRangeProvider"),
            rename: has("renameProvider"),
        }
    }
}

impl Abilities {
    pub(crate) fn opens_completion(&self, typed: char) -> bool {
        self.completion.as_ref().is_some_and(|letters| has(letters, typed))
    }

    pub(crate) fn opens_signature(&self, typed: char, is_shown: bool) -> bool {
        let is_in = |(first, again): &(Vec<String>, Vec<String>)| {
            has(first, typed) || is_shown && has(again, typed)
        };
        self.signature.as_ref().is_some_and(is_in)
    }
}

fn has(letters: &[String], typed: char) -> bool {
    letters.iter().any(|letter| letter.chars().eq([typed]))
}

/// `initialize`'s params.
pub(crate) fn initialize(root: &Path, options: Option<Value>) -> Value {
    let uri = uri::of(root);
    let name = root.file_name().unwrap_or(root.as_os_str()).to_string_lossy();
    let mut params = json!({
        // It ends by itself when we are gone.
        "processId": std::process::id(),
        "clientInfo": {"name": "Overterm"},
        "locale": "en",
        "rootUri": uri,
        "rootPath": root.to_str(),
        "workspaceFolders": [{"uri": uri, "name": name}],
        "capabilities": ours(),
    });
    if let Some(options) = options {
        params["initializationOptions"] = options;
    }
    params
}

/// What this client can take. That it can resolve a completion isn't said:
/// servers then put the documentation and the other edits in the list itself.
/// Nor that it can make, move or delete files, nor edits it didn't ask for.
fn ours() -> Value {
    let words = json!(["markdown", "plaintext"]);
    json!({
        "general": {"positionEncodings": ["utf-8", "utf-16"]},
        "workspace": {
            "configuration": true,
            "workspaceFolders": true,
            "applyEdit": false,
            "workspaceEdit": {"documentChanges": true},
            // Servers then leave watching to the client: gopls watches nothing
            // itself, rust-analyzer stops its own watcher.
            "didChangeWatchedFiles": {"dynamicRegistration": true, "relativePatternSupport": true},
        },
        "window": {"workDoneProgress": false},
        "textDocument": {
            "synchronization": {
                "didSave": true,
                "willSave": false,
                "willSaveWaitUntil": false,
                "dynamicRegistration": false,
            },
            "completion": {
                "completionItem": {
                    "snippetSupport": true,
                    "documentationFormat": words,
                    "insertReplaceSupport": false,
                    "deprecatedSupport": false,
                },
                "contextSupport": true,
            },
            "hover": {"contentFormat": words},
            "signatureHelp": {
                "signatureInformation": {
                    "documentationFormat": words,
                    "parameterInformation": {"labelOffsetSupport": true},
                    "activeParameterSupport": true,
                },
                "contextSupport": true,
            },
            "definition": {"linkSupport": true},
            "references": {},
            "documentSymbol": {"hierarchicalDocumentSymbolSupport": true},
            "formatting": {},
            "rename": {"prepareSupport": false},
            // Whole lines only: a fold hides lines, never part of one.
            "foldingRange": {"lineFoldingOnly": true},
            "publishDiagnostics": {"relatedInformation": false, "versionSupport": true},
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_says_what_it_can_do_in_several_ways() {
        let gopls = Abilities::read(&json!({
            "textDocumentSync": {"openClose": true, "change": 2, "save": {}},
            "completionProvider": {"triggerCharacters": ["."]},
            "hoverProvider": true,
            "signatureHelpProvider": {"triggerCharacters": ["(", ","]},
            "definitionProvider": {"workDoneProgress": true},
            "renameProvider": {"prepareProvider": true},
            "referencesProvider": false,
        }));
        assert_eq!((gopls.opens, gopls.sync, gopls.saves), (true, Sync::Changes, true));
        assert!(!gopls.save_has_text);
        assert_eq!(gopls.completion, Some(vec![".".to_owned()]));
        assert!(gopls.hover && gopls.definition && gopls.rename);
        assert!(!gopls.references && !gopls.formatting);
        assert_eq!(gopls.encoding, Encoding::Utf16);

        let number = Abilities::read(&json!({"textDocumentSync": 1, "positionEncoding": "utf-8"}));
        assert_eq!((number.opens, number.sync, number.saves), (true, Sync::Whole, true));
        assert_eq!(number.encoding, Encoding::Utf8);

        let silent = Abilities::read(&json!({}));
        assert_eq!((silent.opens, silent.sync, silent.saves), (true, Sync::Whole, true));
        assert_eq!(silent.completion, None);

        let little = Abilities::read(&json!({"textDocumentSync": {"save": {"includeText": true}}}));
        assert_eq!((little.opens, little.sync, little.saves), (false, Sync::Nothing, true));
        assert!(little.save_has_text);
    }

    #[test]
    fn a_server_is_offered_utf_8_and_no_edits_of_its_own() {
        let root = std::env::current_dir().unwrap();
        let params = initialize(&root, None);
        let capabilities = &params["capabilities"];
        assert_eq!(capabilities["general"]["positionEncodings"], json!(["utf-8", "utf-16"]));
        assert_eq!(capabilities["workspace"]["applyEdit"], false);
        assert!(capabilities["workspace"]["workspaceEdit"]["resourceOperations"].is_null());
        assert_eq!(params["rootUri"], params["workspaceFolders"][0]["uri"]);
        assert!(params.get("initializationOptions").is_none());
        assert_eq!(initialize(&root, Some(json!({"a": 1})))["initializationOptions"]["a"], 1);
    }
}
