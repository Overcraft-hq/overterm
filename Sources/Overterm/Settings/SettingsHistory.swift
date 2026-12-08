import Combine
import Foundation

/// Who wrote a security setting from inside the app (SET-N3): the page, its
/// JSON view, or a form of a feature's own. Said in the history's lines.
package struct SettingsWriter: Equatable, Sendable {
    package let name: String

    package init(_ name: String) { self.name = name }

    /// A row of the Settings page.
    package static let settingsPage = SettingsWriter("the Settings page")
    /// The Settings page's settings.json view, saved.
    package static let settingsJSON = SettingsWriter("settings.json on the Settings page")
    /// Kubernetes' Context Settings sheet, and the context list's Hide/Show.
    package static let kubernetesContexts = SettingsWriter("Kubernetes' Context Settings")
    /// Terraform's Root Settings sheet, from a root's card.
    package static let terraformRoots = SettingsWriter("Terraform's Root Settings")
    /// The sidebar rail's Hide menu item.
    package static let sidebar = SettingsWriter("the sidebar's menu")
    /// Start and the first run's setup.
    package static let setup = SettingsWriter("Overterm's setup")
    /// Anything else in the app that writes a setting.
    package static let overterm = SettingsWriter("Overterm")
}

/// One change to a security setting (`SettingSpec.heldWhenEditedOutside`),
/// as the history keeps it (SET-N3): when, which key, what happened, from
/// what to what — values summarised, masked (`Secrets`) and capped; an
/// entries or list setting by what it added, removed or changed by name,
/// never the whole value.
package struct SecuritySettingEvent: Codable, Equatable, Sendable, Identifiable {
    package enum Kind: String, Codable, Sendable {
        /// An outside edit kept with the banner's Keep.
        case kept
        /// An outside edit refused with Revert: the file written back.
        case reverted
        /// Changed in the app (`via` says where).
        case changed
    }

    package let date: Date
    package let key: String
    package let kind: Kind
    /// Who, for `changed`: `SettingsWriter.name`.
    package let via: String?
    /// The value before and after, summarised: a scalar's JSON, a list's
    /// or entries' count.
    package let from: String
    package let to: String
    /// What changed, a line each: names added and removed, entries
    /// changed field by field. Empty for a scalar.
    package let changes: [String]

    package var id: String { "\(date.timeIntervalSinceReferenceDate)-\(key)-\(kind.rawValue)" }

    /// The longest a summary or a line is kept.
    package static let maxLength = 200
    /// The most lines an event keeps; the rest counted.
    package static let maxChanges = 20

    package init(date: Date, key: String, kind: Kind, via: String?, from: String, to: String, changes: [String]) {
        self.date = date
        self.key = key
        self.kind = kind
        self.via = via
        self.from = from
        self.to = to
        self.changes = changes
    }

    /// The event for `key` going `old` → `new` (nil: its default), each
    /// value masked and summarised. Pure.
    package static func make(
        key: String, kind: Kind, via: SettingsWriter?, from old: SettingValue?, to new: SettingValue?, at date: Date = Date()
    ) -> SecuritySettingEvent {
        let fallback = SettingsSchema.byKey[key]?.defaultValue
        let before = (old ?? fallback).map(masked)
        let after = (new ?? fallback).map(masked)
        var lines: [String] = []
        if before?.list != nil || before?.entries != nil || after?.list != nil || after?.entries != nil {
            lines = HeldSetting.change(from: before, to: after).map(\.text)
        }
        if lines.count > maxChanges {
            let more = lines.count - (maxChanges - 1)
            lines = Array(lines.prefix(maxChanges - 1)) + ["…and \(more) more"]
        }
        return SecuritySettingEvent(
            date: date, key: key, kind: kind, via: via?.name, from: summary(before), to: summary(after), changes: lines.map(safe))
    }

    /// A value as one short phrase: a scalar's JSON, a list's or entries' count.
    package static func summary(_ value: SettingValue?) -> String {
        switch value {
        case nil: return "unset"
        case .list(let names): return names.count == 1 ? "1 name" : "\(names.count) names"
        case .entries(let entries): return entries.count == 1 ? "1 entry" : "\(entries.count) entries"
        case .records(let records): return records.count == 1 ? "1 record" : "\(records.count) records"
        case let scalar?: return safe(scalar.json)
        }
    }

    /// An entry's or a record's field whose name says it holds a secret,
    /// masked: none should, by design, but the history is a file.
    package static func masked(_ value: SettingValue) -> SettingValue {
        switch value {
        case .entries(let entries):
            return .entries(
                entries.mapValues { fields in
                    Dictionary(uniqueKeysWithValues: fields.map { ($0.key, Secrets.isSecretColumn($0.key) ? .string(Secrets.mask("x")) : masked($0.value)) })
                })
        case .records(let records):
            return .records(
                records.map { record in
                    Dictionary(uniqueKeysWithValues: record.map { ($0.key, Secrets.isSecretColumn($0.key) ? Secrets.mask($0.value) : $0.value) })
                })
        default:
            return value
        }
    }

    /// Text as the history keeps it: every token shape and URL password
    /// masked, every character visible, cut at `maxLength`.
    /// JSON's escaped slashes read as slashes first, so a path reads as a
    /// path and a URL's password is found.
    package static func safe(_ text: String) -> String {
        let plain = text.replacingOccurrences(of: "\\/", with: "/")
        let shown = VisibleText.displayed(Secrets.maskURLs(in: Secrets.maskTokens(in: plain).text))
        return shown.count > maxLength ? String(shown.prefix(maxLength)) + "…" : shown
    }

    /// The event in words, for the list: "Kept an outside edit", "Changed on the Settings page".
    package var said: String {
        switch kind {
        case .kept: "Kept an edit made outside Overterm"
        case .reverted: "Reverted an edit made outside Overterm"
        case .changed: "Changed in \(via ?? SettingsWriter.overterm.name)"
        }
    }
}

