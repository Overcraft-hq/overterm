import Combine
import Foundation

/// What Settings sets, kept as VS Code keeps it: settings.json in the
/// support directory (an isolated run has its own), holding only what
/// differs from the defaults (SettingsSchema). The Settings page edits it;
/// so can anyone, by hand — comments are fine, and a change made outside
/// the app applies at once. A file that doesn't parse is never written
/// over: the last good settings stay and the page says what is wrong.
///
/// Appearance and Terminal values are Ghostty options: unset leaves the
/// user's Ghostty config in charge, a value overrides it (written to
/// `ghosttyOverridesFile`, loaded after the user's config).
///
/// Except a security setting (`SettingSpec.heldWhenEditedOutside`): any
/// agent can write settings.json, so one changed there — not by the page,
/// not by a sheet of the app's — is held (`held`): the value before stays
/// in effect until a window's banner Keeps the new one, or Revert writes
/// the old one back (docs/design/terraform/analysis.md 5.8, D-7).
@MainActor
package final class Settings: ObservableObject {
    package static let shared = Settings(url: sharedURL, legacy: AppEnvironment.defaults)

    /// settings.json in the support folder — an isolated run's own, a unit
    /// test's included: a test that sets a value must never write, or turn
    /// off, what the running Overterm reads.
    package static var sharedURL: URL { AppEnvironment.supportDirectory.appendingPathComponent("settings.json") }

    package enum NewTabDirectory: String, CaseIterable, Identifiable {
        /// The selected tab's directory.
        case current
        case home
        package var id: String { rawValue }
    }

    package enum CloseConfirmation: String, CaseIterable, Identifiable {
        case always
        /// Only when something runs in what closes.
        case whenRunning
        package var id: String { rawValue }
    }

    /// Where New Task puts a worktree.
    package enum WorktreeLocation: String, CaseIterable, Identifiable {
        /// Next to the repository: `<repo>-wt-<branch>`.
        case sibling
        /// Inside it: `<repo>/.worktrees/<branch>`, locally ignored.
        case inside
        package var id: String { rawValue }
    }

    package let url: URL
    /// What the file sets, each value valid for its setting.
    @Published package private(set) var values: [String: SettingValue] = [:]
    /// What is wrong with the file: it doesn't parse (and nothing in it
    /// applies), or a setting's value can't be used (that one doesn't).
    @Published package private(set) var problems: [String] = []
    /// The keys whose values changed, as they change — from the page, or
    /// from the file edited by hand.
    package let changes = PassthroughSubject<Set<String>, Never>()
    /// The security settings the file changed outside the page, by key:
    /// waiting for Keep or Revert, the value before still in effect.
    @Published package private(set) var held: [String: HeldSetting] = [:]
    /// The file's own values of the security settings, not fitted, as
    /// last taken: what Revert writes back. Kept on disk too
    /// (`confirmedURL`), so a change made while Overterm isn't running —
    /// or left unanswered at quit — is held at the next launch.
    private var taken: [String: SettingValue] = [:]
    private var recorded: String?
    /// Of `taken`, the marks of production nobody can understand
    /// (`SettingsMarks`), as JSON: what a `SettingValue` can't hold too.
    /// On disk beside it. Settled only by the person: the mark set in the
    /// app, or a Keep.
    private var takenUnclear: [String: String] = [:]
    /// The file couldn't be read at launch, and no earlier word of the
    /// person's is kept: it may hold a mark. Kept in the record until the
    /// marks are answered: another launch doesn't answer them.
    private var neverRead = false
    /// Why each mark of production that wasn't understood wasn't, by key,
    /// in words — "not read", which is never "nothing marked": what holds
    /// agents back on production does so while this isn't empty.
    @Published package private(set) var marksNotRead: [String: String] = [:]

    /// The security settings' values last confirmed, beside settings.json
    /// in the support folder (an isolated run's own): no secret, only what
    /// a later launch holds the file against.
    package var confirmedURL: URL { url.deletingLastPathComponent().appendingPathComponent("settings-confirmed.json") }

    /// Every change to a security setting — kept, reverted, or changed in
    /// the app, and by what — beside settings.json in the support folder
    /// (an isolated run's, a unit test's own): `settings-history.jsonl`,
    /// 0600, the newest 1,000 (SET-N3). Written only here, as a change
    /// applies; a write that fails never stops the change.
    package private(set) lazy var history = SettingsHistory(url: url.deletingLastPathComponent().appendingPathComponent("settings-history.jsonl"))
    /// Says the history has new events, for the list on screen to read it again.
    package let historyChanged = PassthroughSubject<Void, Never>()

    /// The file as last read or written, to tell an outside edit from our own.
    private var knownText: String?
    private var watcher: DirectoryWatcher?

    package init(url: URL, legacy: UserDefaults? = nil, watch: Bool = true) {
        self.url = url
        if let legacy { Self.migrate(from: legacy, to: url) }
        load()
        if watch {
            // FSEvents follows a directory that exists. Until the app had
            // written something of its own there was none, and a
            // settings.json put there by hand went unnoticed until the next
            // launch — which used to be hidden by the snippets file being
            // written on a first run.
            let directory = url.deletingLastPathComponent()
            try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            watcher = DirectoryWatcher(root: directory, latency: 0.2) { [weak self] _ in self?.reloadIfChanged() }
        }
    }

    // MARK: Reading

    /// The setting's value: the file's, else its default.
    package func value(_ key: String) -> SettingValue? {
        values[key] ?? SettingsSchema.byKey[key]?.defaultValue
    }

    /// The setting as the file has it, not fitted: an entry's fields this
    /// build doesn't know, or whose value it can't use, are still there —
    /// for an edit that writes the whole value back and must keep what it
    /// didn't change. The default when the file doesn't set it; nil when
    /// the file doesn't parse, or the value isn't one a setting holds.
    /// A security setting's is the file's value last taken — the value
    /// before while one is held, never one the watcher hasn't seen yet: an
    /// edit made in the app builds on what is in effect, never on an
    /// agent's change it would then write as the app's own.
    package func fileValue(_ key: String) -> SettingValue? {
        guard let object = try? SettingsJSON.object(from: fileText) else { return nil }
        if SettingsSchema.byKey[key]?.heldWhenEditedOutside == true { return taken[key] ?? SettingsSchema.byKey[key]?.defaultValue }
        guard let raw = object[key] else { return SettingsSchema.byKey[key]?.defaultValue }
        return SettingValue(json: raw)
    }

    /// Whether the file sets it (Settings shows a reset for those).
    package func isSet(_ key: String) -> Bool { values[key] != nil || takenUnclear[key] != nil }

    package func bool(_ key: String) -> Bool { value(key)?.bool ?? false }
    package func string(_ key: String) -> String { value(key)?.string ?? "" }
    package func number(_ key: String) -> Double? { value(key)?.number }

    /// Whether a setting another one `requires` is in effect: a toggle on,
    /// a file or a text chosen, a number moved off its default (an opacity
    /// below 1).
    package func isInEffect(_ key: String) -> Bool {
        switch value(key) {
        case .bool(let flag): flag
        case .string(let text): !text.isEmpty
        case .int, .double: value(key)?.number != SettingsSchema.byKey[key]?.defaultValue?.number
        case .list(let items): !items.isEmpty
        case .entries(let entries): !entries.isEmpty
        case .records(let records): !records.isEmpty
        case nil: false
        }
    }

    /// The file's text, for the JSON view; a fresh one when there is none.
    package var fileText: String { (try? String(contentsOf: url, encoding: .utf8)) ?? "{\n}\n" }

    // MARK: Writing

    /// Sets `key` (nil: back to its default), editing the file in place.
    /// The app's own edit: a held `key` takes this value, not the file's.
    /// False when it isn't in effect: refused (a file that doesn't parse,
    /// an unknown key) or not written — then nothing is applied either.
    /// `writer`: who, for a security setting's history (`SettingsHistory`).
    @discardableResult
    package func set(_ key: String, _ value: SettingValue?, by writer: SettingsWriter = .overterm) -> Bool {
        guard let spec = SettingsSchema.byKey[key] else { return false }
        // An outside edit the watcher hasn't reported yet is held first:
        // this write must not carry it in as the app's own.
        reloadIfChanged()
        let stored = value == spec.defaultValue ? nil : value
        guard values[key] != stored || held[key] != nil || takenUnclear[key] != nil else { return true }
        // A file that doesn't parse is the user's to fix, not ours to lose.
        guard problemsParsing == false else { return false }
        // One entry's edit writes them all: not over one it can't carry.
        guard stored?.entries == nil || !losesUnclear(key) else { return false }
        let current = (try? String(contentsOf: url, encoding: .utf8)) ?? "{\n}\n"
        guard let text = SettingsJSON.edited(current, key: key, json: stored?.json, members: stored?.members), write(text) else { return false }
        apply(text, trusting: .keys([key], by: writer))
        return true
    }

    /// Every one of `keys` back to its default in one write (SET-G7, a
    /// section's Reset): each line taken out of the file in place, the
    /// rest of it — comments, order, other settings — kept. The app's own
    /// edit, as `set(key, nil)` is for each: a held key takes its default.
    /// False when it isn't in effect: a file that doesn't parse, or a
    /// write that failed — nothing applied then.
    @discardableResult
    package func reset(_ keys: [String], by writer: SettingsWriter = .settingsPage) -> Bool {
        reloadIfChanged()
        let known = keys.filter { SettingsSchema.byKey[$0] != nil }
        guard !known.isEmpty else { return true }
        guard problemsParsing == false else { return false }
        let current = (try? String(contentsOf: url, encoding: .utf8)) ?? "{\n}\n"
        var text: String? = current
        for key in known.sorted() { text = text.flatMap { SettingsJSON.edited($0, key: key, json: nil) } }
        guard let written = text else { return false }
        guard written != current || known.contains(where: { held[$0] != nil || takenUnclear[$0] != nil }) else { return true }
        guard write(written) else { return false }
        apply(written, trusting: .keys(Set(known), by: writer))
        return true
    }

    /// The JSON view's Save: the text as typed, written even when it has
    /// problems — they are shown, and the good parts apply. A security
    /// setting is the person's own only where the text changes it from
    /// the file on disk: the view's draft is the file, an agent's edit
    /// included, so saving it as it was — a typo fixed elsewhere, another
    /// setting changed — isn't a Keep; that change is held as any outside
    /// edit, against the value in effect.
    /// False when the file couldn't be written: nothing applied, the
    /// text still the caller's.
    @discardableResult
    package func save(text: String) -> Bool {
        reloadIfChanged()
        let before = try? SettingsJSON.object(from: knownText ?? "")
        guard write(text) else { return false }
        apply(text, trusting: .savedText(before: before.map { Self.raw($0) }))
        return true
    }

    /// Re-reads the file now, as the watcher does on its own: an edit
    /// made outside the page, its security settings held.
    package func reload() { reloadIfChanged() }

    // MARK: Held security settings

    /// Keep: the held settings take the file's values. Only what the
    /// banner showed — a file changed again since is shown again first.
    package func keep(_ shown: [String: HeldSetting]) {
        reloadIfChanged()
        guard !shown.isEmpty, shown == held else { return }
        var next = values
        for (key, change) in shown {
            next[key] = change.proposed
            taken[key] = change.written
            takenUnclear[key] = change.unclearWritten
        }
        held = [:]
        neverRead = false
        let marks = marksNotRead
        sayMarks()
        let told = SettingsMarks.keys.filter { marks[$0] != marksNotRead[$0] }
        record()
        let now = Date()
        remember(
            shown.values.sorted { $0.key < $1.key }.map {
                SecuritySettingEvent.make(key: $0.key, kind: .kept, via: nil, from: $0.current, to: $0.proposed, at: now)
            })
        let changed = Set(shown.keys).filter { next[$0] != values[$0] }.union(told)
        values = next
        if !changed.isEmpty { changes.send(changed) }
    }

    /// Revert: the values before written back into the file, in place,
    /// as `set` writes. Nothing while the file doesn't parse (the page
    /// says so); the values before stay in effect meanwhile. The file
    /// written is read as anyone's: what isn't as before in it is held on,
    /// never called trusted.
    package func revert(_ shown: [String: HeldSetting]) {
        reloadIfChanged()
        guard !shown.isEmpty, shown == held, !problemsParsing else { return }
        var text: String? = fileText
        for change in shown.values.sorted(by: { $0.key < $1.key }) {
            text = text.flatMap {
                if let unclear = change.unclearBefore { return SettingsJSON.edited($0, key: change.key, json: unclear) }
                return SettingsJSON.edited($0, key: change.key, json: change.before?.json, members: change.before?.members)
            }
        }
        guard let written = text, write(written) else { return }
        apply(written, trusting: .outside)
        let now = Date()
        remember(
            shown.values.filter { held[$0.key] == nil }.sorted { $0.key < $1.key }.map {
                SecuritySettingEvent.make(key: $0.key, kind: .reverted, via: nil, from: $0.proposed, to: $0.current, at: now)
            })
    }

    /// `events` added to the history, said to the list on screen. A write
    /// that fails is the history's problem, never the setting's.
    private func remember(_ events: [SecuritySettingEvent]) {
        guard !events.isEmpty else { return }
        history.append(events)
        historyChanged.send()
    }

    private var problemsParsing = false

    /// False when the file couldn't be written; `knownText` then stays the file's.
    private func write(_ text: String) -> Bool {
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        do {
            try text.write(to: url, atomically: true, encoding: .utf8)
        } catch {
            return false
        }
        knownText = text
        return true
    }

    /// At launch: the file against the security settings last confirmed
    /// (`confirmedURL`) — what changed since, by anyone, is held, as the
    /// watcher would have. With no record yet (the first launch that
    /// keeps one) the file is taken as it is: nothing before to hold it
    /// against.
    private func load() {
        let text = try? String(contentsOf: url, encoding: .utf8)
        knownText = text
        let record = Self.readRecord(confirmedURL)
        if text == nil, FileManager.default.fileExists(atPath: url.path) {
            problemsParsing = true
            fileProblems = ["settings.json can't be read, so none of it applies until it can."]
        }
        guard let record else {
            if !problemsParsing { apply(text ?? "", trusting: .all) }
            neverRead = problemsParsing
            sayMarks()
            return
        }
        taken = record.taken
        takenUnclear = record.unclear
        neverRead = record.neverRead
        recorded = recordText
        for key in SettingsSchema.heldKeys {
            values[key] = taken[key].flatMap { Self.fit(key, $0) }
        }
        sayMarks()
        if !problemsParsing { apply(text ?? "", trusting: .outside) }
    }

    /// The security settings' raw values in a parsed file; absent: unset.
    private static func written(_ object: [String: Any]) -> [String: SettingValue] {
        var found: [String: SettingValue] = [:]
        for key in SettingsSchema.heldKeys { found[key] = object[key].flatMap { SettingValue(json: $0) } }
        return found
    }

    /// The same, as JSON, whatever they hold.
    private static func raw(_ object: [String: Any]) -> [String: String] {
        var found: [String: String] = [:]
        for key in SettingsSchema.heldKeys { found[key] = object[key].map(raw) }
        return found
    }

    private static func raw(_ value: Any) -> String { SettingsJSON.canonical(value) ?? "null" }

    /// Whether the mark in effect holds something a `SettingValue` can't:
    /// an edit of one entry, made from that, would drop it unseen.
    private func losesUnclear(_ key: String) -> Bool {
        guard let unclear = takenUnclear[key] else { return false }
        guard let object = try? SettingsJSON.object(from: "{\"value\": \(unclear)}"), let value = object["value"].flatMap({ SettingValue(json: $0) }),
            let kept = try? SettingsJSON.object(from: "{\"value\": \(value.json)}")["value"]
        else { return true }
        return Self.raw(kept) != unclear
    }

    /// `marksNotRead` and `problems`, from what was taken last and what the
    /// file says. A mark nobody understands written where there was none is
    /// not read either while it is held: nothing before it to go by.
    private func sayMarks() {
        var said: [String: String] = [:]
        for key in SettingsMarks.keys {
            if neverRead { said[key] = "settings.json couldn't be read" }
            let before = takenUnclear[key]
            guard let unclear = before ?? (taken[key] == nil ? held[key]?.unclearWritten : nil) else { continue }
            let value = try? SettingsJSON.object(from: "{\"value\": \(unclear)}")["value"]
            said[key] = SettingsMarks.fault(key, value) ?? "“\(key)” has a value Overterm can't use"
        }
        if marksNotRead != said { marksNotRead = said }
        let words = Set(said.values).sorted()
        // Said once: with what follows from it.
        let own = fileProblems.filter { line in !said.keys.contains { line.hasPrefix("\"\($0)\" ") && !line.hasPrefix("\"\($0)\" ›") } }
        let all = own + words.map { "\($0). \(SettingsMarks.consequence)" }
        if problems != all { problems = all }
    }

    /// The file's own problems; `problems` adds the marks not read.
    private var fileProblems: [String] = []

    /// A raw value as `apply` takes it, nil when the setting can't use it.
    private static func fit(_ key: String, _ value: SettingValue) -> SettingValue? {
        guard let spec = SettingsSchema.byKey[key] else { return nil }
        let fitted: SettingValue = if case .number = spec.kind, case .int(let int) = value { .double(Double(int)) } else { value }
        guard spec.problem(with: fitted) == nil else { return nil }
        return spec.fitted(fitted).value
    }

    private static func readRecord(_ url: URL) -> (taken: [String: SettingValue], unclear: [String: String], neverRead: Bool)? {
        guard let text = try? String(contentsOf: url, encoding: .utf8), let object = try? SettingsJSON.object(from: text) else { return nil }
        var unclear = (object[unclearKey] as? [String: String] ?? [:]).filter { SettingsMarks.keys.contains($0.key) }
        // One an earlier version took, and said nothing of.
        for key in SettingsMarks.keys where unclear[key] == nil && SettingsMarks.fault(key, object[key]) != nil {
            unclear[key] = object[key].map(raw)
        }
        return (written(object), unclear, object[neverReadKey] as? Bool ?? false)
    }

    /// The record's own key: each mark not understood, as JSON in a string.
    private static let unclearKey = "marks.notUnderstood"
    /// The record's own key: `neverRead`, while it is so.
    private static let neverReadKey = "marks.neverRead"

    private var recordText: String {
        var text = SettingsJSON.text(of: taken)
        if !takenUnclear.isEmpty {
            let fields = takenUnclear.keys.sorted().map { SettingValue.string($0).json + ": " + SettingValue.string(takenUnclear[$0]!).json }
            text = SettingsJSON.edited(text, key: Self.unclearKey, json: "{" + fields.joined(separator: ", ") + "}") ?? text
        }
        if neverRead { text = SettingsJSON.edited(text, key: Self.neverReadKey, json: "true") ?? text }
        return text
    }

    /// `taken` written down when it changed: what the next launch holds
    /// the file against.
    private func record() {
        let text = recordText
        guard recorded != text else { return }
        try? FileManager.default.createDirectory(at: confirmedURL.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? text.write(to: confirmedURL, atomically: true, encoding: .utf8)
        recorded = text
    }

    private func reloadIfChanged() {
        let text = try? String(contentsOf: url, encoding: .utf8)
        guard text != knownText else { return }
        knownText = text
        apply(text ?? "", trusting: .outside)
    }

    /// Whose text `apply` takes, and so which security settings it holds.
    private enum Trust {
        /// The file at launch.
        case all
        /// The app's own edit of these keys (`set`, Revert); the others
        /// as the file has them. `by`: who, for the history.
        case keys(Set<String>, by: SettingsWriter)
        /// The JSON view's Save: a security setting is its own only where
        /// the text changes it from the file before (nil: that file didn't
        /// parse, so nothing is) — the rest held as an outside edit.
        case savedText(before: [String: String]?)
        /// The file changed by someone else: every change held.
        case outside
    }

    /// Who a trusted change came from, for the history; nil: none to keep
    /// (the file at launch, Revert's own write, which keeps its own event).
    private static func writer(of trust: Trust) -> SettingsWriter? {
        switch trust {
        case .keys(_, let writer): writer
        case .savedText: .settingsJSON
        case .all, .outside: nil
        }
    }

    /// Takes the text's settings: every valid one, the rest reported; a
    /// security setting changed by someone else held (`Trust`).
    private func apply(_ text: String, trusting trust: Trust) {
        let object: [String: Any]
        do {
            object = try SettingsJSON.object(from: text)
        } catch {
            problemsParsing = true
            fileProblems = ["settings.json doesn't parse, so none of it applies until it does: \(error.message)"]
            sayMarks()
            return
        }
        problemsParsing = false
        var parsed: [String: SettingValue] = [:]
        var found: [String] = []
        for (key, raw) in object.sorted(by: { $0.key < $1.key }) {
            guard let spec = SettingsSchema.byKey[key] else {
                found.append("\"\(key)\" isn't a setting Overterm knows; it is left as it is.")
                continue
            }
            guard let value = SettingValue(json: raw) else {
                found.append("\"\(key)\" \(spec.problem(with: .string("")) ?? "has a value Overterm can't use").")
                continue
            }
            // A whole number where a fraction fits is fine (1 for 1.0).
            let fitted: SettingValue =
                if case .number = spec.kind, case .int(let int) = value { .double(Double(int)) } else { value }
            if let problem = spec.problem(with: fitted) {
                // Of a mark, what follows is said below.
                found.append("\"\(key)\" \(problem)" + (SettingsMarks.keys.contains(key) ? "." : "; its default applies."))
                continue
            }
            let (kept, fieldProblems) = spec.fitted(fitted)
            found += fieldProblems
            parsed[key] = kept
        }
        fileProblems = found
        var next = parsed
        var nextHeld: [String: HeldSetting] = [:]
        var events: [SecuritySettingEvent] = []
        let now = Date()
        for key in SettingsSchema.heldKeys {
            let written = object[key].flatMap { SettingValue(json: $0) }
            let trusted =
                switch trust {
                case .all: true
                case .keys(let keys, _): keys.contains(key)
                case .savedText(let before): before.map { $0[key] != object[key].map(Self.raw) } ?? false
                case .outside: false
                }
            let unclear = SettingsMarks.fault(key, object[key]) == nil ? nil : object[key].map(Self.raw)
            // A mark not understood is the same only as it was written: what
            // applies of it is nothing, and so is what applies of none.
            let isSame = unclear == takenUnclear[key] && (unclear != nil || parsed[key] == values[key])
            if trusted || isSame {
                taken[key] = written
                takenUnclear[key] = unclear
                // The app's own change of a security setting, in the history.
                let fallback = SettingsSchema.byKey[key]?.defaultValue
                if trusted, (parsed[key] ?? fallback) != (values[key] ?? fallback), let writer = Self.writer(of: trust) {
                    events.append(SecuritySettingEvent.make(key: key, kind: .changed, via: writer, from: values[key], to: parsed[key], at: now))
                }
                continue
            }
            next[key] = values[key]
            nextHeld[key] = HeldSetting(
                key: key, current: values[key], proposed: parsed[key], before: taken[key], written: written, unclearBefore: takenUnclear[key],
                unclearWritten: unclear, rawWritten: object[key].map(Self.raw))
        }
        if held != nextHeld { held = nextHeld }
        // Nothing of the person's before it: not before each mark is answered.
        if SettingsMarks.keys.allSatisfy({ nextHeld[$0] == nil }) { neverRead = false }
        let marks = marksNotRead
        sayMarks()
        // What goes by the marks looks again, their values the same or not.
        let told = Set(SettingsMarks.keys.filter { marks[$0] != marksNotRead[$0] })
        record()
        remember(events)
        let changed = Set(next.keys).union(values.keys).filter { next[$0] != values[$0] }.union(told)
        guard !changed.isEmpty else { return }
        values = next
        changes.send(changed)
    }

    // MARK: Before settings.json

    /// Carries the UserDefaults settings of earlier versions into
    /// settings.json — once: a flag keeps a deleted file from coming back.
    package static func migrate(from defaults: UserDefaults, to url: URL) {
        let flag = "settings.movedToFile"
        guard !defaults.bool(forKey: flag) else { return }
        defaults.set(true, forKey: flag)
        guard !FileManager.default.fileExists(atPath: url.path) else { return }
        var values: [String: SettingValue] = [:]
        for (old, key) in SettingsSchema.legacyKeys {
            guard let raw = defaults.object(forKey: "settings." + old), let spec = SettingsSchema.byKey[key],
                var value = SettingValue(json: raw)
            else { continue }
            if case .number = spec.kind, case .int(let int) = value { value = .double(Double(int)) }
            if case .integer = spec.kind, case .double(let double) = value { value = .int(Int(double)) }
            guard spec.problem(with: value) == nil, value != spec.defaultValue else { continue }
            values[key] = value
        }
        guard !values.isEmpty else { return }
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? SettingsJSON.text(of: values).write(to: url, atomically: true, encoding: .utf8)
    }

    // MARK: Typed, for the rest of the app

    package var restoreTabs: Bool { bool("general.restoreTabs") }
    package var restoreScrollback: Bool { restoreTabs && bool("general.restoreScrollback") }
    package var scrollbackLines: Int { Int(number("general.scrollbackLines") ?? 2000) }
    package var newTabDirectory: NewTabDirectory { NewTabDirectory(rawValue: string("general.newTabDirectory")) ?? .current }
    /// Seconds a closed tab's programs go on for (`CloseGrace`).
    package var closeGrace: Int { Int(number("general.closeGrace") ?? 30) }
    package var confirmClose: CloseConfirmation { CloseConfirmation(rawValue: string("general.confirmClose")) ?? .always }
    package var tabPeekGesture: TabPeekGesture.Fingers { TabPeekGesture.Fingers(rawValue: string("general.tabPeekGesture")) ?? .three }
    package var checkForUpdates: Bool { bool("updates.checkDaily") }
    /// The strip's "What's new in …" chip after an update (onboarding 7.9).
    package var whatsNewAfterUpdate: Bool { bool("updates.whatsNew") }
    /// The Start card and the tips (onboarding D-11): off, neither shows.
    package var tips: Bool { bool("general.tips") }

    package var notifications: Bool { bool("notifications.enabled") }
    package var dockBadge: Bool { bool("notifications.dockBadge") }
    /// A notification's sound (AGT-U9).
    package var notificationSound: Bool { bool("notifications.sound") }
    /// The sound of a tab's notification, by its mark: the one picked for
    /// that kind, none at all with `notifications.sound` off.
    package func sound(for mark: TabActivity.Mark) -> NotificationSound {
        guard notificationSound else { return .silent }
        switch mark {
        case .waiting: return NotificationSound(id: string("notifications.soundWaiting"))
        case .done: return NotificationSound(id: string("notifications.soundFinished"))
        case .failed: return NotificationSound(id: string("notifications.soundFailed"))
        case .none: return .standard
        }
    }
    /// A notice in the window for a tab out of sight that starts waiting (AGT-U9).
    package var inAppNotices: Bool { bool("notifications.inApp") }
    /// A waiting agent answered from its notification (AGT-U9, D-12 (b)).
    package var notificationAnswers: Bool { notifications && bool("notifications.answers") }

    /// Whether a mark of this kind sends a notification.
    package func notifies(_ mark: TabActivity.Mark) -> Bool {
        guard notifications else { return false }
        switch mark {
        case .waiting: return bool("notifications.waiting")
        case .done: return bool("notifications.finished")
        case .failed: return bool("notifications.failed")
        case .none: return false
        }
    }

    /// What New Task starts: an agent's raw value, or "shell".
    package var taskAgent: String { string("agents.newTaskAgent") }
    package var defaultTaskAgent: Agent? { Agent(rawValue: taskAgent) }
    package var worktreeLocation: WorktreeLocation { WorktreeLocation(rawValue: string("agents.worktreeLocation")) ?? .sibling }
    /// New Task's "From"; empty is the main worktree's branch.
    package var taskBase: String { string("agents.newTaskBase") }
    /// New Task's Clone Dependencies, ticked as the sheet opens (`TaskDependencyClone`).
    package var cloneDependencies: Bool { bool("agents.cloneDependencies") }

    /// Settings ▸ Agents' extra arguments for `agent`, as typed.
    package func userArguments(for agent: Agent) -> String { string(agent.argumentsKey) }

    /// What a launch of `agent` adds to its command wherever it starts or
    /// resumes: the arguments above, then the bridge for a pane made now —
    /// each agent the way it takes one (`AgentLaunch`) — and its attention
    /// signal where it has a switch for one launch.
    /// `sandbox`: the checkout's profile when the task asked for the
    /// agent's own sandbox (`AgentSandbox`). `task`: the task's arguments,
    /// which the caller adds after it.
    package func launch(for agent: Agent, mode: String? = nil, sandbox: AgentSandbox.Profile? = nil, task: String = "") -> AgentLaunch {
        AgentLaunch.make(
            agent,
            AgentLaunchFiles.facts(
                for: agent, arguments: launchArguments(for: agent, mode: mode), task: task, serving: BrowserBridge.shared.isServing,
                hooks: BrowserBridge.shared.takesHooks, sandbox: sandbox))
    }

    /// The permission mode `agent` starts with (ERA-N6): `mode` when New
    /// Task picked one, else Settings'; one not offered is its default.
    package func permissionMode(for agent: Agent, mode: String? = nil) -> AgentPermissionMode? {
        guard !agent.permissionModes.isEmpty else { return nil }
        return agent.permissionMode(mode ?? string(agent.permissionModeKey))
    }

    /// The mode's flags, then Settings ▸ Agents' arguments.
    package func launchArguments(for agent: Agent, mode: String? = nil) -> String {
        [permissionMode(for: agent, mode: mode)?.flags ?? "", userArguments(for: agent)].filter { !$0.isEmpty }.joined(separator: " ")
    }

    /// The policy profiles turned on (ERA-N6).
    package var agentPolicyProfiles: Set<AgentPolicyProfile> { Set(AgentPolicyProfile.allCases.filter { bool($0.settingKey) }) }

    /// The arguments part of it (`launch(for:)`).
    package func arguments(for agent: Agent) -> String { launch(for: agent).arguments }

    /// The quota gauge at the right of the tab strip.
    package var usageChip: Bool { bool("general.usageChip") }
    /// Whether the usage pane runs the agents' own usage command to keep
    /// its numbers current.
    package var usageAsk: Bool { bool("general.usageAsk") }
    /// Whether the usage pane puts a price on the tokens it counts.
    package var usageCost: Bool { bool("general.usageCost") }
    /// The percentage a quota window notifies at (AGT-N3); nil, never.
    package var usageWarnAt: Int? { Int(string("general.usageWarnAt")) }
    /// Spend caps in dollars (ERA-N5); 0 or unset: none.
    package var usageDayBudget: Double? { number("general.usageDayBudget").flatMap { $0 > 0 ? $0 : nil } }
    package var usageTaskBudget: Double? { number("general.usageTaskBudget").flatMap { $0 > 0 ? $0 : nil } }
    package var usageBudgetStop: Bool { bool("general.usageBudgetStop") }

    /// How many commits Overgit's history and graph read.
    package var overgitCommits: Int { Int(number("general.overgitCommits") ?? 300) }
    /// Whether that history is every branch's or only the one checked out.
    package var overgitAllRefs: Bool { bool("general.overgitAllRefs") }

    /// Whether the terminal follows macOS between two themes.
    package var followsSystemAppearance: Bool { bool("appearance.followSystemAppearance") }

    /// The theme in force for an appearance: the pair's half while it
    /// follows macOS, else the one theme. Empty when Settings sets none and
    /// the user's own Ghostty config decides.
    package func themeName(dark: Bool) -> String {
        followsSystemAppearance && !dark ? string("appearance.themeLight") : string("appearance.theme")
    }

    /// How much the panes without the keyboard are dimmed, 0…0.7.
    package var unfocusedPaneDim: Double { number("appearance.unfocusedPaneDim") ?? 0.35 }
    package var editorFontSize: Double { number("editor.fontSize") ?? 13 }
    package var editorFontFamily: String { string("editor.fontFamily") }
    /// Times the font's own height.
    package var editorLineHeight: CGFloat {
        switch string("editor.lineHeight") {
        case "compact": 1.2
        case "standard": 1.4
        default: 1.618
        }
    }
    package var editorSoftWrap: String { string("editor.softWrap") }
    package var editorTabSize: Int { Int(number("editor.tabSize") ?? 4) }
    package var editorIndentGuides: Bool { bool("editor.indentGuides") }
    package var editorStickyScroll: Bool { bool("editor.stickyScroll") }
    package var editorOpenZoomed: Bool { bool("editor.openZoomed") }
    package var editorGitGutter: Bool { bool("editor.gitGutter") }
    package var editorLanguageServers: Bool { bool("editor.languageServers") }
    package var editorCompletions: Bool { bool("editor.completions") }
    package var editorFormatOnSave: Bool { bool("editor.formatOnSave") }
    package var terraformFormatOnSave: Bool { bool("terraform.formatOnSave") }
    package var terraformEnabled: Bool { bool("terraform.enabled") }
    /// `terraform.path`, trimmed; empty: mise's or the PATH's (`TerraformCLI`).
    package var terraformPath: String { string("terraform.path").trimmingCharacters(in: .whitespaces) }
    package var terraformProductionPattern: String { string("terraform.productionPattern") }
    package var terraformProductionAccounts: [String] {
        (value("terraform.productionAccounts")?.list ?? []).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
    }
    /// Agents started with Terraform's writes denied (analysis 3.4, D-8).
    package var terraformAgentWriteGuard: Bool { terraformEnabled && bool("terraform.agentWriteGuard") }
    /// New Task initialises a new worktree's roots without their backend (stage 2b).
    package var terraformNewWorktreeInit: Bool { terraformEnabled && bool("terraform.newWorktreeInit") }
    /// Agents' `tf_` tools (`TerraformMCP`).
    package var terraformAgentAccess: Bool { terraformEnabled && bool("terraform.agentAccess") }
    package var editorVimMode: Bool { bool("editor.vimMode") }
    package var editorRelativeLineNumbers: Bool { bool("editor.relativeLineNumbers") }
    package var browserEnabled: Bool { bool("browser.enabled") }
    package var simulatorEnabled: Bool { bool("browser.simulator") }
    /// Agents' `sim_` tools (BROW-N1).
    package var simulatorAgentAccess: Bool { simulatorEnabled && bool("browser.simulatorAgentAccess") }
    /// Secure Keyboard Entry held for every pane, not only at a password prompt.
    package var secureKeyboardEntry: Bool { bool("terminal.secureKeyboardEntry") }
    /// How long a command must run for its end to mark the tab.
    package var longCommandSeconds: Double { number("notifications.longCommandSeconds") ?? TabActivity.longCommand }
    /// What a bell does (`terminal.bell`): mark the tab, sound, both, nothing.
    package var bellMarks: Bool { ["both", "mark"].contains(bell) }
    package var bellSounds: Bool { ["both", "sound"].contains(bell) }
    private var bell: String { let value = string("terminal.bell"); return value.isEmpty ? "both" : value }
    package var browserLinks: BrowserLinks.Policy { browserEnabled ? BrowserLinks.Policy(rawValue: string("browser.openLinks")) ?? .local : .none }
    /// Cookies and site data: one store, or one per checkout (BROW-G8).
    package var browserIsolation: BrowserIsolation { BrowserIsolation(rawValue: string("browser.isolation")) ?? .shared }
    package var browserDownloadsAsk: Bool { browserEnabled && bool("browser.downloadsAsk") }
    /// Minutes a Browser Page's background page goes unseen before it is
    /// suspended (`BrowserPageSuspension`); 0, never.
    package var browserSuspendAfter: Int { browserEnabled ? max(0, Int(number("browser.suspendAfter") ?? 0)) : 0 }
    /// Where the rail panel's servers, pinned and typed addresses open (browser Stage 4).
    package var browserOpensIn: BrowserPanel.OpensIn { BrowserPanel.OpensIn(rawValue: string("browser.opensIn")) ?? .page }
    /// Browser UX: the toolbar's buttons beside the address, in the person's
    /// order; the rest wait in the ✦ and ⋯ menus.
    package var browserToolbarVisible: [BrowserToolbar.Action] {
        BrowserToolbar.visible(order: value("browser.toolbarOrder")?.list ?? []) { bool($0.toggleKey) }
    }
    /// Browser UX stage 3: the page's edge tinted while an agent drives it.
    package var browserDrivingBandTint: Bool { bool("browser.drivingBandTint") }
    /// Where the driving band sits.
    package var browserDrivingBandPosition: BrowserDriving.Position { BrowserDriving.Position(rawValue: string("browser.drivingBandPosition")) ?? .top }
    /// Browser UX stage 4: the pages' tabs in the toolbar's row or their own.
    package var browserTabRow: BrowserTabRow.Row { BrowserTabRow.Row(rawValue: string("browser.tabRow")) ?? .compact }
    package var browserTabLayout: BrowserTabLayout { BrowserTabLayout(rawValue: string("browser.tabLayout")) ?? .row }
    package var browserTabFold: BrowserTabRow.Fold { BrowserTabRow.Fold(rawValue: string("browser.tabFold")) ?? .auto }
    package var browserStatusLine: BrowserStatusLine.Mode { BrowserStatusLine.Mode(rawValue: string("browser.statusLine")) ?? .auto }
    package var browserDrawerTab: BrowserStatusLine.Tab { BrowserStatusLine.Tab(rawValue: string("browser.drawerTab")) ?? .console }
    /// The new page's sections, in the person's order, those switched on.
    package var browserStartSections: (order: [String], enabled: Set<BrowserStartView.SectionID>) {
        (value("browser.startSections")?.list ?? [], Set(BrowserStartView.SectionID.allCases.filter { bool($0.toggleKey) }))
    }
    /// What the address field searches with.
    package var browserSearchEngine: BrowserSearchEngine { BrowserSearchEngine(rawValue: string("browser.searchEngine")) ?? .duckDuckGo }
    /// History kept, and for how many days.
    package var browserHistoryEnabled: Bool { browserEnabled && bool("browser.history") }
    package var browserHistoryDays: Int { max(1, Int(number("browser.historyDays") ?? 90)) }
    /// Shields: the bundled filter lists, on by default.
    package var browserShields: Bool { browserEnabled && bool("browser.shields") }
    /// Saved passwords offered and filled (`BrowserLogins`), on by default.
    package var browserPasswords: Bool { browserEnabled && bool("browser.passwords") }
    /// A site's one login filled as its page loads, off by default.
    package var browserPasswordsAutofill: Bool { browserPasswords && bool("browser.passwordsAutofill") }
    /// Minutes unused before saved passwords lock again.
    package var browserPasswordsLockAfter: Int { min(240, max(1, Int(number("browser.passwordsLockAfter") ?? 15))) }
    /// The sites Shields are off for, by host.
    package var browserShieldsOff: [String] {
        (value("browser.shieldsOff")?.list ?? []).map { $0.trimmingCharacters(in: .whitespaces).lowercased() }.filter { !$0.isEmpty }
    }
    /// What pages say they are (`browser.userAgent`), Safari's by default.
    package var browserUserAgent: BrowserUserAgents.Choice { BrowserUserAgents.Choice(rawValue: string("browser.userAgent")) ?? .safari }
    package var browserUserAgentCustom: String { string("browser.userAgentCustom") }
    /// `browser.agentProfile`: "tab", or a profile's id.
    package var browserAgentProfile: String {
        let text = string("browser.agentProfile")
        return text.isEmpty ? BrowserProfiles.agentFollowsTab : text
    }
    /// The browser's profiles, Default first.
    package var browserProfiles: [BrowserProfile] { BrowserProfiles.list(value(BrowserProfiles.key)?.entries ?? [:]) }
    /// A terminal's link: where the browser opens, or one size always.
    package var browserLinksOpenIn: BrowserOpening.LinksOpenIn { BrowserOpening.LinksOpenIn(setting: string("browser.linksOpenIn")) }
    /// Where a page from `source` opens (`BrowserOpening`).
    package func browserOpenSize(for source: BrowserOpening.Source, fullOpen: Bool, other: Bool = false) -> BrowserOpening.Size {
        BrowserOpening.size(for: source, opensIn: browserOpensIn, linksOpenIn: browserLinksOpenIn, fullOpen: fullOpen, other: other)
    }
    /// Pages restored at launch.
    package var browserRestorePages: Bool { bool("browser.restorePages") }
    /// What a new page starts as: ✦ or 🔒.
    package var browserNewPageAccess: BrowserAccess.NewPage { BrowserAccess.NewPage(rawValue: string("browser.newPageAccess")) ?? .tab }
    /// Browser UX: the agents' own listeners listed in Servers too.
    package var browserServersShowAgents: Bool { bool("browser.serversShowAgents") }
    package var browserReloadOnSave: Bool { browserEnabled && bool("browser.reloadOnSave") }
    /// The files whose change reloads a page (BROW-G10); empty: any.
    package var browserReloadPatterns: [String] {
        (value("browser.reloadPatterns")?.list ?? []).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
    }
    package var browserAgentControl: Bool { browserEnabled && bool("browser.agentControl") }
    /// Agents' screenshots masked (`ScreenshotMask`): on unless turned off.
    package var browserAgentScreenshotMasking: Bool { bool("browser.agentScreenshotMasking") }
    /// A ring over the element an agent clicks or types into (BROW-N5): on unless turned off.
    package var browserShowAgentActions: Bool { bool("browser.showAgentActions") }
    /// A background tab's page's uncaught errors mark the tab (BROW-N3).
    package var browserErrorAttention: Bool { browserEnabled && bool("browser.errorAttention") }
    /// Where an agent's browser goes without asking (P11): names, `*.name`,
    /// `*` everything. Empty, every host is asked.
    package var browserAgentHosts: [String] {
        (value("browser.agentHosts")?.list ?? AgentHosts.defaults).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
    }
    package var apiEnabled: Bool { bool("api.enabled") }
    package var apiTimeout: Int { Int(number("api.timeout") ?? 30) }
    package var apiFollowRedirects: Bool { bool("api.followRedirects") }
    package var apiVerifyTLS: Bool { bool("api.verifyTLS") }
    package var apiDiscoverServers: Bool { bool("api.discoverServers") }
    package var apiAgentControl: Bool { apiEnabled && bool("api.agentControl") }
    package var apiAgentProduction: Bool { apiAgentControl && bool("api.agentProduction") }
    package var notesEnabled: Bool { bool("notes.enabled") }
    package var notesVaultPath: String { string("notes.vaultPath") }
    package var notesAgentAccess: Bool { notesEnabled && bool("notes.agentAccess") }
    /// The vault's note a branch note starts from (NOTE-G9); empty: Overterm's own.
    package var notesBranchTemplate: String { string("notes.branchTemplate").trimmingCharacters(in: .whitespaces) }
    package var notesRemoteImages: Bool { notesEnabled && bool("notes.remoteImages") }
    /// NOTE-N8: a copy of a closed note's text before Overterm writes into it, to undo; off by default.
    package var notesKeepChanges: Bool { notesEnabled && bool("notes.keepChanges") }
    package var notesAgentDrawings: Bool { notesAgentAccess && bool("notes.agentDrawings") }
    /// `notes_add` (NOTE-N2, D-14 (b)): a new note, asked every time; off by default.
    package var notesAgentWrites: Bool { notesAgentAccess && bool("notes.agentWrites") }
    /// The vault's folders agents' notes tools reach (NOTE-G5): `*` the whole vault.
    package var notesAgentFolders: [String] { value("notes.agentFolders")?.list ?? ["*"] }
    package var databaseEnabled: Bool { bool("database.enabled") }
    /// The panel's Found Here.
    package var databaseDiscover: Bool { databaseEnabled && bool("database.discover") }
    package var sessionsEnabled: Bool { bool("general.sessions") }
    package var snippetsEnabled: Bool { bool("general.snippets") }
    package var databaseRowLimit: Int { Int(number("database.rowLimit") ?? 500) }
    package var databaseConfirmDestructive: Bool { databaseEnabled && bool("database.confirmDestructive") }
    /// DB-N8: an UPDATE's or a DELETE's rows counted first, and asked.
    package var databaseCountBeforeWrite: Bool { databaseEnabled && bool("database.countBeforeWrite") }
    package var databaseAgentAccess: Bool { databaseEnabled && bool("database.agentAccess") }
    package var databaseAgentWrites: Bool { databaseAgentAccess && bool("database.agentWrites") }
    /// Agents' writes on a production connection: off unless set, then
    /// asked every time with the connection's name typed.
    package var databaseAgentWritesOnProduction: Bool { databaseAgentWrites && bool("database.agentWritesOnProduction") }
    package var notesLivePreview: Bool { notesEnabled && bool("notes.livePreview") }
    package var dockerEnabled: Bool { bool("docker.enabled") }
    package var dockerEndpoint: String { string("docker.endpoint").trimmingCharacters(in: .whitespaces) }
    package var dockerContext: String { string("docker.context").trimmingCharacters(in: .whitespaces) }
    package var dockerDebugImage: String { string("docker.debugImage").trimmingCharacters(in: .whitespaces).nonEmptyOr("nicolaka/netshoot") }
    package var dockerNotifyOnExit: Bool { dockerEnabled && bool("docker.notifyOnExit") }
    package var dockerCheckPorts: Bool { dockerEnabled && bool("docker.checkPorts") }
    /// Containers' names under .localhost, served by Overterm's proxy (`DockerDomains`).
    package var dockerDomains: Bool { dockerEnabled && bool("docker.domains") }
    package var dockerDomainsHTTPS: Bool { string("docker.domainsScheme") != "http" }
    package var dockerDomainsPort: Int { Int(number(dockerDomainsHTTPS ? "docker.domainsHTTPSPort" : "docker.domainsHTTPPort") ?? (dockerDomainsHTTPS ? 8443 : 8480)) }
    package var dockerAgentAccess: Bool { dockerEnabled && bool("docker.agentAccess") }
    package var dockerAgentWrites: Bool { dockerAgentAccess && bool("docker.agentWrites") }
    /// Activity's page, switcher and ⌘K items (docs/design/activity/analysis.md, 6.13).
    package var activityEnabled: Bool { bool("activity.enabled") }
    /// How often the census reads (`ActivityMonitor.interval`): 1, 2 or 5 s.
    package var activityInterval: Duration {
        switch string("activity.interval") {
        case "1": .seconds(1)
        case "5": .seconds(5)
        default: .seconds(2)
        }
    }
    package var activityEveryone: Bool { activityEnabled && bool("activity.everyone") }
    package var activityAppServices: Bool { activityEnabled && bool("activity.appServices") }
    /// Every user's listeners from nettop (D-25), while Listening shows.
    package var activityOtherListeners: Bool { activityEnabled && bool("activity.otherListeners") }
    /// The user's unix-socket listeners in Listening (D-32).
    package var activityUnixSockets: Bool { activityEnabled && bool("activity.unixSockets") }
    /// A tab's note when an agent left processes running (6.9, D-17).
    package var activityLeftBehindNotice: Bool { bool("activity.leftBehindNotice") }
    /// The Disk page (⌥⌘V) and its low-space guard (`DiskSpaceGuard`).
    package var diskEnabled: Bool { bool("disk.enabled") }
    /// The low-space line: free space under this many GB (Signalbox's
    /// default, 10).
    package var diskLowSpaceGB: Double { number("disk.lowSpaceGB") ?? 10 }
    /// One notification a crossing of the low-space line (6.9).
    package var diskLowSpaceNotifies: Bool { diskEnabled && bool("disk.lowSpaceNotifies") }
    /// What Grew's checkpoints kept on disk (`DiskCheckpoints`); off: the session's only.
    package var diskHistory: Bool { diskEnabled && bool("disk.history") }
    /// Checkouts' last readings kept for the next launch (`DiskKept`).
    package var diskKeptReadings: Bool { diskEnabled && bool("disk.keptReadings") }
    /// Agents' `disk_` reads (DiskMCP, design 8.2, D-13): held when edited
    /// outside the page.
    package var diskAgentAccess: Bool { diskEnabled && bool("disk.agentAccess") }
    /// Agents' `port_` and `proc_` reads (ActivityMCP, 8.2): held when
    /// edited outside the page.
    package var activityAgentAccess: Bool { activityEnabled && bool("activity.agentAccess") }
    /// Agents' `proc_stop` (ACT-N4, D-19): off by default, held when
    /// edited outside the page.
    package var activityAgentWrites: Bool { activityAgentAccess && bool("activity.agentWrites") }
    /// Agents' `git_task_status`, `pr_threads` and `ci_failed_log` (GitMCP,
    /// GIT-N9): read only, held when edited outside the page.
    package var gitAgentAccess: Bool { bool("agents.gitAccess") }
    /// `git_worktrees` names the other worktrees' changed files (ERA-N8):
    /// off by default, held when edited outside the page.
    package var worktreeFileNames: Bool { bool("agents.worktreeFileNames") }
    /// Agents' `set_status` and `ask_user` (AgentCoordinationMCP, ERA-N8)
    /// and `request_action` (AgentHandBackMCP, MCP-N3):
    /// held when edited outside the page.
    package var agentCoordination: Bool { bool("agents.coordination") }
    /// Agents' `ui_open_file` and `ui_open_review` (AgentShowMCP, MCP-G13):
    /// a file or a review opened beside the terminal, never the keyboard
    /// taken; held when edited outside the page.
    package var agentOpensInFront: Bool { bool("agents.openInFront") }
    /// Agents' `task_start` (AgentTaskMCP): a task proposed on a card that
    /// opens New Task filled in, the person's to create. Off by default;
    /// held when edited outside the page.
    package var agentStartsTasks: Bool { bool(AgentTaskProposal.settingKey) }
    /// Per-turn checkpoints of agents' checkouts (ERA-N2).
    package var checkpoints: Bool { bool("agents.checkpoints") }
    /// Keep the Mac awake while an agent's turn runs (`AgentTurnAwake`).
    package var keepAwakeDuringTurns: Bool { bool("agents.keepAwake") }
    /// Claude Code started from Overterm tells it its turn, the tool it
    /// runs or asks about, and its waiting through its own hooks (ERA-G2).
    package var agentHooks: Bool { bool("agents.hooks") }
    /// Agents launched with mass process kills denied (`AgentKillGuard`, ACT-N3).
    package var agentKillGuard: Bool { bool("agents.killGuard") }
    /// A sandboxed agent's commands may listen on and reach local ports (Decision Y6).
    package var agentSandboxLoopback: Bool { bool("agents.sandboxLoopback") }
    /// A new agent container's network (`AgentContainerNetwork`).
    package var agentContainerNetwork: AgentContainerNetwork { AgentContainerNetwork.from(string("agents.containerNetwork")) }
    /// Where an allowed-hosts container may go.
    /// The agent tools Always Allow let through (`AgentToolGate`): held
    /// when edited outside the page, names other than the asked tools left out.
    package var agentAlwaysAllowedTools: [String] { value(AgentToolGate.settingKey)?.list ?? [] }
    package var agentContainerAllowedHosts: [String] { value("agents.containerAllowedHosts")?.list ?? AgentContainerEgress.defaultAllowedHosts }
    package var kubernetesEnabled: Bool { bool("kubernetes.enabled") }
    /// Agents' `k8s_` read tools (KubeMCP).
    package var kubernetesAgentAccess: Bool { kubernetesEnabled && bool("kubernetes.agentAccess") }
    /// The setting's extra kubeconfig files and folders, as written (`~` unexpanded).
    package var kubernetesKubeconfigs: [String] { value("kubernetes.kubeconfigs")?.list ?? [] }
    package var kubernetesPinnedContexts: [String] { value("kubernetes.pinnedContexts")?.list ?? [] }
    package var kubernetesFavoriteKinds: [String] { value("kubernetes.favoriteKinds")?.list ?? [] }
    package var kubernetesAgentWrites: [String] {
        (value("kubernetes.agentWrites")?.list ?? []).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
    }
    package var kubernetesDebugImage: String { string("kubernetes.debugImage").trimmingCharacters(in: .whitespaces).nonEmptyOr("busybox:1.36") }
    package var kubernetesMaxProxies: Int { Int(number("kubernetes.maxProxies") ?? 4) }
    package var kubernetesProxyIdleMinutes: Int { Int(number("kubernetes.proxyIdleMinutes") ?? 10) }
    /// How many containers a merged log follows at once.
    package var kubernetesLogStreams: Int { max(Int(number("kubernetes.logStreams") ?? 10), 1) }
    /// The helm `helm template` runs, as written; empty: found (`KubeHelmLocator`).
    package var kubernetesHelmPath: String { string("kubernetes.helmPath").trimmingCharacters(in: .whitespaces) }
    /// The attention watches (3.13): a bound checkout's tab marked when its pods or rollouts fail.
    package var kubernetesNotifyOnFailure: Bool { kubernetesEnabled && bool("kubernetes.notifyOnFailure") }
    /// How many bound namespaces the attention watches follow at once.
    package var kubernetesFollowAfterWrite: Bool { kubernetesEnabled && bool("kubernetes.followAfterWrite") }
    package var kubernetesBackgroundWatches: Int { max(Int(number("kubernetes.backgroundWatches") ?? 4), 1) }
    /// The kubectl the proxies run, as written; empty: found (`KubectlLocator`).
    package var kubernetesKubectlPath: String { string("kubernetes.kubectlPath").trimmingCharacters(in: .whitespaces) }

    // MARK: Ghostty overrides

    /// Loaded after the user's Ghostty config: only what Settings sets.
    package static var ghosttyOverridesFile: URL { AppEnvironment.supportDirectory.appendingPathComponent("ghostty-overrides.conf") }

    /// The Ghostty lines for what is set, then `keybindings`' lines; the
    /// surfaces opaque while macOS reduces transparency (`ReduceTransparency`).
    package func ghosttyOverrides(keybindings: [String] = []) -> String {
        Self.ghosttyOverrides(
            values: values, keybindings: keybindings, opaque: ReduceTransparency.shared.reduced,
            shellFeatures: GhosttyRuntime.shared.shellIntegrationFeatures(base: true))
    }

    /// `shellFeatures`: the user's Ghostty config's `shell-integration-features`,
    /// kept in the line the ssh settings write (`ShellIntegrationFeatures.line`).
    package nonisolated static func ghosttyOverrides(
        values: [String: SettingValue], keybindings: [String] = [], opaque: Bool = false, shellFeatures: ShellIntegrationFeatures? = nil
    ) -> String {
        var lines = ["# Written by Overterm ▸ Settings (settings.json). Loaded after your Ghostty config; edits here are overwritten."]
        lines += themeLines(values: values)
        lines += windowLines(values: values, opaque: opaque)
        if let line = ShellIntegrationFeatures.line(
            base: shellFeatures, sshEnv: values[ShellIntegrationFeatures.sshEnvKey]?.bool,
            sshTerminfo: values[ShellIntegrationFeatures.sshTerminfoKey]?.bool)
        {
            lines.append(line)
        }
        for spec in SettingsSchema.all {
            guard let option = spec.ghostty, !windowOptions.contains(option), option != shellFeaturesOption, let value = values[spec.key]
            else { continue }
            lines += ghosttyLines(option: option, value: value)
        }
        lines += keybindings
        return lines.joined(separator: "\n") + "\n"
    }

    /// `theme` takes one name, or a pair Ghostty switches between as macOS
    /// does — `light:A,dark:B`. The pair can't be quoted (the comma and the
    /// colon are the syntax), and doesn't need to be: Ghostty reads the rest
    /// of the line, so a name with spaces in it arrives whole.
    package nonisolated static func themeLines(values: [String: SettingValue]) -> [String] {
        let dark = values["appearance.theme"]?.string ?? ""
        let light = values["appearance.themeLight"]?.string ?? ""
        if values["appearance.followSystemAppearance"]?.bool == true, !dark.isEmpty, !light.isEmpty {
            return ["theme = light:\(light),dark:\(dark)"]
        }
        guard !dark.isEmpty else { return [] }
        return ["theme = \"\(dark)\""]
    }

    /// Both ssh settings are one line, with the user's other features kept.
    package nonisolated static let shellFeaturesOption = "shell-integration-features"

    /// Written together, by `windowLines`, not one setting at a time.
    package nonisolated static let windowOptions: Set<String> = [
        "theme", "background-opacity", "background-blur", "background-image", "background-image-opacity", "background-image-fit",
    ]

    /// Translucency and the background image, which depend on each other.
    /// The surfaces draw at the opacity; the window's ground is cut away
    /// under them (WindowGroundView), so nothing stacks. `opaque` (Reduce
    /// Transparency, A11Y-G5) leaves the opacity and its blur out: the
    /// setting is kept, and comes back when macOS lets it.
    package nonisolated static func windowLines(values: [String: SettingValue], opaque: Bool = false) -> [String] {
        var lines: [String] = []
        if !opaque, let opacity = values["appearance.backgroundOpacity"]?.number, opacity < 1 {
            lines.append("background-opacity = \(String(format: "%g", opacity))")
            lines.append("background-blur = \(values["appearance.backgroundBlur"]?.bool ?? true)")
        }
        if let image = values["appearance.backgroundImage"]?.string, !image.isEmpty {
            let opacity = values["appearance.backgroundImageOpacity"]?.number ?? 0.25
            let fit = values["appearance.backgroundImageFit"]?.string ?? "cover"
            lines += [
                "background-image = \"\(image)\"", "background-image-opacity = \(String(format: "%g", opacity))", "background-image-fit = \(fit)",
            ]
        }
        return lines
    }

    package nonisolated static func ghosttyLines(option: String, value: SettingValue) -> [String] {
        switch (option, value) {
        // Off is three features; on is the font's own.
        case ("font-feature", .bool(let on)): on ? [] : ["font-feature = -calt", "font-feature = -liga", "font-feature = -dlig"]
        case ("adjust-cell-height", _), ("adjust-cell-width", _): value.number.map { ["\(option) = \(Int($0))%"] } ?? []
        // Ghostty 1.2 replaced bold-is-bright with this.
        case ("bold-color", .bool(let on)): on ? ["bold-color = bright"] : []
        // A family, not a list: one line resets Ghostty's fallback list to it.
        case ("font-family", .string(let family)) where !family.isEmpty: ["font-family = \"\(family)\""]
        case ("window-padding", _): value.number.map { ["window-padding-x = \(Int($0))", "window-padding-y = \(Int($0))"] } ?? []
        case ("scrollback-limit", _): value.number.map { ["scrollback-limit = \(Int($0) * 1_000_000)"] } ?? []
        case (_, .bool(let flag)): ["\(option) = \(flag)"]
        case (_, .int(let number)): ["\(option) = \(number)"]
        case (_, .double(let number)): ["\(option) = \(String(format: "%g", number))"]
        case (_, .string(let text)) where !text.isEmpty: ["\(option) = \(text)"]
        default: []
        }
    }

    /// Writes the overrides file (none when there is nothing to override).
    /// Returns whether it changed — Ghostty reloads only then.
    @discardableResult
    package func writeGhosttyOverrides(keybindings: [String] = []) -> Bool {
        let url = Self.ghosttyOverridesFile
        let text = ghosttyOverrides(keybindings: keybindings)
        let current = try? String(contentsOf: url, encoding: .utf8)
        if text.split(separator: "\n").count <= 1 {
            guard current != nil else { return false }
            try? FileManager.default.removeItem(at: url)
            return true
        }
        guard text != current else { return false }
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? text.write(to: url, atomically: true, encoding: .utf8)
        return true
    }
}

extension String {
    fileprivate func nonEmptyOr(_ fallback: String) -> String { isEmpty ? fallback : self }
}
