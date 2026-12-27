import Foundation

/// A setting's value as settings.json holds it.
package enum SettingValue: Equatable, Sendable {
    case bool(Bool)
    case int(Int)
    case double(Double)
    case string(String)
    /// A list of names, in order (`SettingKind.order`, `SettingKind.list`).
    case list([String])
    /// Named entries, each a few fields of its own (`SettingKind.entries`):
    /// `{ "a context": { "class": "production" } }`.
    case entries([String: [String: SettingValue]])
    /// A list of small objects, each a few text fields (`SettingKind.records`),
    /// inside an entry: a context's saved charts, `[{ "title": …, "query": … }]`.
    case records([[String: String]])

    /// From what JSONSerialization made of the file; nil for anything else
    /// (null, a list holding something other than strings, an object that
    /// isn't one of objects). A field that isn't a plain value is passed over.
    package init?(json: Any) {
        if let object = json as? [String: Any] {
            var entries: [String: [String: SettingValue]] = [:]
            for (name, raw) in object {
                guard let fields = raw as? [String: Any] else { return nil }
                var values: [String: SettingValue] = [:]
                for (field, rawValue) in fields {
                    guard let value = SettingValue(json: rawValue), value.entries == nil else { continue }
                    values[field] = value
                }
                entries[name] = values
            }
            self = .entries(entries)
            return
        }
        if let number = json as? NSNumber {
            if CFGetTypeID(number) == CFBooleanGetTypeID() {
                self = .bool(number.boolValue)
            } else if number.doubleValue == number.doubleValue.rounded(), abs(number.doubleValue) < 1e15 {
                self = .int(number.intValue)
            } else {
                self = .double(number.doubleValue)
            }
        } else if let string = json as? String {
            self = .string(string)
        } else if let array = json as? [Any], let strings = array as? [String] {
            self = .list(strings)
        } else if let array = json as? [Any], let objects = array as? [[String: Any]] {
            // Each object's fields as text: a number or a flag said as JSON says it,
            // so a typo in one is reported by the schema, never dropped silently.
            var records: [[String: String]] = []
            for object in objects {
                var record: [String: String] = [:]
                for (field, raw) in object {
                    if let text = raw as? String {
                        record[field] = text
                    } else if raw is NSNumber, let value = SettingValue(json: raw) {
                        record[field] = value.json
                    } else {
                        return nil
                    }
                }
                records.append(record)
            }
            self = .records(records)
        } else {
            return nil
        }
    }

    /// As a JSON value, written into settings.json.
    package var json: String {
        switch self {
        case .bool(let value): value ? "true" : "false"
        case .int(let value): String(value)
        case .double(let value): value == value.rounded() && abs(value) < 1e15 ? String(Int(value)) : String(format: "%g", value)
        case .string(let value):
            // A one-element array is JSONSerialization's way to escape a string.
            String(decoding: (try? JSONSerialization.data(withJSONObject: [value])) ?? Data("[\"\"]".utf8), as: UTF8.self)
                .dropFirst().dropLast().description
        case .list(let values):
            // On one line, so the file can still be edited in place.
            "[" + values.map { SettingValue.string($0).json }.joined(separator: ", ") + "]"
        case .entries:
            // On one line too, sorted, so the same entries write the same text.
            "{" + (members ?? []).map(\.json).joined(separator: ", ") + "}"
        case .records(let records):
            "["
                + records.map { record in
                    "{" + record.keys.sorted().map { SettingValue.string($0).json + ": " + SettingValue.string(record[$0]!).json }.joined(separator: ", ") + "}"
                }.joined(separator: ", ") + "]"
        }
    }

    /// A list's items or an object's entries, each as its JSON text and
    /// what tells it from the others (the item, the entry's name) — for a
    /// value a person wrote over several lines, written back one a line
    /// with the comments of those still there (`SettingsJSON.setting`).
    /// Nil for a plain value.
    package var members: [(name: String, json: String)]? {
        switch self {
        case .list(let values): return values.map { ($0, SettingValue.string($0).json) }
        case .entries(let entries):
            return entries.keys.sorted().map { name in
                let fields = entries[name]!.keys.sorted().map { SettingValue.string($0).json + ": " + entries[name]![$0]!.json }
                return (name, SettingValue.string(name).json + ": {" + fields.joined(separator: ", ") + "}")
            }
        default: return nil
        }
    }

    package var bool: Bool? { if case .bool(let value) = self { value } else { nil } }
    package var string: String? { if case .string(let value) = self { value } else { nil } }
    package var list: [String]? { if case .list(let value) = self { value } else { nil } }
    package var entries: [String: [String: SettingValue]]? { if case .entries(let value) = self { value } else { nil } }
    /// A list of objects; `[]` too (which reads as an empty list).
    package var records: [[String: String]]? {
        switch self {
        case .records(let value): value
        case .list(let value) where value.isEmpty: []
        default: nil
        }
    }
    package var number: Double? {
        switch self {
        case .int(let value): Double(value)
        case .double(let value): value
        default: nil
        }
    }
}

/// One choice of a setting that picks among fixed values.
package struct SettingOption: Sendable {
    package let value: String
    package let label: String
    /// For an `order`: the toggle that shows this one, if it can be hidden.
    package var toggle: String? = nil

    package init(value: String, label: String, toggle: String? = nil) {
        self.value = value
        self.label = label
        self.toggle = toggle
    }
}

/// What a setting is, and so how Settings shows it and what the file may hold.
package enum SettingKind: Sendable {
    case toggle
    case choice([SettingOption])
    /// A choice among values found at run time (installed fonts, themes).
    case dynamicChoice(SettingSource)
    case integer(ClosedRange<Int>, step: Int, unit: String)
    case number(ClosedRange<Double>, step: Double)
    case text(placeholder: String, monospaced: Bool)
    /// A colour, written `#rrggbb`; unset, the theme's.
    case color
    /// One key with its modifiers, recorded on the page and written as
    /// keybindings.json writes a key ("alt+space"): a system-wide hot key,
    /// so ⌘, ⌃ or ⌥ is in it.
    case shortcut
    /// A file's path (an image), picked in an open panel.
    case file(types: [String])
    /// Lines of text, one item each (a list in the file).
    case lines(placeholder: String)
    /// The options in an order of the user's: a list of their values.
    /// Names it doesn't know are passed over, and options it leaves out
    /// come last — so a file from another version still reads.
    case order([SettingOption])
    /// A list of the user's own: paths, names. Empty is none.
    case list(placeholder: String)
    /// Named entries — a context's own settings, say — each holding some
    /// of `fields`. A field that doesn't fit is reported and left out; the
    /// rest of the entry, and the other entries, still apply.
    case entries(SettingEntries)
    /// A list of small objects, each holding some of `fields` (`text` or
    /// `choice`), those marked `required` always — inside an entry only.
    case records([SettingField])
}

/// What a `SettingKind.entries` setting's entries are and may hold.
package struct SettingEntries: Sendable {
    /// What an entry is named by, for the page: "context".
    package let noun: String
    package let fields: [SettingField]
}

/// One field of an entry: its name in the file and what it may hold
/// (`toggle`, `choice`, `text` or `list`).
package struct SettingField: Sendable {
    package let name: String
    package let kind: SettingKind
    package var help: String? = nil
    /// A record's field it must hold (`SettingKind.records`).
    package var required = false

    package init(name: String, kind: SettingKind, help: String? = nil, required: Bool = false) {
        self.name = name
        self.kind = kind
        self.help = help
        self.required = required
    }
}

package enum SettingSource: Sendable {
    case monospacedFonts
    case themes
}

/// One line of settings.json: its key, where Settings shows it, its default.
/// A nil default means "unset": for Ghostty's settings, the user's own
/// Ghostty config decides.
package struct SettingSpec: Identifiable, Sendable {
    package let key: String
    package let section: SettingsSection
    package let group: String
    package let title: String
    package var help: String? = nil
    package let kind: SettingKind
    package let defaultValue: SettingValue?
    /// The Ghostty option this sets, written to the overrides file when set.
    package var ghostty: String? = nil
    /// Greyed out unless this toggle is on.
    package var requires: String? = nil
    /// A security setting — what makes something production, writable, or
    /// an agent's to change. Any agent can write settings.json, so a change
    /// made there outside the Settings page is held until a window's banner
    /// confirms it (`Settings.held`, D-7): `terraform.roots`,
    /// `terraform.productionPattern`, `terraform.productionAccounts`, the
    /// terraform it runs (`terraform.path`), `terraform.enabled` (off, the
    /// pane header over a production apply goes) and `terraform.agent*`
    /// when they come; Kubernetes' — its contexts,
    /// agents' access and writes, and the kubectl and helm it runs (a path
    /// in an agent's checkout would run outside any sandbox, with the
    /// user's kubeconfig).
    package var heldWhenEditedOutside = false
    /// The command `help`'s `%@` names: its title, and its key as bound now
    /// (`helpText`) — never a key written into the help, which went wrong
    /// the moment the command was rebound (SET-N4).
    package var helpCommand: (title: String, id: String)? = nil
    /// A `list` setting's only names: any other in the file is left out
    /// and said on the page (`fitted`), the rest still applies.
    package var allowedItems: [String]? = nil

    package var id: String { key }

    /// `help` as the page shows it: `%@` is the command it names with its
    /// key as bound now ("Zoom Editor (⇧⎋)"), its name alone while unbound.
    @MainActor
    package func helpText(keys: Keybindings = .shared) -> String? {
        guard let help, let command = helpCommand else { return help }
        return help.replacingOccurrences(of: "%@", with: KeyHints.help(command.title, command: command.id, keys: keys))
    }

    /// Whether `value` is one this setting can hold; nil when it can, else why not.
    package func problem(with value: SettingValue) -> String? {
        switch kind {
        case .toggle:
            return value.bool == nil ? "must be true or false" : nil
        case .choice(let options):
            guard let string = value.string, options.contains(where: { $0.value == string }) else {
                return "must be one of " + options.map { "\"\($0.value)\"" }.joined(separator: ", ")
            }
            return nil
        case .dynamicChoice, .text, .file:
            guard let string = value.string else { return "must be a string" }
            // One that doesn't compile would silently mark nothing.
            if key == "terraform.productionPattern", !string.isEmpty, (try? NSRegularExpression(pattern: string)) == nil {
                return "isn't a regular expression, so it marks nothing production"
            }
            return nil
        case .color:
            guard let text = value.string, SettingsColor.parse(text) != nil else { return "must be a colour like \"#1e90ff\"" }
            return nil
        case .shortcut:
            guard let text = value.string, let combo = KeyCombo(text), combo.command || combo.control || combo.option, combo.virtualKeyCode != nil else {
                return "must be a key with cmd, ctrl or alt, like \"alt+space\""
            }
            if ClipboardOptions.refusesHotKey(combo) { return "is a key every app needs (copy, paste, quit, switching apps…); pick another" }
            return nil
        case .order:
            return value.list == nil ? "must be a list of names, like [\"files\", \"git\"]" : nil
        case .lines:
            return value.list == nil ? "must be a list of strings, like [\"~/Projects/prod-* = Red Alert\"]" : nil
        case .list:
            return value.list == nil ? "must be a list of strings, like [\"a\", \"b\"]" : nil
        case .entries(let entries):
            return value.entries == nil ? "must be an object of \(entries.noun)s, like { \"name\": { … } }" : nil
        case .records(let fields):
            guard let records = value.records else {
                return "must be a list of objects, like [{ " + fields.map { "\"\($0.name)\": …" }.joined(separator: ", ") + " }]"
            }
            for (index, record) in records.enumerated() {
                let item = "item \(index + 1)"
                for name in record.keys.sorted() where !fields.contains(where: { $0.name == name }) {
                    return "\(item) has \"\(name)\", which isn't a field Overterm knows (" + fields.map(\.name).joined(separator: ", ") + ")"
                }
                for field in fields {
                    guard let text = record[field.name] else {
                        if field.required { return "\(item) has no \"\(field.name)\"" }
                        continue
                    }
                    if field.required, text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return "\(item)'s \"\(field.name)\" is empty" }
                    let probe = SettingSpec(key: key, section: section, group: group, title: title, kind: field.kind, defaultValue: nil)
                    if let problem = probe.problem(with: .string(text)) { return "\(item)'s \"\(field.name)\" \(problem)" }
                }
            }
            return nil
        case .integer(let range, _, _):
            guard case .int(let number) = value, range.contains(number) else {
                return "must be a whole number from \(range.lowerBound) to \(range.upperBound)"
            }
            return nil
        case .number(let range, _):
            guard let number = value.number, range.contains(number) else {
                return "must be a number from \(String(format: "%g", range.lowerBound)) to \(String(format: "%g", range.upperBound))"
            }
            return nil
        }
    }

    /// `value` with each entry's fields that don't fit left out, and why —
    /// for `entries`; anything else comes back as it is. A typo in one
    /// field must not drop a context's hand-set class with it.
    package func fitted(_ value: SettingValue) -> (value: SettingValue, problems: [String]) {
        if case .list = kind, let allowed = allowedItems, let items = value.list {
            let unknown = items.filter { !allowed.contains($0) }
            guard !unknown.isEmpty else { return (value, []) }
            let problems = unknown.map { "\"\(key)\": \"\($0)\" isn't one of the names it takes; it is ignored." }
            return (.list(items.filter(allowed.contains)), problems)
        }
        guard case .entries(let kind) = self.kind, let entries = value.entries else { return (value, []) }
        var kept: [String: [String: SettingValue]] = [:]
        var problems: [String] = []
        for name in entries.keys.sorted() {
            var fields: [String: SettingValue] = [:]
            for (field, fieldValue) in entries[name]!.sorted(by: { $0.key < $1.key }) {
                let place = "\"\(key)\" › \"\(name)\": \"\(field)\""
                guard let spec = kind.fields.first(where: { $0.name == field }) else {
                    problems.append("\(place) isn't a field Overterm knows; it is left as it is.")
                    continue
                }
                let probe = SettingSpec(key: key, section: section, group: group, title: title, kind: spec.kind, defaultValue: nil)
                if let problem = probe.problem(with: fieldValue) {
                    problems.append("\(place) \(problem); it is left out.")
                    continue
                }
                fields[field] = fieldValue
            }
            kept[name] = fields
        }
        return (.entries(kept), problems)
    }

    /// Searchable text: Settings' search matches the title, the help and the key.
    package func matches(_ query: String) -> Bool {
        let query = query.trimmingCharacters(in: .whitespaces).lowercased()
        guard !query.isEmpty else { return true }
        return searchFields.contains { $0.contains(query) }
    }

    /// What a search reads, lowercased: the title, the help, the key, its
    /// group and section (`SettingsSearchIndex` keeps them).
    package var searchFields: [String] {
        // The help as written, `%@` its command's name: never a key that may be rebound.
        let words = helpCommand.map { (help ?? "").replacingOccurrences(of: "%@", with: $0.title) } ?? help ?? ""
        return [title, words, key, group, section.title].map { $0.lowercased() }
    }
}