/// The security settings' history (SET-N3): a JSON line an event in
/// `settings-history.jsonl` beside settings.json — the support folder, an
/// isolated run's or a unit test's own (`AppEnvironment.supportDirectory`
/// through `Settings.sharedURL`) —, 0600, the newest `limit` kept. Written
/// only by `Settings` as it applies a change; never by an agent (no MCP
/// tool), read only while Settings ▸ General's list shows. A file that
/// can't be read is said, never a crash, and never stops a setting from
/// changing: a line that doesn't parse is counted and kept as it is.
package final class SettingsHistory {
    package let url: URL
    package let limit: Int

    package init(url: URL, limit: Int = 1000) {
        self.url = url
        self.limit = limit
    }

    /// What reading found: the events newest first, and how many lines
    /// couldn't be read (nil: the file itself couldn't be).
    package struct Reading: Equatable {
        package var events: [SecuritySettingEvent] = []
        package var unreadable = 0
        package var problem: String?
    }

    private static let encoder: JSONEncoder = {
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        encoder.outputFormatting = [.sortedKeys, .withoutEscapingSlashes]
        return encoder
    }()

    private static let decoder: JSONDecoder = {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return decoder
    }()

    /// Every event, newest first.
    package func read() -> Reading {
        guard FileManager.default.fileExists(atPath: url.path) else { return Reading() }
        guard let data = try? Data(contentsOf: url) else {
            return Reading(problem: "\(url.lastPathComponent) couldn't be read.")
        }
        var reading = Reading()
        for line in String(decoding: data, as: UTF8.self).split(separator: "\n", omittingEmptySubsequences: true) {
            if let event = try? Self.decoder.decode(SecuritySettingEvent.self, from: Data(line.utf8)) {
                reading.events.append(event)
            } else {
                reading.unreadable += 1
            }
        }
        reading.events.reverse()
        if reading.unreadable > 0 {
            reading.problem =
                "\(reading.unreadable) line\(reading.unreadable == 1 ? "" : "s") of \(url.lastPathComponent) couldn't be read, so \(reading.unreadable == 1 ? "it isn't" : "they aren't") listed."
        }
        return reading
    }

    /// `events` added at the end, the newest `limit` lines kept — lines it
    /// can't read included, as they were. False when it couldn't be
    /// written; the setting changes anyway.
    @discardableResult
    package func append(_ events: [SecuritySettingEvent]) -> Bool {
        guard !events.isEmpty else { return true }
        let added = events.compactMap { try? Self.encoder.encode($0) }.map { String(decoding: $0, as: UTF8.self) }
        let existing = (try? Data(contentsOf: url)).map { String(decoding: $0, as: UTF8.self) } ?? ""
        let lines = existing.split(separator: "\n", omittingEmptySubsequences: true).map(String.init) + added
        let kept = lines.suffix(limit)
        let text = kept.joined(separator: "\n") + "\n"
        return write(Data(text.utf8))
    }

    /// Written whole through a file made 0600 beside it, then moved over:
    /// never readable by others, not even for a moment.
    private func write(_ data: Data) -> Bool {
        let manager = FileManager.default
        let directory = url.deletingLastPathComponent()
        try? manager.createDirectory(at: directory, withIntermediateDirectories: true)
        let temporary = directory.appendingPathComponent(".\(url.lastPathComponent).\(UUID().uuidString)")
        guard manager.createFile(atPath: temporary.path, contents: data, attributes: [.posixPermissions: 0o600]) else { return false }
        guard rename(temporary.path, url.path) == 0 else {
            try? manager.removeItem(at: temporary)
            return false
        }
        try? manager.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
        return true
    }
}

/// What Settings ▸ General's "Security settings history" shows: the file
/// read only while the list is on screen (`show`/`hide`), again when a new
/// event is written then; nothing held once it hides.
@MainActor
package final class SecuritySettingsHistoryModel: ObservableObject {
    package static let shared = SecuritySettingsHistoryModel()

    @Published package private(set) var reading = SettingsHistory.Reading()
    @Published package private(set) var isShown = false
    private var settings: Settings?
    private var subscription: AnyCancellable?

    package init() {}

    /// The list came on screen: read now, and at each new event.
    package func show(_ settings: Settings) {
        self.settings = settings
        isShown = true
        subscription = settings.historyChanged.sink { [weak self] in self?.read() }
        read()
    }

    /// The list left the screen: nothing read or kept.
    package func hide() {
        isShown = false
        subscription = nil
        settings = nil
        reading = SettingsHistory.Reading()
    }

    private func read() {
        guard isShown, let settings else { return }
        reading = settings.history.read()
    }
}