/// Every setting, in the order Settings shows them.
package enum SettingsSchema {
    /// An entries setting's fields, its feature's to say
    /// (`KubeContextSettings.fields`, `TerraformRootSettings.fields`): set
    /// at install (`OvertermFeatures`).
    package static func entryFields(_ key: String) -> [SettingField] {
        FeatureHooks.ensure()
        return entryFieldsStorage[key] ?? []
    }
    package nonisolated(unsafe) static var entryFieldsStorage: [String: [SettingField]] = [:]

    package static let all: [SettingSpec] =
        general + appearance + accessibility + terminal + agents + editor + browser + api + notes + database + docker + kubernetes + terraform + activity + disk + clipboard + notifications
        + updates

    package static let byKey: [String: SettingSpec] = Dictionary(uniqueKeysWithValues: all.map { ($0.key, $0) })

    /// The security settings: changed outside the page, held (`Settings.held`).
    package static let heldKeys: [String] = all.filter(\.heldWhenEditedOutside).map(\.key)

    package static func specs(in section: SettingsSection) -> [SettingSpec] { all.filter { $0.section == section } }

    private static let general: [SettingSpec] = [
        SettingSpec(
            key: "general.restoreTabs", section: .general, group: "Startup", title: "Reopen the last session's tabs",
            help: "Agent tabs resume their conversation.", kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "general.restoreScrollback", section: .general, group: "Startup", title: "…with each shell pane's text",
            help: "Saved when Overterm quits.", kind: .toggle, defaultValue: .bool(true), requires: "general.restoreTabs"),
        SettingSpec(
            key: "general.scrollbackLines", section: .general, group: "Startup", title: "Lines of text kept per pane",
            help: "The last lines of each shell pane, brought back at launch.", kind: .integer(100...20_000, step: 500, unit: "lines"),
            defaultValue: .int(2000), requires: "general.restoreScrollback"),
        SettingSpec(
            key: "general.newTabDirectory", section: .general, group: "Tabs", title: "New tabs open in",
            kind: .choice([.init(value: "current", label: "The current tab's folder"), .init(value: "home", label: "Home")]),
            defaultValue: .string("current")),
        SettingSpec(
            key: "general.confirmClose", section: .general, group: "Tabs", title: "Ask before closing",
            help: "Tabs, the window and quitting. A pane of a split asks only when something runs in it.",
            kind: .choice([
                .init(value: "always", label: "Always"), .init(value: "whenRunning", label: "Only when something is running"),
            ]), defaultValue: .string("always")),
        SettingSpec(
            key: "general.closeGrace", section: .general, group: "Tabs", title: "Keep a closed tab running for",
            help: "What runs in it goes on that long after Close Tab, and Reopen Closed Tab brings it back as it was. 0 ends it at once.",
            kind: .integer(0...300, step: 5, unit: "seconds"), defaultValue: .int(30)),
        SettingSpec(
            key: "general.usageChip", section: .general, group: "Usage", title: "Show the quota gauge in the tab strip",
            help: "What is left of the tightest limit any agent reports, at the right of the strip.", kind: .toggle,
            defaultValue: .bool(true)),
        SettingSpec(
            key: "general.usageAsk", section: .general, group: "Usage", title: "Ask the agents for fresh numbers",
            help:
                "Runs the agent's own usage command every ten minutes while Overterm is in front, so the pane says what that command says. Off, it shows the last figures the agent wrote down and how old they are.",
            kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "general.prInboxScope", section: .general, group: "Pull Requests", title: "The pull request inbox looks at",
            help:
                "What the inbox (View ▸ Git ▸ Pull Requests (Every Repository)) asks GitHub about, through gh: every repository you can see, only the repositories of the checkouts open in Overterm's windows, or only the organisations listed below. Review requests made of a team of yours count.",
            kind: .choice([
                .init(value: "all", label: "All of GitHub"), .init(value: "checkouts", label: "The open checkouts' repositories"),
                .init(value: "orgs", label: "The organisations listed"),
            ]), defaultValue: .string("all")),
        SettingSpec(
            key: "general.prInboxOrgs", section: .general, group: "Pull Requests", title: "Inbox organisations",
            help: "GitHub organisations (or users) the inbox looks at when it is limited to the organisations listed.",
            kind: .list(placeholder: "acme, acme-labs"), defaultValue: .list([])),
        SettingSpec(
            key: "general.usageCost", section: .general, group: "Usage", title: "Work out what it would have cost",
            help:
                "Prices the tokens in the agents' own logs at list API rates. An estimate of what the work would cost on the API — not your bill.",
            kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "general.usageWarnAt", section: .general, group: "Usage", title: "Notify when a limit is nearly used",
            help:
                "Once a window, when an agent's own figures say it is past this much. Never for a window that has started again since they were written, and the notification says how old they are.",
            kind: .choice([
                .init(value: "off", label: "Off"), .init(value: "80", label: "At 80%"), .init(value: "90", label: "At 90%"),
                .init(value: "95", label: "At 95%"),
            ]), defaultValue: .string("off"), heldWhenEditedOutside: true),
        SettingSpec(
            key: "general.usageDayBudget", section: .general, group: "Usage", title: "Budget a day",
            help:
                "Every agent together, at list API prices from their own logs — an estimate, not your bill. Past it, the tabs that spent today are marked and a notification says so, once a day. 0 is no budget.",
            kind: .integer(0...10_000, step: 5, unit: "$"), defaultValue: .int(0), heldWhenEditedOutside: true),
        SettingSpec(
            key: "general.usageTaskBudget", section: .general, group: "Usage", title: "Budget a task",
            help:
                "One agent session, over its last seven days, at list API prices — an estimate. Past it, its tab is marked and a notification says so, once a session. 0 is no budget.",
            kind: .integer(0...10_000, step: 1, unit: "$"), defaultValue: .int(0), heldWhenEditedOutside: true),
        SettingSpec(
            key: "general.usageBudgetStop", section: .general, group: "Usage", title: "Offer to stop an agent past its task budget",
            help:
                "Asks in its window whether to stop it; Stop Agent… then asks again, as Activity does, before anything is sent. Nothing is ever stopped without asking.",
            kind: .toggle, defaultValue: .bool(false), heldWhenEditedOutside: true),
        SettingSpec(
            key: "general.overgitCommits", section: .general, group: "Overgit", title: "Commits the panel reads",
            help: "How far back the history and its graph go. More is a longer read on a repository with a long history.",
            kind: .integer(50...2000, step: 50, unit: "commits"), defaultValue: .int(300)),
        SettingSpec(
            key: "general.overgitAllRefs", section: .general, group: "Overgit", title: "Graph every branch, not just this one",
            help: "Shows the commits of every branch and tag in the repository, so branches that have not been merged appear.",
            kind: .toggle, defaultValue: .bool(false)),
        SettingSpec(
            key: "general.tabPeekGesture", section: .general, group: "Tab Peek", title: "Peek at every tab with",
            help:
                "Swipe down to see every tab's terminal, keep going for the full grid, and swipe down again to close it. Esc and Tab Peek's key work whatever this says.",
            kind: .choice(TabPeekGesture.Fingers.allCases.map { .init(value: $0.rawValue, label: $0.name) }), defaultValue: .string("three")),
        SettingSpec(
            key: "general.sidebarOrder", section: .general, group: "Sidebar", title: "Panels in the rail",
            help: "Drag to reorder; tick to show. Right-click an icon in the rail to move or hide it there.",
            kind: .order(SidebarPanel.allCases.map { .init(value: $0.rawValue, label: $0.title, toggle: $0.toggleKey) }),
            defaultValue: .list(SidebarPanel.allCases.map(\.rawValue))),
        SettingSpec(
            key: "general.sidebarStartPanel", section: .general, group: "Sidebar", title: "A new window opens on",
            help: "The panel the sidebar shows in a new window, or whichever was open last.",
            kind: .choice([.init(value: "last", label: "The last one open")] + SidebarPanel.allCases.map { .init(value: $0.rawValue, label: $0.title) }),
            defaultValue: .string("last")),
        SettingSpec(
            key: "general.railTogglesPanel", section: .general, group: "Sidebar", title: "Pressing the shown panel's icon hides the panel",
            help:
                "The rail stays; pressing the icon again, or another one, shows a panel. The panel's own key does the same while the keyboard is in it. %@ still hides the whole sidebar.",
            kind: .toggle, defaultValue: .bool(true), helpCommand: ("Toggle Sidebar", "sidebar.toggle")),
        SettingSpec(
            key: "general.sidebarRail", section: .general, group: "Sidebar", title: "Rail icons",
            help: "Compact: smaller icons and a narrower rail, which leaves the panel more room.",
            kind: .choice([.init(value: "regular", label: "Regular"), .init(value: "compact", label: "Compact")]),
            defaultValue: .string("regular")),
        SettingSpec(
            key: "general.sessions", section: .general, group: "Sidebar", title: "Agent sessions in the sidebar",
            help: "Every Claude Code and opencode conversation run in the repository, to resume. Off: no panel, and nothing reads Claude's transcripts or opencode's database for it.",
            kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "general.snippets", section: .general, group: "Sidebar", title: "Snippets",
            help: "Commands you keep, in the sidebar and the Command Palette. Off: neither shows them; snippets.json is kept as it is.",
            kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "general.verticalTabs", section: .general, group: "Sidebar", title: "Vertical tab list",
            help:
                "A Tabs panel in the sidebar: the window's tabs down a column by island, each with its agent's state, branch, pull request, ports and what it last asked. The tab strip stays as it is.",
            kind: .toggle, defaultValue: .bool(false)),
        // The menu bar item (`MenuBarItem`): kept in a block of its own.
        SettingSpec(
            key: "general.menuBarItem", section: .general, group: "Menu Bar", title: "Show Overterm in the menu bar",
            help:
                "Its menu says what needs you, this Mac's CPU, memory and disk, the agents' work and quota, and whether the clipboard history is on. The figures ticked below show whenever the item does.",
            kind: .choice([
                .init(value: "whileNeeded", label: "Only while something needs you"), .init(value: "always", label: "Always"),
                .init(value: "never", label: "Never"),
            ]), defaultValue: .string("whileNeeded")),
        SettingSpec(
            key: "general.menuBarCPU", section: .general, group: "Menu Bar", title: "CPU beside the icon",
            help: "How busy the Mac is, read every 5 seconds while it shows — a few counters, nothing walked.", kind: .toggle,
            defaultValue: .bool(false)),
        SettingSpec(
            key: "general.menuBarMemory", section: .general, group: "Menu Bar", title: "Memory used beside the icon",
            help: "As Activity Monitor counts Memory Used.", kind: .toggle, defaultValue: .bool(false)),
        SettingSpec(
            key: "general.menuBarDisk", section: .general, group: "Menu Bar", title: "Disk available beside the icon",
            help: "The home volume's free space, read once a minute while it shows.", kind: .toggle, defaultValue: .bool(false)),
        SettingSpec(
            key: "general.menuBarUsage", section: .general, group: "Menu Bar", title: "The quota gauge beside the icon",
            help:
                "The tightest limit any agent reports, as the strip's gauge shows it; once its figures are an hour old, their age beside it.",
            kind: .toggle, defaultValue: .bool(false)),
        SettingSpec(
            key: "general.menuBarWorking", section: .general, group: "Menu Bar", title: "Agents working beside the icon",
            help: "How many tabs' agents are in a turn now.", kind: .toggle, defaultValue: .bool(false)),
        // Onboarding D-11: the Start card and the tips, one switch; What's
        // New is updates.whatsNew's. Not held: a tip is no security setting.
        SettingSpec(
            key: "general.tips", section: .general, group: "Help", title: "Getting started and tips",
            help:
                "A list in the sidebar on a new install, and a tip the first time something comes up. Help ▸ Getting Started opens the list any time.",
            kind: .toggle, defaultValue: .bool(true)),
    ]

    private static let appearance: [SettingSpec] = [
        SettingSpec(
            key: "appearance.fontFamily", section: .appearance, group: "Text", title: "Font",
            kind: .dynamicChoice(.monospacedFonts), defaultValue: nil, ghostty: "font-family"),
        SettingSpec(
            key: "appearance.fontSize", section: .appearance, group: "Text", title: "Size",
            kind: .integer(8...32, step: 1, unit: "pt"), defaultValue: nil, ghostty: "font-size"),
        SettingSpec(
            key: "appearance.fontThicken", section: .appearance, group: "Text", title: "Thicker strokes",
            help: "Draws text a little bolder, as some prefer on light backgrounds.", kind: .toggle, defaultValue: nil,
            ghostty: "font-thicken"),
        SettingSpec(
            key: "appearance.ligatures", section: .appearance, group: "Text", title: "Ligatures",
            help: "Joins characters a font draws as one (=>, !=, ->). Off, every character stands alone.",
            kind: .toggle, defaultValue: nil, ghostty: "font-feature"),
        SettingSpec(
            key: "appearance.lineHeight", section: .appearance, group: "Text", title: "Line height",
            help: "More or less room between lines, from the font's own.",
            kind: .integer(-20...100, step: 5, unit: "%"), defaultValue: nil, ghostty: "adjust-cell-height"),
        SettingSpec(
            key: "appearance.letterSpacing", section: .appearance, group: "Text", title: "Letter spacing",
            kind: .integer(-20...50, step: 5, unit: "%"), defaultValue: nil, ghostty: "adjust-cell-width"),
        SettingSpec(
            key: "appearance.minimumContrast", section: .appearance, group: "Colours", title: "Minimum contrast",
            help: "Text drawn too faint for its background is lifted to this contrast (1 leaves it; 4.5 is WCAG's for text).",
            kind: .number(1...7, step: 0.5), defaultValue: nil, ghostty: "minimum-contrast"),
        SettingSpec(
            key: "appearance.boldIsBright", section: .appearance, group: "Colours", title: "Bold text in bright colours",
            kind: .toggle, defaultValue: nil, ghostty: "bold-color"),
        SettingSpec(
            key: "appearance.cursorColor", section: .appearance, group: "Colours", title: "Cursor colour",
            kind: .color, defaultValue: nil, ghostty: "cursor-color"),
        SettingSpec(
            key: "appearance.selectionBackground", section: .appearance, group: "Colours", title: "Selection",
            kind: .color, defaultValue: nil, ghostty: "selection-background"),
        SettingSpec(
            key: "appearance.selectionForeground", section: .appearance, group: "Colours", title: "Selected text",
            kind: .color, defaultValue: nil, ghostty: "selection-foreground"),
        SettingSpec(
            key: "appearance.folderThemes", section: .themes, group: "Colours", title: "Themes by folder",
            help: "A theme for the tabs working in a folder, one rule a line: `~/Projects/prod-* = Red Alert`. A group's own theme (its menu ▸ Terminal Theme) comes first.",
            kind: .lines(placeholder: "~/Projects/prod-* = Red Alert"), defaultValue: nil),
        SettingSpec(
            key: "appearance.theme", section: .themes, group: "Colours", title: "Theme",
            help: "The terminal and everything around it change at once.",
            kind: .dynamicChoice(.themes), defaultValue: nil, ghostty: "theme"),
        SettingSpec(
            key: "appearance.followSystemAppearance", section: .themes, group: "Colours",
            title: "Follow macOS between a light and a dark theme",
            help: "Ghostty switches as the system does — no relaunch, and no reading a dark theme in daylight.",
            // All three write the one `theme` option (Settings.themeLines);
            // naming it here is also what tells the window to rewrite the
            // overrides file when one of them changes.
            kind: .toggle, defaultValue: nil, ghostty: "theme"),
        SettingSpec(
            key: "appearance.themeLight", section: .themes, group: "Colours", title: "Light theme",
            help: "Used while macOS is light, and only while the setting above is on.", kind: .dynamicChoice(.themes),
            defaultValue: nil, ghostty: "theme", requires: "appearance.followSystemAppearance"),
        SettingSpec(
            key: "appearance.windowPadding", section: .appearance, group: "Window", title: "Padding around the text",
            kind: .integer(0...40, step: 2, unit: "pt"), defaultValue: nil, ghostty: "window-padding"),
        SettingSpec(
            key: "appearance.accent", section: .appearance, group: "Interface", title: "Accent colour",
            help: "Selections, the tab you are on, links and buttons. The terminal's own blue, macOS's accent, or one of these.",
            kind: .choice(ChromeAccent.allCases.map { .init(value: $0.rawValue, label: $0.label) }), defaultValue: .string("overterm")),
        SettingSpec(
            key: "appearance.density", section: .appearance, group: "Interface", title: "Density",
            help: "How much room the strip, the pane headers and the lists take.",
            kind: .choice(ChromeMetrics.Density.allCases.map { .init(value: $0.rawValue, label: $0.label) }), defaultValue: .string("regular")),
        SettingSpec(
            key: "appearance.interfaceScale", section: .appearance, group: "Interface", title: "Interface text size",
            help: "The text around the terminal — tabs, panels, lists — apart from the terminal's own font.",
            kind: .integer(80...140, step: 5, unit: "%"), defaultValue: .int(100)),
        SettingSpec(
            key: "appearance.cardGap", section: .appearance, group: "Interface", title: "Space between cards",
            help: "0 puts the panels edge to edge.", kind: .integer(0...24, step: 2, unit: "pt"), defaultValue: .int(10)),
        SettingSpec(
            key: "appearance.cardRadius", section: .appearance, group: "Interface", title: "Card corners",
            kind: .integer(0...20, step: 2, unit: "pt"), defaultValue: .int(10)),
        SettingSpec(
            key: "appearance.paneHeaders", section: .appearance, group: "Interface", title: "Pane headers",
            help:
                "The bar over each terminal: what runs there, its ports, split and close. A tab of one pane can go without. On hover, it comes over the terminal while the pointer is at the pane's top; a warning in it keeps it there.",
            kind: .choice([.init(value: "always", label: "Always"), .init(value: "hover", label: "On hover"), .init(value: "whenSplit", label: "Only when a tab is split")]),
            defaultValue: .string("always")),
        SettingSpec(
            key: "appearance.tabWidth", section: .appearance, group: "Tabs", title: "Tab width",
            kind: .choice(ChromeMetrics.TabWidth.allCases.map { .init(value: $0.rawValue, label: $0.label) }), defaultValue: .string("regular")),
        SettingSpec(
            key: "appearance.tabClose", section: .appearance, group: "Tabs", title: "Close button",
            kind: .choice([.init(value: "hover", label: "On the selected tab and under the pointer"), .init(value: "always", label: "On every tab")]),
            defaultValue: .string("hover")),
        SettingSpec(
            key: "appearance.tabIcons", section: .appearance, group: "Tabs", title: "Tab icons",
            help: "Off, a tab shows its badge only when it has news — waiting, finished, failed.", kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "appearance.tabQuestion", section: .appearance, group: "Tabs", title: "Show what a waiting tab asks",
            help: "Its question in place of its title, until answered. Never in Presentation Mode.", kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "appearance.stripPullRequest", section: .appearance, group: "Toolbar", title: "Pull request",
            help: "The checkout's open pull request and its checks. Right-click a button at the strip's end to hide it there.", kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "appearance.stripBranchNote", section: .appearance, group: "Toolbar", title: "Branch note",
            help: "The note of the branch in the vault, when there is one. Right-click a button at the strip's end to hide it there.", kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "appearance.stripBrowser", section: .appearance, group: "Toolbar", title: "Browser",
            help: "The globe that opens the browser column. Right-click a button at the strip's end to hide it there.", kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "appearance.stripSimulator", section: .appearance, group: "Toolbar", title: "Simulator",
            help: "The phone that opens the simulator. Right-click a button at the strip's end to hide it there.", kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "appearance.stripChanges", section: .appearance, group: "Toolbar", title: "Changes",
            help: "The ± count of the checkout's changes, which opens the Changes pane. Right-click a button at the strip's end to hide it there.", kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "appearance.backgroundOpacity", section: .appearance, group: "Window", title: "Opacity",
            help: "Below 1, the desktop shows through the whole window — the terminal, the cards and the strip alike.",
            kind: .number(0.3...1, step: 0.05), defaultValue: .double(1), ghostty: "background-opacity"),
        SettingSpec(
            key: "appearance.backgroundBlur", section: .appearance, group: "Window", title: "Blur what shows through",
            kind: .toggle, defaultValue: .bool(true), ghostty: "background-blur", requires: "appearance.backgroundOpacity"),
        SettingSpec(
            key: "appearance.backgroundImage", section: .appearance, group: "Window", title: "Background image",
            help: "Drawn behind the text of every terminal.",
            kind: .file(types: ["png", "jpg", "jpeg"]), defaultValue: nil, ghostty: "background-image"),
        SettingSpec(
            key: "appearance.backgroundImageOpacity", section: .appearance, group: "Window", title: "Image opacity",
            kind: .number(0.05...1, step: 0.05), defaultValue: .double(0.25), ghostty: "background-image-opacity",
            requires: "appearance.backgroundImage"),
        SettingSpec(
            key: "appearance.backgroundImageFit", section: .appearance, group: "Window", title: "Image fit",
            kind: .choice([
                .init(value: "cover", label: "Fill"), .init(value: "contain", label: "Fit"), .init(value: "stretch", label: "Stretch"),
                .init(value: "none", label: "Actual size"),
            ]), defaultValue: .string("cover"), ghostty: "background-image-fit", requires: "appearance.backgroundImage"),
        SettingSpec(
            key: "appearance.cursorStyle", section: .appearance, group: "Window", title: "Cursor",
            kind: .choice([.init(value: "block", label: "Block"), .init(value: "bar", label: "Bar"), .init(value: "underline", label: "Underline")]),
            defaultValue: nil, ghostty: "cursor-style"),
        SettingSpec(
            key: "appearance.cursorBlink", section: .appearance, group: "Window", title: "Blinking cursor", kind: .toggle,
            defaultValue: nil, ghostty: "cursor-style-blink"),
        SettingSpec(
            key: "appearance.unfocusedPaneDim", section: .appearance, group: "Window", title: "Dim the panes without the keyboard",
            kind: .number(0...0.7, step: 0.05), defaultValue: .double(0.35)),
    ]

    /// Settings ▸ Accessibility (A11Y-N1): each follows macOS unless set,
    /// so nothing changes for anyone who leaves them (`AccessibilityOptions`).
    private static let accessibility: [SettingSpec] = [
        SettingSpec(
            key: "accessibility.motion", section: .accessibility, group: "Display", title: "Motion",
            help: "Columns opening, Tab Peek, the status loops. Reduced, a change lands in one step — in Overterm alone, whatever macOS's Reduce Motion says.",
            kind: .choice(AccessibilityOptions.MotionChoice.allCases.map { .init(value: $0.rawValue, label: $0.label) }),
            defaultValue: .string("system")),
        SettingSpec(
            key: "accessibility.contrast", section: .accessibility, group: "Display", title: "Interface contrast",
            help: "High draws the labels around the terminal to 7:1 and the hairlines heavier, over a faint colour scheme too. The terminal's own text is Appearance ▸ Minimum contrast.",
            kind: .choice(AccessibilityOptions.ContrastChoice.allCases.map { .init(value: $0.rawValue, label: $0.label) }),
            defaultValue: .string("system")),
        SettingSpec(
            key: "accessibility.statusShapes", section: .accessibility, group: "Display", title: "Status shapes",
            help: "A check, a cross or a ring in a status dot besides its colour. Always, whatever macOS's Differentiate Without Colour says.",
            kind: .choice(AccessibilityOptions.ShapesChoice.allCases.map { .init(value: $0.rawValue, label: $0.label) }),
            defaultValue: .string("system")),
        SettingSpec(
            key: "accessibility.announceAgents", section: .accessibility, group: "VoiceOver", title: "Announce agents",
            help: "While VoiceOver runs, a tab whose agent needs you, or that failed, is said aloud.",
            kind: .toggle, defaultValue: .bool(true)),
    ]

    private static let terminal: [SettingSpec] = [
        SettingSpec(
            key: "terminal.optionAsAlt", section: .terminal, group: "Keyboard", title: "Option key acts as Alt",
            help: "For Emacs, readline's word movement, and others that read Meta. Off types ⌥'s characters (ş, ç, ğ…).",
            kind: .choice([
                .init(value: "false", label: "Off"), .init(value: "true", label: "Both"), .init(value: "left", label: "Left ⌥ only"),
                .init(value: "right", label: "Right ⌥ only"),
            ]), defaultValue: nil, ghostty: "macos-option-as-alt"),
        SettingSpec(
            key: "terminal.copyOnSelect", section: .terminal, group: "Mouse", title: "Copy what you select",
            kind: .choice([.init(value: "false", label: "Off"), .init(value: "clipboard", label: "To the clipboard")]),
            defaultValue: nil, ghostty: "copy-on-select"),
        SettingSpec(
            key: "terminal.hideMouseWhileTyping", section: .terminal, group: "Mouse", title: "Hide the pointer while typing",
            kind: .toggle, defaultValue: nil, ghostty: "mouse-hide-while-typing"),
        SettingSpec(
            key: "terminal.scrollbackMegabytes", section: .terminal, group: "Scrollback", title: "Scrollback per pane",
            help: "How much output a pane keeps to scroll back through.", kind: .integer(1...500, step: 10, unit: "MB"),
            defaultValue: nil, ghostty: "scrollback-limit"),
        SettingSpec(
            key: "terminal.clipboardRead", section: .terminal, group: "Clipboard", title: "A program reading the clipboard",
            help: "OSC 52, as remote editors use. Asking shows what it would get first.",
            kind: .choice([.init(value: "ask", label: "Asks first"), .init(value: "allow", label: "Is allowed"), .init(value: "deny", label: "Is refused")]),
            defaultValue: nil, ghostty: "clipboard-read"),
        SettingSpec(
            key: "terminal.pasteProtection", section: .terminal, group: "Clipboard", title: "Ask before pasting text that could run commands",
            kind: .toggle, defaultValue: nil, ghostty: "clipboard-paste-protection"),
        SettingSpec(
            key: "terminal.secureKeyboardEntry", section: .terminal, group: "Keyboard", title: "Secure Keyboard Entry",
            help:
                "Keeps other apps from reading what you type into a pane, while Overterm is in front. On at a password prompt whatever this says; a lock in the pane's header shows when.",
            kind: .toggle, defaultValue: .bool(false)),
        SettingSpec(
            key: ShellIntegrationFeatures.sshEnvKey, section: .terminal, group: "SSH", title: "Fall back to xterm-256color over ssh",
            help:
                "ssh in a pane runs through Ghostty's +ssh: TERM becomes xterm-256color on the host unless Ghostty's terminfo is there, and COLORTERM, TERM_PROGRAM and TERM_PROGRAM_VERSION are sent if its sshd accepts them. Unset, your Ghostty config decides (Ghostty's default is off). New panes only.",
            kind: .toggle, defaultValue: nil, ghostty: Settings.shellFeaturesOption),
        SettingSpec(
            key: ShellIntegrationFeatures.sshTerminfoKey, section: .terminal, group: "SSH", title: "Install Ghostty's terminfo on hosts you ssh to",
            help:
                "At the first connection to a host, writes the xterm-ghostty terminfo entry into ~/.terminfo on that host with its tic, so TERM stays xterm-ghostty there. Each host is remembered in ~/.local/state/ghostty/ssh_cache (ghostty +ssh-cache lists or forgets them). Unset, your Ghostty config decides (Ghostty's default is off). New panes only.",
            kind: .toggle, defaultValue: nil, ghostty: Settings.shellFeaturesOption),
        SettingSpec(
            key: "terminal.bell", section: .terminal, group: "Bell", title: "A program ringing the bell",
            help: "Marks its tab as waiting for you when you aren't looking at it, and sounds when you are.",
            kind: .choice([
                .init(value: "both", label: "Marks the tab and sounds"), .init(value: "mark", label: "Marks the tab"),
                .init(value: "sound", label: "Sounds"), .init(value: "off", label: "Does nothing"),
            ]), defaultValue: .string("both")),
    ]

    /// What each agent's arguments field says: where they go, and what
    /// Overterm adds to that agent's launch (`AgentLaunch`).
    package static func argumentsHelp(_ agent: Agent) -> String {
        switch agent {
        case .claude:
            "Added wherever the agent starts or picks up again: New Claude Tab, New Codex Tab, New Task, tabs reopened at launch, and Sessions' resume. Overterm's tools (the browser, API client, notes…) come with --mcp-config."
        case .codex:
            "Overterm's tools come as -c mcp_servers overrides for that launch; the token stays in the pane's environment. Codex has no per-command deny: Terraform's guard can't hold it back."
        case .opencode:
            "Overterm's tools come in OPENCODE_CONFIG_CONTENT for that launch, merged over your config; Terraform's guard in OPENCODE_PERMISSION. opencode says nothing when it waits: Overterm reads its permission dialog off a pane you aren't looking at."
        case .pi:
            "pi has no MCP, by design: Overterm's tools aren't offered to it. Overterm loads a small extension (-e) that tells the tab when pi is done. pi asks before nothing, so Terraform's guard can't hold it back."
        case .gemini:
            "Overterm's tools and Gemini's own notifications come in a system-defaults file of Overterm's (GEMINI_CLI_SYSTEM_DEFAULTS_PATH) — not where a real one is installed. Terraform's guard is an --admin-policy file."
        }
    }

    /// What each policy profile's toggle says (ERA-N6).
    package static func policyHelp(_ profile: AgentPolicyProfile) -> String {
        let what: String
        switch profile {
        case .productionClusterWrites:
            what =
                "kubectl's writes (apply, create, delete, edit, patch, scale, rollout restart, exec, cp…) and helm's (install, upgrade, uninstall, rollback…), when the agent's kubectl reaches a context you marked production (Kubernetes ▸ Contexts, class): its tab pinned to one, else your kubeconfig's current context — with one marked and the kubeconfig not read yet, it is denied. Nothing marked, nothing is denied. Off with Kubernetes. A --context naming production from a pane that reaches another isn't caught."
        case .forcePush: what = "git push with --force, -f, --force-with-lease or a +refspec."
        case .pullRequestMerge: what = "gh pr merge, and gh api calls to a pull request's merge endpoint or GraphQL's mergePullRequest."
        case .dockerPrune: what = "docker system prune, docker volume prune and docker image prune."
        }
        return what
            + " Claude Code gets --disallowedTools rules for that launch only, opencode OPENCODE_PERMISSION deny rules, Gemini CLI an --admin-policy file; nothing is written to their settings. Codex and pi have no per-command deny: their pane says \"not guarded\". "
            + AgentPolicy.seatBelt
    }

    private static let agents: [SettingSpec] =
        []
        + Agent.allCases.map { agent in
            SettingSpec(
                key: agent.argumentsKey, section: .agents, group: "Arguments", title: agent.name, help: argumentsHelp(agent),
                kind: .text(placeholder: agent.argumentsPlaceholder, monospaced: true), defaultValue: .string(""))
        }
        // ERA-N6: how each agent asks, picked — never a mode that skips every permission.
        + Agent.allCases.filter { !$0.permissionModes.isEmpty }.map { agent in
            SettingSpec(
                key: agent.permissionModeKey, section: .agents, group: "Permission mode", title: agent.name,
                help:
                    "What \(agent.productName) is started with wherever it starts or picks up again, before the arguments above; New Task can pick another for one task. No mode that skips every permission is offered (--dangerously-skip-permissions, --yolo, bypassing approvals and the sandbox). opencode's permissions are its own config's; pi asks before nothing.",
                kind: .choice(agent.permissionModes.map { .init(value: $0.value, label: $0.label) }),
                defaultValue: .string(AgentPermissionMode.defaultValue), heldWhenEditedOutside: true)
        }
        // ERA-N6: the policy profiles, denied at an agent's launch.
        + AgentPolicyProfile.allCases.map { profile in
            SettingSpec(
                key: profile.settingKey, section: .agents, group: "Denied at launch", title: "Deny agents \(profile.title)",
                help: policyHelp(profile), kind: .toggle, defaultValue: .bool(true), heldWhenEditedOutside: true)
        } + [
            SettingSpec(
                key: "agents.newTaskAgent", section: .agents, group: "New Task", title: "Starts",
                kind: .choice(Agent.allCases.map { .init(value: $0.rawValue, label: $0.name) } + [.init(value: "shell", label: "A shell only")]),
                defaultValue: .string(Agent.claude.rawValue)),
            SettingSpec(
                key: "agents.worktreeLocation", section: .agents, group: "New Task", title: "Worktrees go",
                help: "Inside the repository, .worktrees/ is added to its local exclude file (.git/info/exclude) — no tracked file changes.",
                kind: .choice([
                    .init(value: "sibling", label: "Next to the repository — repo-wt-branch"),
                    .init(value: "inside", label: "Inside it — repo/.worktrees/branch"),
                ]), defaultValue: .string("sibling")),
            SettingSpec(
                key: "agents.cloneDependencies", section: .agents, group: "New Task", title: "Clone dependencies into a new worktree",
                help:
                    "New Task's Clone Dependencies starts ticked: once the worktree is made, the repository's dependency folders — node_modules, .venv, Pods… by Disk's rules, only those git ignores in both — are cloned into it on APFS, taking no space until they change. Never a copy, never over a folder the worktree has, never across volumes.",
                kind: .toggle, defaultValue: .bool(true)),
            SettingSpec(
                key: "agents.gitAccess", section: .agents, group: "Tools", title: "Agents can read git and GitHub",
                help:
                    "Agents started from Overterm can ask where their checkout's task stands — branch, base, ahead/behind, the pull request, its CI and review threads — read its conversation and a failed check's log, and see the repository's other worktrees — branch, ahead/behind, how many files changed, what their agents said —, through MCP (git_task_status, pr_threads, ci_failed_log, git_worktrees): read only, masked and capped; what people wrote on GitHub comes as data.",
                kind: .toggle, defaultValue: .bool(true), heldWhenEditedOutside: true),
            SettingSpec(
                key: "agents.worktreeFileNames", section: .agents, group: "Tools", title: "…and the names of the files other worktrees changed",
                help:
                    "git_worktrees adds the names of the files each other worktree changed — its branch's against the base and the uncommitted — at most 50 a worktree. Never a file's content.",
                kind: .toggle, defaultValue: .bool(false), heldWhenEditedOutside: true),
            SettingSpec(
                key: "agents.coordination", section: .agents, group: "Tools", title: "Agents can set a status line and ask you questions",
                help:
                    "Through MCP: set_status shows one line an agent writes about what it is doing on its card in the Agents overview and in its tab's tooltip, labelled as its words; ask_user puts a question with two to four choices in the Inbox (or on the tab's sheet when you are looking at it), names the tab and agent that asks, and returns the choice you press — Not Now answers nothing, and an unanswered question ends after ten minutes. request_action hands work back to you as an Inbox card in Overterm's own words — a Terraform root's Init or Plan, freeing a port, stopping what agents left running — and its button only opens that page's own flow, where you press the real button; at most two wait a pane.",
                kind: .toggle, defaultValue: .bool(true), heldWhenEditedOutside: true),
            SettingSpec(
                key: "agents.openInFront", section: .agents, group: "Tools", title: "Agents can open a file or a review for you",
                help:
                    "Through MCP: ui_open_file opens a file of the agent's own checkout at a line in the editor, ui_open_review a review tab of that checkout — its branch against the base, what isn't committed, a range, or a pull request. Neither ever takes the keyboard or changes the selected tab: with its window in front and its tab the one you are looking at, a file opens in the editor beside the terminal and a review joins the strip unshown; anywhere else — another app, another tab, a page over the window, you typing in the editor — it waits as an Inbox card with the tab marked, and Open does it then. Only files inside the checkout (symlinks that lead out refused); at most six a minute from one pane. Nothing is read or written for the agent.",
                kind: .toggle, defaultValue: .bool(true), heldWhenEditedOutside: true),
            SettingSpec(
                key: AgentTaskProposal.settingKey, section: .agents, group: "Tools", title: "Agents can propose a new task",
                help:
                    "Through MCP: task_start proposes a second agent on a new worktree — a branch, where it starts, which agent and what it is to do. It starts nothing: a card names the tab and agent asking and shows the text as its own words, and Open New Task… opens the sheet filled in, where you change what you like and press Create. The agent can't choose the permission mode, arguments, setup or isolation; a sandboxed one's task starts sandboxed too. An agent started this way can't propose another; one proposal waits a pane, three such tasks at most are open, and one you decline isn't asked again. The two agents have no way to reach each other.",
                kind: .toggle, defaultValue: .bool(false), heldWhenEditedOutside: true),
            SettingSpec(
                key: AgentToolGate.settingKey, section: .agents, group: "Tools", title: "Agent tools always allowed",
                help:
                    "The browser's and the simulator's agent tools that act — navigate, click, type, press, evaluate, back, reload, scroll, hover, select, answer a dialog, open or close a tab; sim_open_url, sim_terminate, sim_tap, sim_type — ask before each call: Allow (that call), Allow for This Session (that tool, that pane, until Overterm quits), Always Allow (that tool, from any agent: added here), Deny. A tool listed here runs without asking; the browser's hosts and the simulator's guards still apply. Remove one to be asked again. Names other than those tools are ignored.",
                kind: .list(placeholder: "browser_click"), defaultValue: .list([]), heldWhenEditedOutside: true, allowedItems: AgentToolGate.tools),
            SettingSpec(
                key: "agents.killGuard", section: .agents, group: "Denied at launch", title: "Start agents with mass process kills denied",
                help:
                    "Claude Code started from Overterm (New Task, an agent tab, a resumed or restored one) gets --disallowedTools rules for that launch only: pkill and killall whatever their arguments, kill of a process group or of everything (kill -9 -1, kill -- -4242, kill 0), and kill of what a command or a pipe found (kill -9 $(lsof -ti :3000), lsof -ti :3000 | xargs kill) — one worktree's agent freeing its port that way kills every worktree's server. kill of a pid stays: Activity's port_holder and proc_mine name the pid to stop. Nothing is written to its settings. opencode gets the same as OPENCODE_PERMISSION deny rules, Gemini CLI as an --admin-policy file (not where an administrator's Gemini policies are installed); Codex and pi have no per-command deny, and their pane says \"kills not guarded\". Read against Claude Code's own matcher, not run: whether the rules hold under --dangerously-skip-permissions is its documentation's word. A seat belt, not a wall: a script, bash -c or make get around it.",
                kind: .toggle, defaultValue: .bool(true), heldWhenEditedOutside: true),
            SettingSpec(
                key: "agents.sandboxLoopback", section: .agents, group: "Isolation", title: "Sandboxed agents can use local ports",
                help:
                    "When New Task's Isolation is Sandbox, the agent's shell commands may listen on local ports and reach them — a dev server the browser column opens works. It also lets them reach every other local service: another worktree's server, a database, Overterm's bridge; there is no narrower switch in the agents' sandboxes. Codex can't open local ports alone: on, its whole network is open (said \"network open\"); off, closed. Off: nothing listens, nothing local is reached. Said on the pane's sandbox chip. Takes effect for agents started after the change.",
                kind: .toggle, defaultValue: .bool(true), heldWhenEditedOutside: true),
            SettingSpec(
                key: "agents.containerNetwork", section: .agents, group: "Isolation", title: "A new agent container's network",
                help:
                    "What New Task's Network starts with when Isolation is Container, and what Open in Container makes. Open: Docker's default — the internet and every service on this Mac's loopback through host.docker.internal. Internet only: an internal Docker network behind Overterm's egress container, any public host and nothing of this Mac's. Allowed hosts only: the same, to the hosts below. Overterm's bridge is reached in all three. A container keeps the network it was made with; said on its pane's chip.",
                kind: .choice(AgentContainerNetwork.allCases.map { .init(value: $0.rawValue, label: $0.label) }), defaultValue: .string("open"),
                heldWhenEditedOutside: true),
            SettingSpec(
                key: "agents.containerAllowedHosts", section: .agents, group: "Isolation", title: "Container allowed hosts",
                help:
                    "Where an agent container whose network is Allowed hosts only may go, through Overterm's egress, on ports 80 and 443: a name, or *.name for any name under it. Even listed, a name that resolves to this Mac or a private address is refused. The default: the agents' own services (Anthropic's, OpenAI's), the common package registries, GitHub and mise. A change applies to running containers at their next connection.",
                kind: .list(placeholder: "registry.npmjs.org, *.example.com"), defaultValue: .list(AgentContainerEgress.defaultAllowedHosts),
                heldWhenEditedOutside: true),
            SettingSpec(
                key: "agents.checkpoints", section: .agents, group: "Checkpoints", title: "Checkpoint the checkout at each agent turn",
                help:
                    "When an agent's turn ends, and before Overterm types into an agent's tab, the working tree — untracked files too, ignored ones not — is saved for Changes ▸ Since Checkpoint and its Restore…. Kept in Overterm's own folder, never in your repository: nothing is pushed, your index and stashes are untouched, and they go when the worktree does.",
                kind: .toggle, defaultValue: .bool(true)),
            SettingSpec(
                key: "agents.keepAwake", section: .agents, group: "Turns", title: "Keep the Mac awake while an agent's turn runs",
                help:
                    "While an agent in any tab is working, Overterm holds a sleep assertion so the Mac doesn't idle-sleep in the middle of a turn — the display may still sleep. Given back when the turn ends, when the agent waits for you, or when its tab closes; Activity's Preventing Sleep column shows it on Overterm's row.",
                kind: .toggle, defaultValue: .bool(true)),
            SettingSpec(
                key: "agents.hooks", section: .agents, group: "Turns", title: "Hear Claude Code's own hooks",
                help:
                    "Claude Code started from Overterm gets a settings file of Overterm's for that launch (--settings), added to your own hooks, never written into ~/.claude: when its turn starts and ends, which tool it runs or asks to run, and when it waits, it tells its own pane — the tab's mark and the Inbox's card say the tool and its command, secrets masked. No token in the file: the hook reads the pane's own. Reading the screen stays for everything else. Takes effect for agents started after the change.",
                kind: .toggle, defaultValue: .bool(true)),
            SettingSpec(
                key: "agents.newTaskBase", section: .agents, group: "New Task", title: "New branches start from",
                help: "Empty: the main worktree's branch.", kind: .text(placeholder: "the main worktree's branch", monospaced: true),
                defaultValue: .string("")),
        ]

    private static let editor: [SettingSpec] = [
        SettingSpec(
            key: "editor.theme", section: .editor, group: "Text", title: "Colours",
            help: "Zed's One Dark (One Light on a light terminal), or the terminal theme's own colours for the code too.",
            kind: .choice([.init(value: "one", label: "One Dark / One Light"), .init(value: "terminal", label: "The terminal theme's")]),
            defaultValue: .string("one")),
        SettingSpec(
            key: "editor.fontFamily", section: .editor, group: "Text", title: "Font", help: "Empty: the system's monospaced font.",
            kind: .dynamicChoice(.monospacedFonts), defaultValue: .string("")),
        SettingSpec(
            key: "editor.fontSize", section: .editor, group: "Text", title: "Font size", kind: .integer(9...28, step: 1, unit: "pt"),
            defaultValue: .int(13)),
        SettingSpec(
            key: "editor.lineHeight", section: .editor, group: "Text", title: "Line height",
            kind: .choice([
                .init(value: "compact", label: "Compact"), .init(value: "standard", label: "Standard"),
                .init(value: "comfortable", label: "Comfortable — Zed's"),
            ]), defaultValue: .string("comfortable")),
        SettingSpec(
            key: "editor.softWrap", section: .editor, group: "Text", title: "Wrap long lines",
            kind: .choice([
                .init(value: "none", label: "Never — scroll sideways"), .init(value: "prose", label: "In Markdown and text files"),
                .init(value: "always", label: "Always"),
            ]), defaultValue: .string("prose")),
        SettingSpec(
            key: "editor.tabSize", section: .editor, group: "Text", title: "Tab width",
            help: "A file's own indentation wins: one indented with 2 spaces keeps 2.", kind: .integer(1...16, step: 1, unit: "columns"),
            defaultValue: .int(4)),
        SettingSpec(
            key: "editor.indentGuides", section: .editor, group: "Text", title: "Indent guides", kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "editor.stickyScroll", section: .editor, group: "Text", title: "Keep block headers in view",
            help:
                "While code scrolls, the first line of each block the top of the editor is inside stays pinned there — a YAML key, an HCL block, a Swift type or function. A click on one goes to it.",
            kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "editor.openZoomed", section: .editor, group: "Window", title: "Open files zoomed",
            help: "Off: a file opens beside the terminal, and %@ or the header's ⤢ zooms it. On: the editor takes the terminal's place (the sidebar stays).",
            kind: .toggle, defaultValue: .bool(false), helpCommand: ("Zoom Editor", "editor.toggleZoom")),
        SettingSpec(
            key: "editor.gitGutter", section: .editor, group: "Window", title: "Mark lines changed since the last commit",
            kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "editor.languageServers", section: .editor, group: "Code intelligence", title: "Use language servers",
            help:
                "Completions, problems, hover and go to definition from gopls, rust-analyzer, sourcekit-lsp, clangd, vtsls, basedpyright… — on your PATH or the ones Zed downloaded.",
            kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "editor.completions", section: .editor, group: "Code intelligence", title: "Show completions as you type",
            help: "Show Completions shows them either way.", kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "editor.formatOnSave", section: .editor, group: "Code intelligence", title: "Format on save",
            help: "With the language server's formatter. Terraform files have their own setting.", kind: .toggle, defaultValue: .bool(false),
            requires: "editor.languageServers"),
        SettingSpec(
            key: "terraform.formatOnSave", section: .terraform, group: "Editor", title: "Format Terraform files on save",
            help: "With terraform fmt, and only in a checkout whose files already pass terraform fmt -check: a team that doesn't format isn't reformatted.",
            kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "editor.vimMode", section: .editor, group: "Vim", title: "Vim mode", help: "As Zed's: yanks go to the clipboard.",
            kind: .toggle, defaultValue: .bool(false)),
        SettingSpec(
            key: "editor.relativeLineNumbers", section: .editor, group: "Vim", title: "Relative line numbers", kind: .toggle,
            defaultValue: .bool(false)),
    ]

    private static let browser: [SettingSpec] = [
        SettingSpec(
            key: "browser.enabled", section: .browser, group: "Browser", title: "A browser beside the terminal",
            help: "Each tab has its own — the page its dev server serves, say. Off: no browser column, and links open in your own browser.",
            kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "browser.openLinks", section: .browser, group: "Browser", title: "Links clicked in the terminal open",
            kind: .choice([
                .init(value: "local", label: "Here when they are on this machine (localhost), else in your browser"),
                .init(value: "all", label: "Here, always"), .init(value: "none", label: "In your browser, always"),
            ]), defaultValue: .string("local"), requires: "browser.enabled"),
        SettingSpec(
            key: "browser.opensIn", section: .browser, group: "Browser", title: "The browser opens",
            help:
                "Where a page opens when nothing says where: the Browser panel's field, + and rows, the command palette's addresses and servers, the new page's buttons, the title bar's globe. %@ always shows it full size, Browser Beside the Terminal always beside, ⤢ switches; a row's menu, or ⌥-click, opens the other size.",
            kind: .choice([
                .init(value: "page", label: "Full size (a tab of its own)"),
                .init(value: "column", label: "Beside the terminal"),
            ]), defaultValue: .string("page"), requires: "browser.enabled", helpCommand: ("Browser Full Size", "browser.page")),
        SettingSpec(
            key: "browser.searchEngine", section: .browser, group: "Browser", title: "Search with",
            help: "What the address field searches when what you type isn't an address. A bare port — :5173 — opens this checkout's server on it.",
            kind: .choice(BrowserSearchEngine.allCases.map { .init(value: $0.rawValue, label: $0.label) }), defaultValue: .string("duckduckgo"),
            requires: "browser.enabled"),
        SettingSpec(
            key: "browser.linksOpenIn", section: .browser, group: "Browser", title: "A link from the terminal opens the browser",
            help: "Where the browser opens, or always one size — the same browser and pages either way; ⤢ switches.",
            kind: .choice([
                .init(value: "same", label: "Where the browser opens"), .init(value: "beside", label: "Beside the terminal"),
                .init(value: "full", label: "Full size"),
            ]),
            defaultValue: .string("same"), requires: "browser.enabled"),
        SettingSpec(
            key: "browser.history", section: .browser, group: "History", title: "Keep a history of the pages visited",
            help:
                "What the address field and the History view (%@) find: each page's title, address, visits and profile, in Overterm's own folder, readable by you alone. Never a Private Page, nor a page an agent drove.",
            kind: .toggle, defaultValue: .bool(true), requires: "browser.enabled", helpCommand: ("Browser History", "browser.history")),
        SettingSpec(
            key: "browser.historyDays", section: .browser, group: "History", title: "Keep history for",
            kind: .integer(1...3650, step: 1, unit: "days"), defaultValue: .int(90), requires: "browser.history"),
        SettingSpec(
            key: "browser.shields", section: .browser, group: "Browser", title: "Shields: block ads and trackers",
            help:
                "EasyList and EasyPrivacy, bundled and compiled once. Never on this Mac's or your network's servers, a tab's servers or the agents' hosts. WebKit's content blockers aren't uBlock Origin: network rules and generic hiding only, so some ads (YouTube's) get through. A site's menu turns them off for it.",
            kind: .toggle, defaultValue: .bool(true), requires: "browser.enabled"),
        SettingSpec(
            key: "browser.shieldsOff", section: .browser, group: "Browser", title: "Sites without Shields",
            help: "A host (example.com), or *.example.com for every name under it.", kind: .list(placeholder: "example.com"),
            defaultValue: .list([]), requires: "browser.shields"),
        SettingSpec(
            key: "browser.passwords", section: .browser, group: "Passwords", title: "Offer to save and fill passwords",
            help:
                "A login form's password is offered to save under the address; the key in the address field fills a saved one, the first fill asking for Touch ID or your password. Each goes to your keychain — never a file, the session or the clipboard history. Until Overterm is signed with a real identity they live in your login keychain like Safari's older items: backed up with it, and another program may ask macOS for one (you're asked to allow it). Never on a page an agent is using, never saved from a Private Page, and no agent's tool reads, lists or fills them.",
            kind: .toggle, defaultValue: .bool(true), requires: "browser.enabled", heldWhenEditedOutside: true),
        SettingSpec(
            key: "browser.passwordsAutofill", section: .browser, group: "Passwords", title: "Fill by itself when a site has one login",
            help:
                "A page whose own host has exactly one saved login is filled as it loads — only while passwords are unlocked (a load never asks for Touch ID), never a Private Page nor one an agent is using. The page can read a filled value before you do anything on it.",
            kind: .toggle, defaultValue: .bool(false), requires: "browser.passwords", heldWhenEditedOutside: true),
        SettingSpec(
            key: "browser.passwordsLockAfter", section: .browser, group: "Passwords", title: "Lock passwords after",
            help: "Saved passwords lock again when the screen locks, the Mac sleeps, or after this long without using them or the Mac.",
            kind: .integer(1...240, step: 1, unit: "minutes"), defaultValue: .int(15), requires: "browser.passwords", heldWhenEditedOutside: true),
        SettingSpec(
            key: "browser.userAgent", section: .browser, group: "Browser", title: "Pages see the browser as",
            help:
                "Safari's, for this Mac's Safari — some sites, Google's sign-in among them, refuse what looks like a web view inside an app. A page's Develop ▸ User Agent and Device Mode still choose for it. New pages take a change.",
            kind: .choice([
                .init(value: "safari", label: "Safari"), .init(value: "overterm", label: "WebKit's own (a bare web view)"),
                .init(value: "custom", label: "The text below"),
            ]), defaultValue: .string("safari"), requires: "browser.enabled"),
        SettingSpec(
            key: "browser.userAgentCustom", section: .browser, group: "Browser", title: "Custom user agent",
            help: "One header line, used when the setting above says the text below.",
            kind: .text(placeholder: "Mozilla/5.0 …", monospaced: true), defaultValue: .string(""), requires: "browser.enabled"),
        SettingSpec(
            key: "browser.restorePages", section: .browser, group: "Browser", title: "Open the pages again at launch",
            help: "Each tab's pages, and the locked ones, come back where they were — loaded only when they show. Off: every browser starts empty. A Private Page never comes back.",
            kind: .toggle, defaultValue: .bool(true), requires: "browser.enabled"),
        SettingSpec(
            key: "browser.reloadOnSave", section: .browser, group: "Browser", title: "Reload the page when a file is saved",
            help: "For a server without hot reload: a save in the editor, or an agent's edit in the checkout.", kind: .toggle,
            defaultValue: .bool(false), requires: "browser.enabled"),
        SettingSpec(
            key: "browser.reloadPatterns", section: .browser, group: "Browser", title: "Files whose save reloads the page",
            help:
                "Files whose change reloads the page: a name pattern (*.html) or a path (templates/*). Empty: any file. A page's tab menu turns reload on save on or off for that page alone.",
            kind: .list(placeholder: "*.html, *.css, templates/*"), defaultValue: .list([]), requires: "browser.enabled"),
        SettingSpec(
            key: "browser.isolation", section: .browser, group: "Browser", title: "Cookies and site data",
            help:
                "One store per checkout keeps two checkouts of the same app on the same address signed in apart; a tab outside any checkout uses the shared one. A page already open keeps its store. The browser's toolbar clears a site's data, or all of it.",
            kind: .choice([
                .init(value: "shared", label: "Shared by every tab"),
                .init(value: "checkout", label: "One store per checkout"),
            ]), defaultValue: .string("shared"), requires: "browser.enabled"),
        SettingSpec(
            key: "browser.profiles", section: .browser, group: "Profiles", title: "Profiles",
            help:
                "Each its own cookies, sign-ins, storage and history, as Chrome's. Default keeps the browser's data as it was (Cookies and site data applies to it alone). With two or more, the Browser panel picks which one new pages open in, and each page's tab shows its colour. Extensions are shared by every profile for now; a Private Page keeps nothing, whatever the profile.",
            kind: .entries(
                SettingEntries(
                    noun: "profile",
                    fields: [
                        SettingField(name: "name", kind: .text(placeholder: "Work", monospaced: false)),
                        SettingField(name: "color", kind: .choice(BrowserProfile.Color.allCases.map { .init(value: $0.rawValue, label: $0.label) })),
                    ])), defaultValue: .entries([:]), requires: "browser.enabled"),
        SettingSpec(
            key: "browser.agentProfile", section: .browser, group: "Profiles", title: "A page an agent opens uses",
            help: "The tab's current profile — its showing page's, else the one new pages open in — or one profile, to keep agents out of your own sign-ins.",
            kind: .text(placeholder: "tab", monospaced: false), defaultValue: .string("tab"), requires: "browser.enabled",
            heldWhenEditedOutside: true),
        SettingSpec(
            key: "browser.downloadsAsk", section: .browser, group: "Browser", title: "Ask where each download goes",
            help: "Off: downloads go to your Downloads folder. Either way a download is marked as from the internet and never opened by itself.",
            kind: .toggle, defaultValue: .bool(false), requires: "browser.enabled"),
        SettingSpec(
            key: "browser.suspendAfter", section: .browser, group: "Browser", title: "Suspend background pages after",
            help:
                "A page the browser hasn't shown for this long lets its page go to free memory, keeping its address and title; it loads again when it shows. Never a Private Page, nor one with something typed in it. 0: never.",
            kind: .integer(0...1440, step: 5, unit: "minutes"), defaultValue: .int(0), requires: "browser.enabled"),
        SettingSpec(
            key: "browser.toolbarOrder", section: .browser, group: "Toolbar", title: "Buttons beside the address",
            help:
                "Drag to reorder; tick to show as a button. Every one is in the ✦ menu (what an agent is handed) or the ⋯ menu (Develop) at the toolbar's end either way, so the address keeps its room.",
            kind: .order(BrowserToolbar.Action.allCases.map { .init(value: $0.rawValue, label: $0.title, toggle: $0.toggleKey) }),
            defaultValue: .list(BrowserToolbar.Action.allCases.map(\.rawValue)), requires: "browser.enabled"),
        SettingSpec(
            key: "browser.toolbarAskAgent", section: .browser, group: "Toolbar", title: "Ask an Agent About This Page as a button",
            help: "Always in its menu at the toolbar's end; on, a button beside the address too.", kind: .toggle,
            defaultValue: .bool(false), requires: "browser.enabled"),
        SettingSpec(
            key: "browser.toolbarPickElement", section: .browser, group: "Toolbar", title: "Pick an Element for an Agent as a button",
            help: "Always in its menu at the toolbar's end; on, a button beside the address too.", kind: .toggle,
            defaultValue: .bool(false), requires: "browser.enabled"),
        SettingSpec(
            key: "browser.toolbarScreenshot", section: .browser, group: "Toolbar", title: "Take a Screenshot as a button",
            help: "Always in its menu at the toolbar's end; on, a button beside the address too.", kind: .toggle,
            defaultValue: .bool(false), requires: "browser.enabled"),
        SettingSpec(
            key: "browser.toolbarInspector", section: .browser, group: "Toolbar", title: "Web Inspector as a button",
            help: "Always in its menu at the toolbar's end; on, a button beside the address too.", kind: .toggle,
            defaultValue: .bool(false), requires: "browser.enabled"),
        SettingSpec(
            key: "browser.toolbarDeviceMode", section: .browser, group: "Toolbar", title: "Device Mode as a button",
            help: "Always in its menu at the toolbar's end; on, a button beside the address too.", kind: .toggle,
            defaultValue: .bool(false), requires: "browser.enabled"),
        SettingSpec(
            key: "browser.toolbarSiteData", section: .browser, group: "Toolbar", title: "Site Data as a button",
            help: "Always in its menu at the toolbar's end; on, a button beside the address too.", kind: .toggle,
            defaultValue: .bool(false), requires: "browser.enabled"),
        SettingSpec(
            key: "browser.toolbarOpenExternally", section: .browser, group: "Toolbar", title: "Open in Your Browser as a button",
            help: "Always in its menu at the toolbar's end; on, a button beside the address too.", kind: .toggle,
            defaultValue: .bool(false), requires: "browser.enabled"),
        SettingSpec(
            key: "browser.toolbarExtensions", section: .browser, group: "Toolbar", title: "Extensions' buttons as a button",
            help: "Always in its menu at the toolbar's end; on, a button beside the address too.", kind: .toggle,
            defaultValue: .bool(true), requires: "browser.enabled"),
        SettingSpec(
            key: "browser.tabLayout", section: .browser, group: "Layout", title: "Where full size lists its pages",
            help:
                "In the sidebar, the rail's Browser panel lists the pages as vertical tabs while the browser shows full size, and the row shows only the address — folded into one menu when the panel isn't open. Beside the terminal the row always has them.",
            kind: .choice(BrowserTabLayout.allCases.map { .init(value: $0.rawValue, label: $0.label) }), defaultValue: .string("row"),
            requires: "browser.enabled"),
        SettingSpec(
            key: "browser.tabRow", section: .browser, group: "Layout", title: "The pages' tabs",
            help:
                "Compact, as Safari's compact tabs: the pages fill the toolbar's row and the one showing is the address — its site's domain until you click it or focus the address. Or the address with the pages beside it, or the pages in a row of their own under the toolbar.",
            kind: .choice(BrowserTabRow.Row.allCases.map { .init(value: $0.rawValue, label: $0.label) }), defaultValue: .string("compact"),
            requires: "browser.enabled"),
        SettingSpec(
            key: "browser.tabFold", section: .browser, group: "Layout", title: "Fold the pages into one menu",
            help: "Folded, the pages are one button that counts them and lists them, the tab's and the window's apart — so a narrow browser keeps the address readable.",
            kind: .choice(BrowserTabRow.Fold.allCases.map { .init(value: $0.rawValue, label: $0.label) }), defaultValue: .string("auto"),
            requires: "browser.enabled"),
        SettingSpec(
            key: "browser.statusLine", section: .browser, group: "Layout", title: "The status line under the page",
            help: "Errors and warnings, the requests in words and what agents did, each opening the drawer on its tab. Never: the drawer opens from the ⋯ menu.",
            kind: .choice(BrowserStatusLine.Mode.allCases.map { .init(value: $0.rawValue, label: $0.label) }), defaultValue: .string("auto"),
            requires: "browser.enabled"),
        SettingSpec(
            key: "browser.drawerTab", section: .browser, group: "Layout", title: "The drawer opens on",
            help: "The tab the drawer under the page shows when it is opened without picking one: the status line's own button, a new page's first open.",
            kind: .choice(BrowserStatusLine.Tab.allCases.map { .init(value: $0.rawValue, label: $0.title) }), defaultValue: .string("console"),
            requires: "browser.enabled"),
        SettingSpec(
            key: "browser.startSections", section: .browser, group: "New Page", title: "What a new page offers",
            help: "Drag to reorder; tick to show. A page with no address lists these under the address field, each a button that opens it.",
            kind: .order(BrowserStartView.SectionID.allCases.map { .init(value: $0.rawValue, label: $0.title, toggle: $0.toggleKey) }),
            defaultValue: .list(BrowserStartView.SectionID.allCases.map(\.rawValue)), requires: "browser.enabled"),
        SettingSpec(
            key: "browser.startServers", section: .browser, group: "New Page", title: "This checkout's servers on a new page",
            kind: .toggle, defaultValue: .bool(true), requires: "browser.enabled"),
        SettingSpec(
            key: "browser.startSaved", section: .browser, group: "New Page", title: "Saved addresses on a new page",
            kind: .toggle, defaultValue: .bool(true), requires: "browser.enabled"),
        SettingSpec(
            key: "browser.startRecent", section: .browser, group: "New Page", title: "Recently closed pages on a new page",
            kind: .toggle, defaultValue: .bool(true), requires: "browser.enabled"),
        SettingSpec(
            key: "browser.serversShowAgents", section: .browser, group: "Servers", title: "List the agents' own listeners in Servers",
            help:
                "Off: a port an agent's process holds — Claude Code's, an MCP server's — is left out of the Browser panel's Servers and the new page's list, so they show the servers you run.",
            kind: .toggle, defaultValue: .bool(false), requires: "browser.enabled"),
        SettingSpec(
            key: "browser.errorAttention", section: .browser, group: "Attention", title: "Mark a tab when its page has an uncaught error",
            help:
                "A page of this Mac's (localhost, a file) in a tab you aren't looking at that throws an error nobody catches, leaves a promise's rejection unhandled, has a request fail or doesn't load at all (its server gone) marks its tab as a failed command does, once a page load for each distinct problem and with no notification; the console's Ask Why hands it to an agent. A plain console.error doesn't mark.",
            kind: .toggle, defaultValue: .bool(true), requires: "browser.enabled"),
        SettingSpec(
            key: "browser.agentControl", section: .browser, group: "Agents", title: "Agents can use the browser",
            help:
                "An agent started from Overterm that takes MCP servers — not pi; Gemini CLI unless a Gemini system defaults file is in place — gets an MCP server for its tab's browser: open a page, read it, click, type, scroll, hover, press keys, answer its dialogs, take a screenshot, read the console. Each tool that acts is asked first unless you allowed it for the session or always (Settings ▸ Agents). Cookie values never; stored values and an evaluate that reads cookies or storage are asked first.",
            kind: .toggle, defaultValue: .bool(true), requires: "browser.enabled", heldWhenEditedOutside: true),
        SettingSpec(
            key: "browser.newPageAccess", section: .browser, group: "Agents", title: "What a new page starts as",
            help:
                "Each page's tab says whether its tab's agents can see it (✦) or no agent can (🔒); a click switches it. This is what a new page starts as. A page an agent opens itself is always its tab's. Asked: the agent's first call on the page asks you, naming the tab and the agent; Lock keeps every agent off it.",
            kind: .choice(BrowserAccess.NewPage.allCases.map { .init(value: $0.rawValue, label: $0.label) }), defaultValue: .string("tab"),
            requires: "browser.agentControl", heldWhenEditedOutside: true),
        SettingSpec(
            key: "browser.agentScreenshotMasking", section: .browser, group: "Agents", title: "Hide secrets in agents' screenshots",
            help:
                "An agent's browser_screenshot has password and secret fields, token-shaped text (JWTs, GitHub, AWS, Slack, sk- keys, private keys) and the tab's secret env values boxed out, and its reply says how many regions. Masking may miss some. Off: the page as it shows. A tab pinned to production asks before every agent screenshot either way.",
            kind: .toggle, defaultValue: .bool(true), requires: "browser.agentControl", heldWhenEditedOutside: true),
        SettingSpec(
            key: "browser.showAgentActions", section: .browser, group: "Agents", title: "Show where an agent clicks and types",
            help:
                "A brief ring over the element an agent's browser clicks, types into, chooses in or presses a key in — drawn by Overterm over the page, never part of it, gone in a second. The console area's Agent tab lists what agents did on each page either way.",
            kind: .toggle, defaultValue: .bool(true), requires: "browser.agentControl"),
        SettingSpec(
            key: "browser.drivingBandTint", section: .browser, group: "Agents", title: "Tint the page's edge while an agent uses it",
            help: "Beside the band that names the agent — with Take Over and Stop — the page's edge in the accent colour, so a page an agent drives can't be mistaken for one you do.",
            kind: .toggle, defaultValue: .bool(true), requires: "browser.agentControl"),
        SettingSpec(
            key: "browser.drivingBandPosition", section: .browser, group: "Agents", title: "The band while an agent uses a page",
            help: "Where the band that names the agent, what it did last, and Take Over and Stop shows: it is there while the agent's call runs and a moment after.",
            kind: .choice(BrowserDriving.Position.allCases.map { .init(value: $0.rawValue, label: $0.label) }), defaultValue: .string("top"),
            requires: "browser.agentControl"),
        SettingSpec(
            key: "browser.agentHosts", section: .browser, group: "Agents", title: "Hosts an agent's browser uses without asking",
            help:
                "An agent's browser opens, reads and acts on these without a question: a name or address, *.name for any name under it, * for every host. Any other host — where it navigates, or where its click, form or script sends the page — is asked once until Overterm quits, naming the tab and the agent; the browser shares your cookies, so there it is signed in as you. Your own use of the browser is never asked.",
            kind: .list(placeholder: "localhost, *.localhost, staging.example.com"), defaultValue: .list(AgentHosts.defaults),
            requires: "browser.agentControl", heldWhenEditedOutside: true),
        SettingSpec(
            key: "browser.simulator", section: .browser, group: "Simulator", title: "An iOS simulator beside the terminal",
            help:
                "The phone in the title bar: a simulator in the browser's column — live, and clickable where this Xcode lets other apps send taps (Xcode 27's simulators take taps only in Simulator.app; the Device menu's URL and app commands work either way). Off: the phone goes from the title bar.",
            kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "browser.simulatorAgentAccess", section: .browser, group: "Simulator", title: "Agents can use the simulator",
            help:
                "Agents started from Overterm get MCP tools for the iOS simulator: sim_devices, sim_screenshot (the device's screen, masked as the browser's screenshots are; asked first on a production-pinned tab), sim_open_url, sim_launch and sim_terminate (a bundle identifier), sim_appearance — and, while the simulator shows beside the terminal and takes taps from Overterm, sim_tap and sim_type. sim_open_url, sim_terminate, sim_tap and sim_type ask first unless allowed for the session or always (Settings ▸ Agents). Only a booted device: agents never boot, erase or install.",
            kind: .toggle, defaultValue: .bool(true), requires: "browser.simulator", heldWhenEditedOutside: true),
        SettingSpec(
            key: "browser.extensions", section: .browser, group: "Extensions", title: "Web extensions run in the browser's pages",
            help:
                "Extensions you add below: a folder or a .zip, as Safari's unsigned ones. Each asks before it reads a site, in every tab's browser that shares the profile; none runs in a Private Page unless you allow it. Agents can't add, turn on or grant one. Off: no page runs any.",
            kind: .toggle, defaultValue: .bool(true), requires: "browser.enabled", heldWhenEditedOutside: true),
    ]

    private static let api: [SettingSpec] = [
        SettingSpec(
            key: "api.enabled", section: .api, group: "API Client", title: "An API client in the sidebar",
            help:
                "Bruno collections in the checkout — their requests, environments, scripts and tests — sent and run beside the terminal. The files stay Bruno's: Bruno and bru run open them the same.",
            kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "api.timeout", section: .api, group: "Requests", title: "Give up on a request after", kind: .integer(1...600, step: 5, unit: "s"),
            defaultValue: .int(30), requires: "api.enabled"),
        SettingSpec(
            key: "api.followRedirects", section: .api, group: "Requests", title: "Follow redirects", kind: .toggle, defaultValue: .bool(true),
            requires: "api.enabled"),
        SettingSpec(
            key: "api.verifyTLS", section: .api, group: "Requests", title: "Check TLS certificates",
            help: "Off: a self-signed certificate (a local HTTPS dev server) is taken too. One host of a collection: a request's Settings tab.",
            kind: .toggle,
            defaultValue: .bool(true), requires: "api.enabled"),
        SettingSpec(
            key: "api.discoverServers", section: .api, group: "Importing", title: "Look for an API the selected tab is serving",
            help: "The ports a tab listens on are asked where frameworks publish their OpenAPI document (/openapi.json, /v3/api-docs…), on this machine only, to offer it for import.",
            kind: .toggle, defaultValue: .bool(true), requires: "api.enabled"),
        SettingSpec(
            key: "api.agentControl", section: .api, group: "Agents", title: "Agents can use the API client",
            help:
                "An agent started from Overterm that takes MCP servers — not pi; Gemini CLI unless a Gemini system defaults file is in place — gets MCP tools for its checkout's collection: list the requests, send one with its tests, send a one-off, run the collection.",
            kind: .toggle, defaultValue: .bool(true), requires: "api.enabled", heldWhenEditedOutside: true),
        SettingSpec(
            key: "api.agentProduction", section: .api, group: "Agents", title: "Agents can ask to send requests to production",
            help:
                "Off: an agent's request to an environment you marked production in the environment menu isn't sent, and the agent is told why. On: each one is asked, the environment's name typed. Elsewhere GET, HEAD and OPTIONS go without a question; every other method and every run is asked.",
            kind: .toggle, defaultValue: .bool(false), requires: "api.agentControl", heldWhenEditedOutside: true),
    ]

    private static let notes: [SettingSpec] = [
        SettingSpec(
            key: "notes.enabled", section: .notes, group: "Notes", title: "Notes in the sidebar",
            help: "A folder of Markdown notes — an Obsidian vault opens as it is, and stays one: Obsidian, the phone and Overterm share it.",
            kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "notes.vaultPath", section: .notes, group: "Notes", title: "Vault folder",
            help: "Empty: “Overterm Notes” in iCloud Drive. An Obsidian vault's folder (the Notes panel lists the ones Obsidian knows) uses it as it is.",
            kind: .text(placeholder: "~/Library/Mobile Documents/iCloud~md~obsidian/Documents/My Vault", monospaced: true),
            defaultValue: .string(""), requires: "notes.enabled"),
        SettingSpec(
            key: "notes.livePreview", section: .notes, group: "Editing", title: "Live Preview",
            help: "Notes open as Obsidian's Live Preview: headings, emphasis, links and tasks as they read, their markup shown only on the line you edit. Off: the Markdown as written.",
            kind: .toggle, defaultValue: .bool(true), requires: "notes.enabled"),
        SettingSpec(
            key: "notes.branchTemplate", section: .notes, group: "Editing", title: "Branch note template",
            help:
                "A note of the vault the note for a branch starts from, the first time Note for This Branch makes it: {{branch}}, {{repo}} and {{checkout}} filled in, and {{title}}, {{date}} and {{time}} as Templates fills them. Empty: the branch, its repository and checkout as properties.",
            kind: .text(placeholder: "Templates/Branch", monospaced: true), defaultValue: .string(""), requires: "notes.enabled"),
        SettingSpec(
            key: "notes.keepChanges", section: .notes, group: "Editing", title: "Keep a copy before Overterm changes a closed note",
            help:
                "A task ticked from the Tasks list, a line added to today's note, the links a move writes again: Overterm writes into notes no tab has open, which no Undo reaches. On: the note's text before is kept in Overterm's own folder — outside the vault, the last 20 changes for a week at most — and View ▸ Notes ▸ Undo Overterm’s Last Note Change… puts it back while the note still says what Overterm wrote. Off: none kept, and those kept are deleted.",
            kind: .toggle, defaultValue: .bool(true), requires: "notes.enabled"),
        SettingSpec(
            key: "notes.remoteImages", section: .notes, group: "Reading", title: "Load remote images",
            help:
                "A note's image on another server shows as a Load button: its server learns your address and when you read the note. On: each is fetched as the note shows — by Overterm, with no cookies. Video and audio elsewhere open in the browser.",
            kind: .toggle, defaultValue: .bool(false), requires: "notes.enabled"),
        SettingSpec(
            key: "notes.agentAccess", section: .notes, group: "Agents", title: "Agents can read the notes",
            help:
                "An agent started from Overterm that takes MCP servers — not pi; Gemini CLI unless a Gemini system defaults file is in place — gets MCP tools to search the vault and read a note. They never change a note.",
            kind: .toggle, defaultValue: .bool(true), requires: "notes.enabled", heldWhenEditedOutside: true),
        SettingSpec(
            key: "notes.agentDrawings", section: .notes, group: "Agents", title: "Agents can add drawings",
            help: "notes_draw: an agent draws boxes, arrows and text into a new Excalidraw drawing, in the vault's Excalidraw folder. Only new files.",
            kind: .toggle, defaultValue: .bool(true), requires: "notes.agentAccess", heldWhenEditedOutside: true),
        SettingSpec(
            key: "notes.agentWrites", section: .notes, group: "Agents", title: "Agents can ask to change the vault — new notes only",
            help:
                "notes_add: an agent asks to add a new Markdown note — you see its title, folder and first lines, and it is written only if you say so. Only into folders open to agents, never over a note that is there, headed with the agent, checkout and branch that wrote it; what looks like a secret is masked.",
            kind: .toggle, defaultValue: .bool(false), requires: "notes.agentAccess", heldWhenEditedOutside: true),
        SettingSpec(
            key: "notes.agentFolders", section: .notes, group: "Agents", title: "Folders agents can read",
            help:
                "The vault's folders agents' notes tools reach — search, read, the branch note, a new drawing — each with its subfolders, by its path from the vault's root (Projects/Work); * is the whole vault, and an empty list none. A note whose properties say agents: false is never handed to one. A new install starts with Branches alone, where branch notes are kept; an install from before keeps the whole vault.",
            kind: .list(placeholder: "a folder, or * for the whole vault"), defaultValue: .list(["*"]), requires: "notes.agentAccess",
            heldWhenEditedOutside: true),
    ]

    private static let database: [SettingSpec] = [
        SettingSpec(
            key: "database.enabled", section: .database, group: "Database", title: "A database client in the sidebar",
            help: "PostgreSQL, MySQL, SQLite, Redshift, ClickHouse and BigQuery: connections, their schemas, a console with completion, results in a grid. Passwords and keys stay in your keychain.",
            kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "database.discover", section: .database, group: "Database", title: "List the databases running in Docker",
            help:
                "The Database panel's Found Here: database containers that aren't saved yet, this checkout's first. Read from Docker's list of containers while the panel shows; none is connected to until you ask, and agents don't see them.",
            kind: .toggle, defaultValue: .bool(true), requires: "database.enabled"),
        SettingSpec(
            key: "database.rowLimit", section: .database, group: "Queries", title: "Rows fetched for a result",
            help: "A query's first this many rows are shown; the grid says when there were more.", kind: .integer(100...100_000, step: 100, unit: "rows"),
            defaultValue: .int(500), requires: "database.enabled"),
        SettingSpec(
            key: "database.confirmDestructive", section: .database, group: "Queries", title: "Ask before a statement that destroys",
            help: "DROP, TRUNCATE, and an UPDATE or DELETE without WHERE are asked about before they are sent.",
            kind: .toggle, defaultValue: .bool(true), requires: "database.enabled"),
        SettingSpec(
            key: "database.countBeforeWrite", section: .database, group: "Queries", title: "Count the rows an UPDATE or DELETE changes, and ask",
            help:
                "Before a console's UPDATE or DELETE is sent, the same table and WHERE are counted and the question says how many rows it changes on which connection. A statement over several tables, or one picking its rows with ORDER BY or LIMIT, is asked about saying it couldn't be counted.",
            kind: .toggle, defaultValue: .bool(true), requires: "database.enabled"),
        SettingSpec(
            key: "database.agentAccess", section: .database, group: "Agents", title: "Agents can read the databases and buckets",
            help:
                "An agent started from Overterm that takes MCP servers — not pi; Gemini CLI unless a Gemini system defaults file is in place — gets MCP tools to list your connections, read a schema, run a query that reads, and browse a bucket and read a file in it. Never a password or a key. Each connection's form narrows it: off, schema only, read, or ask every time — a production one asks unless set.",
            kind: .toggle, defaultValue: .bool(true), requires: "database.enabled", heldWhenEditedOutside: true),
        SettingSpec(
            key: "database.agentWrites", section: .database, group: "Agents", title: "Agents can ask to change the databases",
            help: "A statement that writes is shown to you in the window, and runs only if you say so. Read-only connections refuse it anyway.",
            kind: .toggle, defaultValue: .bool(false), requires: "database.agentAccess", heldWhenEditedOutside: true),
        SettingSpec(
            key: "database.agentWritesOnProduction", section: .database, group: "Agents", title: "Agents can ask to change production databases",
            help:
                "Off: an agent's write on a connection you marked production in its form is refused. On: asked every time, naming the tab, the agent and the connection, with the connection's name typed.",
            kind: .toggle, defaultValue: .bool(false), requires: "database.agentWrites", heldWhenEditedOutside: true),
    ]

    private static let docker: [SettingSpec] = [
        SettingSpec(
            key: "docker.enabled", section: .docker, group: "Docker", title: "Docker in Overterm",
            help:
                "Containers and compose projects of the engine your terminal's docker reaches — Docker Desktop, OrbStack, Colima — on a page of their own. Nothing is read while it is off.",
            kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "docker.endpoint", section: .docker, group: "Docker", title: "Engine",
            help: "Empty: the one docker uses — DOCKER_HOST, else the current context. Or a socket or an address of your own.",
            kind: .text(placeholder: "unix:///var/run/docker.sock, tcp://host:2375", monospaced: true), defaultValue: .string(""),
            requires: "docker.enabled"),
        SettingSpec(
            key: "docker.context", section: .docker, group: "Docker", title: "Context",
            help:
                "Empty: the one docker uses now. A context's name (docker context ls) for Overterm alone — your terminal's current context isn't changed; the commands Overterm types are given it. The Docker page's engine menu picks one.",
            kind: .text(placeholder: "desktop-linux, orbstack, colima", monospaced: true), defaultValue: .string(""), requires: "docker.enabled"),
        SettingSpec(
            key: "docker.debugImage", section: .docker, group: "Docker", title: "Debug shell's image",
            help: "The toolbox a debug shell runs beside a container (E): it shares the container's processes and network; the container's files are at /proc/1/root.",
            kind: .text(placeholder: "nicolaka/netshoot", monospaced: true), defaultValue: .string("nicolaka/netshoot"), requires: "docker.enabled"),
        SettingSpec(
            key: "docker.checkPorts", section: .docker, group: "Compose", title: "Look at a stack's ports before an Up",
            help:
                "A checkout's stack whose host ports another worktree's stack or a program holds — or whose project name another checkout's has — is offered free ones first: an override in Overterm's folder, never in the repository. Off: Up runs as written; Up on Free Ports is still in the project's menu.",
            kind: .toggle, defaultValue: .bool(true), requires: "docker.enabled"),
        SettingSpec(
            key: "docker.notifyOnExit", section: .docker, group: "Attention", title: "Mark a checkout's tab when its container fails",
            help:
                "A container of the tab's checkout that exits with an error, runs out of memory or turns unhealthy marks the tab as a failed command does, and notifies you while you are elsewhere. One you stopped doesn't.",
            kind: .toggle, defaultValue: .bool(true), requires: "docker.enabled"),
        SettingSpec(
            key: "docker.agentAccess", section: .docker, group: "Agents", title: "Agents can read Docker",
            help:
                "An agent started from Overterm that takes MCP servers — not pi; Gemini CLI unless a Gemini system defaults file is in place — gets MCP tools to list the containers and compose projects, read a container's logs, inspect data and use. Env values that look like secrets are masked, and taken out of logs.",
            kind: .toggle, defaultValue: .bool(true), requires: "docker.enabled", heldWhenEditedOutside: true),
        SettingSpec(
            key: "docker.agentWrites", section: .docker, group: "Agents", title: "Agents can ask to change Docker",
            help:
                "Start, stop, restart or remove a container, change its memory, CPUs or restart policy, run compose, exec in a container — each asked first, naming the engine — on the agent's window when it is in front, else in the Inbox — and run only if you say so. On a remote or production engine only where its Engines entry sets agentWrites true.",
            kind: .toggle, defaultValue: .bool(true), requires: "docker.agentAccess", heldWhenEditedOutside: true),
        SettingSpec(
            key: "docker.engines", section: .docker, group: "Engines", title: "Each engine's own settings",
            help:
                "By the context's name, else the engine's host: its class (production, remote or local; unset, an engine on this Mac is local and the rest remote, and nothing is production unless set so here — it only raises), writable (false: Overterm changes nothing there, production included) and agentWrites (a remote or production engine's: agents may ask to change it only when true). On production, remove, down, Clean Up and a shell in a container ask with the engine's name typed; stop and restart ask first.",
            kind: .entries(SettingEntries(noun: "engine", fields: entryFields("docker.engines"))), defaultValue: .entries([:]),
            requires: "docker.enabled", heldWhenEditedOutside: true),
        SettingSpec(
            key: "docker.showAllContainers", section: .docker, group: "Panel", title: "The panel lists what runs elsewhere too",
            help:
                "Under the selected tab's checkout's stack, the containers of other projects and of none that are running — Testcontainers' test runs in one row.",
            kind: .toggle, defaultValue: .bool(true), requires: "docker.enabled"),
        SettingSpec(
            key: "docker.domains", section: .docker, group: "Domains", title: "Give containers names",
            help:
                "A running compose service is reached at <service>.<checkout>.localhost, the checkout its project's folder; a container in no project at <name>.localhost. A proxy of Overterm's on this Mac's loopback only (127.0.0.1 and ::1) sends each name to the container's published port; it runs only while a named container does. *.localhost reaches this Mac without /etc/hosts.",
            kind: .toggle, defaultValue: .bool(false), requires: "docker.enabled", heldWhenEditedOutside: true),
        SettingSpec(
            key: "docker.domainsScheme", section: .docker, group: "Domains", title: "Names over",
            help:
                "HTTPS: a certificate authority of Overterm's own, made the first time — its key in your keychain only, valid only for names under .localhost — signs each name's certificate in memory. Browsers trust it once you do (the Docker page's Trust…, which macOS asks your password for). HTTP: no certificate at all.",
            kind: .choice([.init(value: "https", label: "HTTPS"), .init(value: "http", label: "HTTP only")]), defaultValue: .string("https"),
            requires: "docker.domains"),
        SettingSpec(
            key: "docker.domainsHTTPSPort", section: .docker, group: "Domains", title: "HTTPS port",
            help: "https://web.feature-x.localhost:8443. Ports under 1024 need privileges Overterm doesn't take.",
            kind: .integer(1024...65535, step: 1, unit: ""), defaultValue: .int(8443), requires: "docker.domains"),
        SettingSpec(
            key: "docker.domainsHTTPPort", section: .docker, group: "Domains", title: "HTTP port",
            help: "http://web.feature-x.localhost:8480 — not 8080, which containers often publish themselves.",
            kind: .integer(1024...65535, step: 1, unit: ""), defaultValue: .int(8480), requires: "docker.domains"),
    ]

    private static let kubernetes: [SettingSpec] = [
        SettingSpec(
            key: "kubernetes.enabled", section: .kubernetes, group: "Kubernetes", title: "Kubernetes in Overterm",
            help:
                "The contexts of your kubeconfig, their namespaces and pods. Nothing runs and no cluster is asked anything until the page or the panel opens, or an agent calls a k8s_ tool (Agents can read the clusters).",
            kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "kubernetes.kubeconfigs", section: .kubernetes, group: "Kubeconfigs", title: "More kubeconfig files",
            help:
                "Read after KUBECONFIG's files (else ~/.kube/config), merged as kubectl merges them: a context, cluster or user an earlier file names wins. A folder adds every file in it. Overterm never writes a kubeconfig.",
            kind: .list(placeholder: "~/.kube/other.kubeconfig"), defaultValue: .list([]), requires: "kubernetes.enabled"),
        SettingSpec(
            key: "kubernetes.contexts", section: .kubernetes, group: "Contexts", title: "Each context's own settings",
            help:
                "By the context's name: its class (production, remote or local; nothing is production unless set so here — unset, a local cluster is local and any other remote), writable (every class is unless it says false: writable false makes a context read-only, production included; production's changes are still asked, the destructive ones by name), its namespaces, its saved queries (charts: your own Prometheus charts on a workload's Metrics tab), and hidden (left out of the Kubernetes page's context list).",
            kind: .entries(SettingEntries(noun: "context", fields: entryFields("kubernetes.contexts"))), defaultValue: .entries([:]),
            requires: "kubernetes.enabled", heldWhenEditedOutside: true),
        SettingSpec(
            key: "kubernetes.pinnedContexts", section: .kubernetes, group: "Contexts", title: "Pinned contexts",
            help:
                "At the top of the context picker and in the palette, in this order. While the Kubernetes Overview shows, each pinned context — production too — is read in the background every 30 seconds for its card (one page of pods, workloads and nodes; reads only), in a connection nothing else needs.",
            kind: .list(placeholder: "a context's name"), defaultValue: .list([]), requires: "kubernetes.enabled"),
        SettingSpec(
            key: "kubernetes.favoriteKinds", section: .kubernetes, group: "Contexts", title: "Favourite kinds",
            help:
                "At the top of the Kubernetes page's kinds, in this order, on every context that serves them: kubectl's full names, such as deployments.apps. The star beside a kind adds and removes it.",
            kind: .list(placeholder: "deployments.apps"), defaultValue: .list([]), requires: "kubernetes.enabled"),
        SettingSpec(
            key: "kubernetes.maxProxies", section: .kubernetes, group: "Connections", title: "Contexts connected at once",
            help:
                "Each context in use has one kubectl proxy, and kubectl keeps its credentials; a context whose Prometheus charts show has a second, for them, and it counts here too. One is always kept for the page's context; past this many, the least recently used idle one closes.",
            kind: .integer(1...16, step: 1, unit: "proxies"), defaultValue: .int(4), requires: "kubernetes.enabled"),
        SettingSpec(
            key: "kubernetes.proxyIdleMinutes", section: .kubernetes, group: "Connections", title: "Close a context's proxy after",
            help: "A proxy nothing has used for this long is closed; the next request starts it again.",
            kind: .integer(1...240, step: 1, unit: "minutes"), defaultValue: .int(10), requires: "kubernetes.enabled"),
        SettingSpec(
            key: "kubernetes.logStreams", section: .kubernetes, group: "Connections", title: "Containers followed at once in merged logs",
            help:
                "A Deployment's, StatefulSet's, DaemonSet's, Job's or Service's Logs tab follows each of its pods' containers, one stream each, merged by time. Past this many, the rest are left out — the tab says how many — until a followed pod goes.",
            kind: .integer(1...50, step: 1, unit: "streams"), defaultValue: .int(10), requires: "kubernetes.enabled"),
        SettingSpec(
            key: "kubernetes.helmPath", section: .kubernetes, group: "Connections", title: "helm",
            help:
                "Empty: /usr/local/bin's, /opt/homebrew/bin's, else your shell's PATH. Overterm runs only helm template itself — a chart rendered from its files, KUBECONFIG=/dev/null, no cluster asked; an upgrade is typed into a tab. Never downloaded.",
            kind: .text(placeholder: "/opt/homebrew/bin/helm", monospaced: true), defaultValue: .string(""), requires: "kubernetes.enabled",
            heldWhenEditedOutside: true),
        SettingSpec(
            key: "kubernetes.kubectlPath", section: .kubernetes, group: "Connections", title: "kubectl",
            help:
                "Empty: the installed kubectl closest to the cluster's version — /usr/local/bin, /opt/homebrew/bin, Docker Desktop's, your shell's PATH. Overterm never downloads one.",
            kind: .text(placeholder: "/usr/local/bin/kubectl", monospaced: true), defaultValue: .string(""), requires: "kubernetes.enabled",
            heldWhenEditedOutside: true),
        SettingSpec(
            key: "kubernetes.notifyOnFailure", section: .kubernetes, group: "Attention", title: "Mark a bound checkout's tab when what it deploys fails",
            help:
                "While a checkout bound to a namespace has a tab open, its Pods and Deployments there are watched in the background — two watches, the binding's selector sent to the server, nothing else read: a pod going into CrashLoopBackOff, OOMKilled or ImagePullBackOff, or a rollout past its progress deadline, marks that tab (and notifies, as Settings ▸ Notifications says), with Ask Why on the mark.",
            kind: .toggle, defaultValue: .bool(true), requires: "kubernetes.enabled"),
        SettingSpec(
            key: "kubernetes.backgroundWatches", section: .kubernetes, group: "Attention", title: "Bound namespaces watched at once",
            help:
                "The most recently used checkouts' first. They share Contexts connected at once with the page, never its slot: when the page needs one, a background proxy closes first, and its checkout's tab says \"not watched\" until a slot is free again.",
            kind: .integer(1...16, step: 1, unit: "namespaces"), defaultValue: .int(4), requires: "kubernetes.notifyOnFailure"),
        SettingSpec(
            key: "kubernetes.followAfterWrite", section: .kubernetes, group: "Attention", title: "Follow a rollout after a restart, scale or apply",
            help:
                "After the page restarts, scales or resumes a Deployment, StatefulSet or DaemonSet, or applies one, its rollout is followed — a GET every few seconds through a background slot, until it is complete or stuck, at most 15 minutes — and the tab you were in is marked when it ends, with Ask Why when it is stuck. Each follow takes one of the background watches' places while it goes. Follow Rollout on a workload does the same by hand.",
            kind: .toggle, defaultValue: .bool(true), requires: "kubernetes.enabled"),
        SettingSpec(
            key: "kubernetes.agentAccess", section: .kubernetes, group: "Agents", title: "Agents can read the clusters",
            help:
                "An agent started from Overterm that takes MCP servers — not pi; Gemini CLI unless a Gemini system defaults file is in place — gets MCP tools to list a context's objects, describe one, read a pod's logs and events, a rollout's status and history, what pods and nodes use (metrics-server's), and why a pod fails — through the context's proxy, production included. On the contexts named in Agents can ask to change these contexts, it also gets k8s_restart, k8s_scale, k8s_delete_pod and k8s_apply (a manifest, its dry-run diff shown; on production only where the context sets applyOnProduction), each call asked first — on the agent's window when it is in front, else in the Inbox. None reads a Secret's values; what looks like a secret is taken out of every answer.",
            kind: .toggle, defaultValue: .bool(true), requires: "kubernetes.enabled", heldWhenEditedOutside: true),
        SettingSpec(
            key: "kubernetes.agentWrites", section: .kubernetes, group: "Agents", title: "Agents can ask to change these contexts",
            help:
                "By name: the contexts where agents get k8s_restart, k8s_scale, k8s_delete_pod and k8s_apply — empty, agents only read. Only while the context is writable for agents too: a local one not set writable false; a remote or production one only where its kubernetes.contexts entry sets writable true. Each call is still asked, naming the context — on the agent's window when it is in front, else in the Inbox. An agent started before a name was added needs a restart to see the tools.",
            kind: .list(placeholder: "a context's name"), defaultValue: .list([]), requires: "kubernetes.agentAccess", heldWhenEditedOutside: true),
        SettingSpec(
            key: "kubernetes.debugImage", section: .kubernetes, group: "Tabs", title: "Debug container's image",
            help:
                "What E runs beside a pod's container (kubectl debug --target) or on a node, in a tab — unless the context's own debugImage (a node: its nodeShellImage, then debugImage) says another. Only on writable contexts.",
            kind: .text(placeholder: "busybox:1.36", monospaced: true), defaultValue: .string("busybox:1.36"), requires: "kubernetes.enabled"),
    ]

    /// Settings ▸ Disk (docs/design/disk/analysis.md, 6.11): the page and
    /// its low-space line — `activity.lowDiskGB` until 1.6.9, renamed
    /// before that version was tagged.
    private static let disk: [SettingSpec] = [
        SettingSpec(
            key: "disk.enabled", section: .disk, group: "Disk", title: "Disk in Overterm",
            help:
                "What takes space on this Mac — your checkouts by what removing them would free, the tools' caches, a folder ranked, the volume — on a page of its own (View ▸ Disk), read only while it shows. Off: no page, no low-space mark. Tab Info's Disk section stays.",
            kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "disk.lowSpaceGB", section: .disk, group: "Disk", title: "Low space under",
            help:
                "Under this much free space the rail's Activity button says so, and pressed it opens the Disk page with what could go — nothing is ever cleaned on its own. Critical under half of it. Read once a minute while a window shows: the volume's free space, never a walk.",
            kind: .integer(1...500, step: 1, unit: "GB"), defaultValue: .int(10), requires: "disk.enabled"),
        SettingSpec(
            key: "disk.lowSpaceNotifies", section: .disk, group: "Disk", title: "Notify when space runs low",
            help:
                "One notification when a volume your checkouts are on goes under the line — not again until it has been above it. A command that fails for want of space marks its tab either way.",
            kind: .toggle, defaultValue: .bool(true), requires: "disk.enabled"),
        SettingSpec(
            key: "disk.history", section: .disk, group: "Disk", title: "Keep what grew",
            help:
                "What Grew compares now with an earlier checkpoint: bytes per checkout and class, per tool and per agent — no folder's name below a class. One is kept when the page closes after a reading, at most one an hour, for 90 days, in Overterm's own folder. Off: compared for this session only, and the kept file goes.",
            kind: .toggle, defaultValue: .bool(true), requires: "disk.enabled"),
        SettingSpec(
            key: "disk.keptReadings", section: .disk, group: "Disk", title: "Show the last readings at launch",
            help:
                "Checkouts shows each checkout's last reading from an earlier launch, marked with its age, until it is read again: bytes per checkout and class — no folder's name below a class —, at most 200 checkouts for 30 days, in Overterm's own folder. Off: nothing is shown before a reading, and the kept file goes.",
            kind: .toggle, defaultValue: .bool(true), requires: "disk.enabled"),
        SettingSpec(
            key: "disk.agentAccess", section: .disk, group: "Agents", title: "Agents can read disk use — their own checkout's and the volume's",
            help:
                "Agents started from Overterm can ask how much room the volume has and what in their own checkout takes it, through MCP (disk_free, disk_checkout, disk_worktrees) — sizes, classes and paths relative to their checkout; of their repository's other worktrees only names and totals. Read only: nothing is removed.",
            kind: .toggle, defaultValue: .bool(true), requires: "disk.enabled", heldWhenEditedOutside: true),
    ]

    /// Activity (docs/design/activity/analysis.md, 6.13).
    private static let activity: [SettingSpec] = [
        SettingSpec(
            key: "activity.enabled", section: .activity, group: "Activity", title: "Activity in Overterm",
            help:
                "Every process and port on this Mac, on a page of its own, read only while it shows. Off: no page, no switcher, no Command Palette items, no agents' reads. What keeps reading: Tab Info, the pane pills and the left-behind notes read your tabs' own processes while a window is visible, and briefly when a tab closes or an agent finishes; the Terraform header walks a pane where terraform runs; and a port's Free…, Docker's port check and a port's holder read the Mac once when you use them.",
            kind: .toggle, defaultValue: .bool(true), heldWhenEditedOutside: true),
        SettingSpec(
            key: "activity.interval", section: .activity, group: "Activity", title: "Read every",
            help:
                "How often the page reads the Mac while it shows, and the tabs' own processes are read. Faster costs more: about 1% of one core at 2 s while the page shows, about twice that at 1 s (measured on an M1 Max).",
            kind: .choice([.init(value: "1", label: "1 second"), .init(value: "2", label: "2 seconds"), .init(value: "5", label: "5 seconds")]),
            defaultValue: .string("2")),
        SettingSpec(
            key: "activity.everyone", section: .activity, group: "Activity", title: "Other users' processes too",
            help: "Other users' and macOS's processes, names only: their numbers are theirs.", kind: .toggle, defaultValue: .bool(true),
            requires: "activity.enabled"),
        SettingSpec(
            key: "activity.appServices", section: .activity, group: "Activity", title: "Count apps' helper services under the app",
            help:
                "Count apps' helper services and virtual machines (WebKit content, Docker's VM) under the app responsible for them — a private interface; turns itself off if it fails.",
            kind: .toggle, defaultValue: .bool(true), requires: "activity.enabled"),
        SettingSpec(
            key: "activity.otherListeners", section: .activity, group: "Activity", title: "Every user's listening ports",
            help:
                "Root's, macOS's and other users' listening ports in Listening, read by macOS's nettop every 10 s while Listening shows — names, pids and ports only. An answer that lacks your own listeners is said to be unknown, never believed.",
            kind: .toggle, defaultValue: .bool(true), requires: "activity.enabled"),
        SettingSpec(
            key: "activity.unixSockets", section: .activity, group: "Activity", title: "Unix-socket listeners",
            help:
                "Unix-socket listeners in Listening: who holds a socket file (a database's /tmp/.s.PGSQL.5432, docker.sock, the kubectl proxies'). Your processes' only; hundreds on a busy Mac.",
            kind: .toggle, defaultValue: .bool(false), requires: "activity.enabled"),
        SettingSpec(
            key: "activity.leftBehindNotice", section: .activity, group: "Activity", title: "Say what an agent left running",
            help:
                "When an agent finishes and leaves processes running — a server its tool started — the tab says so (\"Claude finished — left node :3001 running\"), in the Inbox too, with Show for Activity's Left Behind. Nothing is ever stopped on its own.",
            kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "activity.agentAccess", section: .activity, group: "Agents", title: "Agents can read processes and ports",
            help:
                "Agents started from Overterm can ask who holds a port, which of their checkout's servers are theirs and what was left running, through MCP (port_holder, port_list, proc_mine, proc_left_behind, proc_list) — read only, masked; outside their own checkout, only a folder's name and processes' names, pids, owners and ports, other apps as totals.",
            kind: .toggle, defaultValue: .bool(true), requires: "activity.enabled", heldWhenEditedOutside: true),
        SettingSpec(
            key: "activity.agentWrites", section: .activity, group: "Agents", title: "Agents can ask to change their own processes — stop them",
            help:
                "An agent may ask to stop a process it started — its own, under it in its pane — through MCP (proc_stop): each asked in its window, Cancel the default, naming the agent and the process; KILL only after a TERM, the pid typed. Never another tab's, a container, Overterm's own or macOS's. Off by default.",
            kind: .toggle, defaultValue: .bool(false), requires: "activity.agentAccess", heldWhenEditedOutside: true),
    ]

    private static let terraform: [SettingSpec] = [
        SettingSpec(
            key: "terraform.enabled", section: .terraform, group: "Terraform", title: "Terraform in Overterm",
            help:
                "The checkout's roots in the sidebar, their workspaces and backends, which are production, and a header over any pane where terraform runs. Nothing is read until the panel opens, and no terraform runs but `terraform version`.",
            kind: .toggle, defaultValue: .bool(true), heldWhenEditedOutside: true),
        SettingSpec(
            key: "terraform.path", section: .terraform, group: "Terraform", title: "terraform",
            help:
                "The terraform Overterm runs, as an absolute path. Empty: mise's where a version file asks for one, else the first on your shell's PATH.",
            kind: .text(placeholder: "/opt/homebrew/bin/terraform", monospaced: true), defaultValue: .string(""), requires: "terraform.enabled",
            heldWhenEditedOutside: true),
        SettingSpec(
            key: "terraform.tflintPath", section: .terraform, group: "Lint", title: "tflint",
            help:
                "The tflint a root's Lint runs, as an absolute path. Empty: mise's where the root's version files name it, else the first on your shell's PATH. Overterm never installs or downloads it; Lint runs it only on a press, with no credential, a scratch HOME and nothing fetched.",
            kind: .text(placeholder: "/opt/homebrew/bin/tflint", monospaced: true), defaultValue: .string(""), requires: "terraform.enabled",
            heldWhenEditedOutside: true),
        SettingSpec(
            key: "terraform.trivyPath", section: .terraform, group: "Lint", title: "trivy",
            help:
                "The trivy a root's Lint runs, as an absolute path. Empty: mise's where the root's version files name it, else the first on your shell's PATH. Overterm never installs or downloads it; Lint runs it only on a press, with no credential, a scratch HOME and nothing fetched.",
            kind: .text(placeholder: "/opt/homebrew/bin/trivy", monospaced: true), defaultValue: .string(""), requires: "terraform.enabled",
            heldWhenEditedOutside: true),
        SettingSpec(
            key: "terraform.checkovPath", section: .terraform, group: "Lint", title: "checkov",
            help:
                "The checkov a root's Lint runs, as an absolute path. Empty: mise's where the root's version files name it, else the first on your shell's PATH. Overterm never installs or downloads it; Lint runs it only on a press, with no credential, a scratch HOME and nothing fetched.",
            kind: .text(placeholder: "/opt/homebrew/bin/checkov", monospaced: true), defaultValue: .string(""), requires: "terraform.enabled",
            heldWhenEditedOutside: true),
        SettingSpec(
            key: "terraform.productionPattern", section: .terraform, group: "Production", title: "Production names",
            help:
                "A regular expression matched against a root's workspace, path, backend bucket, key and organisation, var files, AWS_PROFILE and its providers' profile or project: a root it matches is production, and so is its state in every worktree. Empty, the default: no root is production by its names — mark one in its Settings, or here.",
            kind: .text(placeholder: #"(^|[-_/])prod\d*([-_/]|$)"#, monospaced: true), defaultValue: .string(""), requires: "terraform.enabled",
            heldWhenEditedOutside: true),
        SettingSpec(
            key: "terraform.productionAccounts", section: .terraform, group: "Production", title: "Production AWS accounts",
            help: "Account IDs: a root whose provider or backend names one in an ARN is production. Empty, no root is production by its account.",
            kind: .list(placeholder: "123456789012"), defaultValue: .list([]), requires: "terraform.enabled", heldWhenEditedOutside: true),
        SettingSpec(
            key: "terraform.roots", section: .terraform, group: "Roots", title: "Each root's own settings",
            help:
                "By the root's path in its repository (envs/prod): a display name; a class — production, the way to mark a root so, or remote, for one Overterm would call local; writable — every root is unless it says false: writable false makes a root plan-only, production included (production's applies are still asked, with the root's name typed). An agent's test with real providers runs on a remote root only where writable is set true.",
            kind: .entries(SettingEntries(noun: "root", fields: entryFields("terraform.roots"))), defaultValue: .entries([:]),
            requires: "terraform.enabled", heldWhenEditedOutside: true),
        SettingSpec(
            key: "terraform.newWorktreeInit", section: .terraform, group: "Worktrees", title: "Initialise a new task's roots for validate",
            help:
                "After New Task makes a worktree: each root whose init fetches nothing to look at first — every provider it and its local modules use in the committed lock file, every module local or a registry module at an exact version, none from git or elsewhere — gets terraform init -backend=false -lockfile=readonly, with no credential, no SSH agent and no workspace, so validate and the editor work there. It never reads the state or writes the lock file; a plan there needs Init first. Its panel says when a root has no state in this worktree, and how its lock file differs from another worktree's.",
            kind: .toggle, defaultValue: .bool(true), requires: "terraform.enabled"),
        SettingSpec(
            key: "terraform.agentWriteGuard", section: .terraform, group: "Agents", title: "Start agents with Terraform's writes denied",
            help:
                "In a checkout with a production root — or one not read yet — Claude Code started from Overterm (New Task, an agent tab, a resumed one) gets --disallowedTools rules for terraform, tofu and terragrunt apply, destroy, import, taint, force-unlock, state, workspace delete, refresh, test, -auto-approve and state migration — for that launch only; nothing is written to its settings. opencode gets the same as OPENCODE_PERMISSION deny rules, Gemini CLI as an --admin-policy file (not where an administrator's Gemini policies are installed); Codex and pi have no per-command deny and are said unguarded on their pane. Unverified against Claude Code itself: its parser takes the rules, but whether each one matches, and holds under --dangerously-skip-permissions, is its documentation's word, not tested here. A script, bash -c or make apply get around it, and Codex has no such flag: its pane says \"terraform writes not guarded\". Either way the pane header and the Inbox show an agent's terraform, and Overterm never answers its ask.",
            kind: .toggle, defaultValue: .bool(true), requires: "terraform.enabled", heldWhenEditedOutside: true),
        SettingSpec(
            key: "terraform.agentAccess", section: .terraform, group: "Agents", title: "Agents can read the checkout's Terraform",
            help:
                "An agent started from Overterm that takes MCP servers — not pi; Gemini CLI unless a Gemini system defaults file is in place — gets MCP tools for its own checkout: tf_roots (roots, classes, backends), tf_fmt_check, tf_validate (no credential; only where the root is initialised and its lock file committed — never init), tf_plan_summary and tf_plan_resource (Overterm's plan, or one it saved, masked: never a sensitive value), tf_run_status and tf_why. tf_plan runs a plan in Overterm: the root's providers and data sources run with your credentials, outside the agent's sandbox — so its first plan of each root this session is asked first — on the agent's window when it is in front, else in the Inbox —, naming the profile and what the code runs, and asked again when that grows; never on production. None applies, destroys or changes state.",
            kind: .toggle, defaultValue: .bool(true), requires: "terraform.enabled", heldWhenEditedOutside: true),
    ]

    private static let clipboard: [SettingSpec] = [
        SettingSpec(
            key: "clipboard.history", section: .clipboard, group: "Clipboard History", title: "Keep a history of what you copy",
            help:
                "Off by default. On, Overterm looks at the clipboard's change count a few times a second and keeps what you copy — text and images — in a file in Overterm's folder, and its key opens the history over whatever app is in front. The file is 0600: other users can't read it, but anything running as you can — an agent's shell included. Agents get no tool for it. Off, nothing is watched, no key is taken and nothing is kept; turning it off offers to delete what was kept.",
            kind: .toggle, defaultValue: .bool(false), heldWhenEditedOutside: true),
        SettingSpec(
            key: "clipboard.hotkey", section: .clipboard, group: "Clipboard History", title: "Key that opens it, in any app",
            help:
                "Taken from every app while the history is on — in a terminal pane too. Raycast and Alfred use the same key by default: if another app has it, this page says so.",
            kind: .shortcut, defaultValue: .string(ClipboardOptions.defaultHotKey), requires: "clipboard.history", heldWhenEditedOutside: true),
        SettingSpec(
            key: "clipboard.maxItems", section: .clipboard, group: "Clipboard History", title: "Items kept",
            help: "The oldest go first; pinned ones are never counted or dropped.", kind: .integer(50...5000, step: 50, unit: "items"),
            defaultValue: .int(500), requires: "clipboard.history", heldWhenEditedOutside: true),
        SettingSpec(
            key: "clipboard.retentionDays", section: .clipboard, group: "Clipboard History", title: "Kept for",
            help: "Items older than this are dropped; pinned ones stay. 0 keeps them until the count above is reached.",
            kind: .integer(0...365, step: 1, unit: "days"), defaultValue: .int(0), requires: "clipboard.history", heldWhenEditedOutside: true),
        SettingSpec(
            key: "clipboard.maxImageMB", section: .clipboard, group: "Clipboard History", title: "Largest image kept",
            help: "A bigger image stays on the clipboard but isn't kept in the history, and the history says so.",
            kind: .integer(1...50, step: 1, unit: "MB"), defaultValue: .int(2), requires: "clipboard.history"),
        SettingSpec(
            key: "clipboard.recordSecrets", section: .clipboard, group: "Privacy", title: "Keep copies that look like passwords or tokens",
            help:
                "Off by default: a copy a password manager marks as concealed or passing, and text that looks like a credential (an API key, a token, a JWT, a private key, password=…), is not kept. On, they are kept with the rest, marked with a lock and hidden until you show one — hidden on screen only: they are stored in the history's file as text, readable by anything running as you. Turning it off offers to delete those kept. Overterm's own secrets — a Kubernetes Secret's value, a database column named like a password, a pane that printed Terraform's secrets or one pinned to a cluster — are never kept, and the apps below never are.",
            kind: .toggle, defaultValue: .bool(false), requires: "clipboard.history", heldWhenEditedOutside: true),
        SettingSpec(
            key: "clipboard.excludedApps", section: .clipboard, group: "Privacy", title: "Never keep copies made in",
            help: "Apps by bundle identifier: what is copied while one of them is in front is never kept. Password managers are listed to begin with.",
            kind: .list(placeholder: "com.example.app"), defaultValue: .list(ClipboardOptions.defaultExcludedApps), requires: "clipboard.history",
            heldWhenEditedOutside: true),
    ]

    private static let notifications: [SettingSpec] = [
        SettingSpec(
            key: "notifications.enabled", section: .notifications, group: "When a tab needs you", title: "Notify while Overterm is in the background",
            kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "notifications.waiting", section: .notifications, group: "When a tab needs you", title: "…when an agent waits for you",
            kind: .toggle, defaultValue: .bool(true), requires: "notifications.enabled"),
        SettingSpec(
            key: "notifications.finished", section: .notifications, group: "When a tab needs you", title: "…when work finishes",
            help: "An agent done, or a command that ran long enough — below.", kind: .toggle, defaultValue: .bool(true),
            requires: "notifications.enabled"),
        SettingSpec(
            key: "notifications.longCommandSeconds", section: .notifications, group: "When a tab needs you",
            title: "A command's end is news after",
            help: "A command that ran at least this long marks its tab when it ends, as an agent finishing does.",
            kind: .integer(1...3600, step: 5, unit: "s"), defaultValue: .int(10)),
        SettingSpec(
            key: "notifications.failed", section: .notifications, group: "When a tab needs you", title: "…when something fails",
            kind: .toggle, defaultValue: .bool(true), requires: "notifications.enabled"),
        SettingSpec(
            key: "notifications.sound", section: .notifications, group: "When a tab needs you", title: "Play a sound with a notification",
            help: "Off, no notification has one, whatever is picked below.", kind: .toggle, defaultValue: .bool(true),
            requires: "notifications.enabled"),
        SettingSpec(
            key: "notifications.soundWaiting", section: .notifications, group: "When a tab needs you", title: "Sound when an agent waits for you",
            kind: .choice(NotificationSound.options), defaultValue: .string(NotificationSound.standard.id), requires: "notifications.sound"),
        SettingSpec(
            key: "notifications.soundFinished", section: .notifications, group: "When a tab needs you", title: "Sound when work finishes",
            kind: .choice(NotificationSound.options), defaultValue: .string(NotificationSound.standard.id), requires: "notifications.sound"),
        SettingSpec(
            key: "notifications.soundFailed", section: .notifications, group: "When a tab needs you", title: "Sound when something fails",
            kind: .choice(NotificationSound.options), defaultValue: .string(NotificationSound.standard.id), requires: "notifications.sound"),
        SettingSpec(
            key: "notifications.answers", section: .notifications, group: "When a tab needs you",
            title: "Answer a waiting agent from its notification",
            help:
                "The agent's own choices as the notification's buttons where Overterm read them off its screen, else a reply field where the Inbox takes one, and Open. An answer is typed only if the screen still asks the same question, never into a pane where no agent was seen, never at a Terraform write; otherwise its tab opens. Only on this Mac: nothing leaves it.",
            kind: .toggle, defaultValue: .bool(true), requires: "notifications.enabled"),
        SettingSpec(
            key: "notifications.inApp", section: .notifications, group: "While Overterm is in front",
            title: "Show a notice when a tab you can't see starts waiting",
            help: "The tab, its agent, what it asks and Open, in the window's corner. Held as notifications are while a group has focus.",
            kind: .toggle, defaultValue: .bool(true)),
        SettingSpec(
            key: "notifications.quietMinutes", section: .notifications, group: "Quiet agents", title: "An agent is quiet after",
            help:
                "An agent that seems to be working but has shown nothing new this long — no new lines, no change on its screen, nothing written to its log — or that has waited for you this long, has a moon on its tab. 0 never marks one.",
            kind: .integer(0...240, step: 1, unit: "min"), defaultValue: .int(AgentQuiet.defaultMinutes)),
        SettingSpec(
            key: "notifications.quiet", section: .notifications, group: "Quiet agents", title: "Notify when an agent goes quiet",
            help: "Once each time, while Overterm is in the background.", kind: .toggle, defaultValue: .bool(false),
            requires: "notifications.enabled"),
        SettingSpec(
            key: "notifications.dockBadge", section: .notifications, group: "Dock", title: "Count tabs that need you on the Dock icon",
            kind: .toggle, defaultValue: .bool(true)),
    ]

    private static let updates: [SettingSpec] = [
        SettingSpec(
            key: "updates.checkDaily", section: .about, group: "Updates", title: "Check for updates once a day, at launch",
            help: "Releases come from GitHub, through your gh login.", kind: .toggle, defaultValue: .bool(true)),
        // Onboarding D-11: a switch of its own, about updates, not tips.
        SettingSpec(
            key: "updates.whatsNew", section: .about, group: "Updates", title: "Say what's new after an update",
            help: "A chip in the tab strip; never a window.", kind: .toggle, defaultValue: .bool(true)),
    ]

    /// UserDefaults keys (under "settings.") before settings.json, and their
    /// keys now: carried over once.
    package static let legacyKeys: [String: String] = [
        "restoreTabs": "general.restoreTabs", "restoreScrollback": "general.restoreScrollback",
        "newTabDirectory": "general.newTabDirectory", "confirmClose": "general.confirmClose",
        "notifications": "notifications.enabled", "dockBadge": "notifications.dockBadge",
        "checkForUpdates": "updates.checkDaily", "tabPeekGesture": "general.tabPeekGesture",
        "taskAgent": "agents.newTaskAgent", "claudeArguments": "agents.claudeArguments", "codexArguments": "agents.codexArguments",
        "worktreeLocation": "agents.worktreeLocation", "taskBase": "agents.newTaskBase",
        "fontFamily": "appearance.fontFamily", "fontSize": "appearance.fontSize", "theme": "appearance.theme",
        "windowPadding": "appearance.windowPadding", "cursorStyle": "appearance.cursorStyle",
        "unfocusedPaneDim": "appearance.unfocusedPaneDim",
    ]
}

/// `#rrggbb`, as settings.json and Ghostty write a colour.
package enum SettingsColor {
    package static func parse(_ text: String) -> (red: Double, green: Double, blue: Double)? {
        var hex = text.trimmingCharacters(in: .whitespaces)
        if hex.hasPrefix("#") { hex.removeFirst() }
        guard hex.count == 6, let value = UInt32(hex, radix: 16) else { return nil }
        return (Double((value >> 16) & 0xFF) / 255, Double((value >> 8) & 0xFF) / 255, Double(value & 0xFF) / 255)
    }

    package static func format(red: Double, green: Double, blue: Double) -> String {
        func byte(_ value: Double) -> Int { Int((min(max(value, 0), 1) * 255).rounded()) }
        return String(format: "#%02x%02x%02x", byte(red), byte(green), byte(blue))
    }
}
