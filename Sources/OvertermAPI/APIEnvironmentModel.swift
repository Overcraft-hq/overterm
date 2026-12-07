import AppKit
import Combine

/// What a `.bru` file of a collection is, by its name and place — Bruno's
/// own rules: `folder.bru` and `collection.bru` are settings, a file in the
/// collection's `environments` folder an environment, anything else a
/// request (or nothing of Bruno's).
package enum APIFileKind: Sendable {
    case request, folder, collection, environment

    package static func of(_ url: URL) -> APIFileKind {
        switch url.lastPathComponent {
        case "folder.bru": return .folder
        case "collection.bru": return .collection
        default:
            let folder = url.deletingLastPathComponent()
            guard folder.lastPathComponent == "environments" else { return .request }
            let config = folder.deletingLastPathComponent().appendingPathComponent(BrunoCollection.configName)
            return FileManager.default.fileExists(atPath: config.path) ? .environment : .request
        }
    }
}

/// An environment's variables as a table: `vars { }` and Bruno's
/// `vars:secret [ ]` — a secret named in the file, its value elsewhere (a
/// `~` before a name switches it off, in either). Pure: the file in, rows
/// out, rows back into the file touching only the blocks that changed.
package enum APIEnvironmentTable {
    package struct Row: Equatable, Sendable {
        package var name: String
        /// A plain variable's value; a secret's is kept outside the file, so
        /// here only while it is being moved there.
        package var value: String
        package var enabled = true
        package var secret = false

        package init(name: String, value: String, enabled: Bool = true, secret: Bool = false) {
            self.name = name
            self.value = value
            self.enabled = enabled
            self.secret = secret
        }
    }

    /// The variables in the file's order, then the secrets it names alone. A
    /// name in both (written by hand) is a secret, its value the one to move.
    package static func rows(of file: BruFile) -> [Row] {
        let secrets = file.secretNames.map(secretName)
        var rows = file.variables.map { pair in
            Row(name: pair.key, value: pair.value, enabled: pair.enabled, secret: secrets.contains { $0.name == pair.key })
        }
        for secret in secrets where !rows.contains(where: { $0.name == secret.name }) {
            rows.append(Row(name: secret.name, value: "", enabled: secret.enabled, secret: true))
        }
        return rows
    }

    /// `~token` → token, switched off.
    package static func secretName(_ item: String) -> (name: String, enabled: Bool) {
        item.hasPrefix("~") ? (String(item.dropFirst()), false) : (item, true)
    }

    /// The rows into the file: plain ones as `vars` (kept even when empty, as
    /// Bruno writes an environment), secrets as names in `vars:secret` — no
    /// value of theirs in the file. A block whose content is the same keeps
    /// its bytes.
    package static func write(_ rows: [Row], into file: inout BruFile) {
        let plain = rows.filter { !$0.secret }.map { BruPair(key: $0.name, value: $0.value, enabled: $0.enabled) }
        if file.has("vars") || !plain.isEmpty { file.setPairs("vars", plain, keepEmpty: true) }
        let secrets = rows.filter(\.secret).map { ($0.enabled ? "" : "~") + $0.name }
        if secrets != file.secretNames { file.secretNames = secrets }
    }
}

/// An environment file open in the editor, as its table (API-U10). The
/// file stays the editor's buffer: a change here is an edit to its text
/// (`onEdit`), saved with ⌘S. A secret's value goes to the keychain store
/// at once and never into the text.
///
/// A secret is kept under the name the file lists it by — `~token` while
/// it is switched off — as the Secrets sheet and a send read it. A value
/// leaves the store only once the file that stops naming it is saved
/// (`saved`): unticking Secret, removing a row or renaming one is only an
/// edit to the buffer, which can be undone, reverted or not saved, and
/// the file on disk would then name a secret whose value was gone.
@MainActor
package final class APIEnvironmentModel: ObservableObject {
    package let url: URL
    @Published package private(set) var file: BruFile
    @Published package private(set) var rows: [APIEnvironmentTable.Row]
    /// Why the last rename was refused; nil when it wasn't.
    @Published package private(set) var nameProblem: String?
    /// The editor writes the new text into its buffer.
    package var onEdit: ((String) -> Void)?
    /// Where secrets live (nil: none here, so none can be marked).
    package let secrets: APISecretStore?
    /// The collection the secrets are kept under.
    package let collectionRoot: URL
    /// Secret values read once, then as they are typed: not the keychain
    /// asked on every draw. Forgotten when the store is changed elsewhere
    /// (`refreshSecrets`).
    private var secretValues: [String: String] = [:]
    /// The store's names the buffer stopped naming: removed from the store
    /// when a saved file no longer names them, kept when it does.
    private(set) var pendingRemovals: Set<String> = []
    private var subscription: AnyCancellable?

    package var name: String { url.deletingPathExtension().lastPathComponent }

    /// Where this checkout's own values are kept (API-N5); nil: none here.
    package let overrideStore: APIEnvironmentOverrides?
    /// This checkout's own values, by variable name: what a request here
    /// sends instead of the file's — never written into it.
    @Published package private(set) var overridden: [String: String] = [:]

    package init(url: URL, text: String, secrets: APISecretStore?, collectionRoot: URL, overrides: APIEnvironmentOverrides? = nil) {
        self.url = url
        self.secrets = secrets
        self.collectionRoot = collectionRoot
        self.overrideStore = overrides
        let file = BruFile(parsing: text)
        self.file = file
        rows = APIEnvironmentTable.rows(of: file)
        overridden = overrides?.values(collection: collectionRoot, environment: url.deletingPathExtension().lastPathComponent) ?? [:]
    }

    package convenience init(url: URL, text: String, workspace: APIWorkspace?) {
        let root = workspace?.collection(containing: url)?.root ?? url.deletingLastPathComponent().deletingLastPathComponent()
        self.init(url: url, text: text, secrets: workspace?.secrets, collectionRoot: root, overrides: workspace?.overrides)
        // The Secrets sheet changed a value: show it, never the one read before.
        subscription = workspace?.secretsChanged.sink { [weak self] in self?.refreshSecrets() }
    }

    /// The buffer's text changed — typed in the source, undone, reloaded.
    package func textChanged(_ text: String) {
        guard text != file.text else { return }
        file = BruFile(parsing: text)
        rows = APIEnvironmentTable.rows(of: file)
    }

    /// The buffer was saved as `text`: what it no longer names leaves the
    /// store now; what it names again (an undo) stays.
    package func saved(_ text: String) {
        let named = Set(BruFile(parsing: text).secretNames)
        for key in pendingRemovals where !named.contains(key) {
            secrets?.set(nil, collection: collectionRoot, environment: name, name: key)
            secretValues[key] = nil
        }
        pendingRemovals = []
    }

    /// The store was changed by someone else: read it again.
    package func refreshSecrets() {
        secretValues = [:]
        objectWillChange.send()
    }

    // MARK: Values

    /// The name a row's secret is kept under: the file's own item.
    package static func secretKey(_ row: APIEnvironmentTable.Row) -> String {
        (row.enabled ? "" : "~") + row.name
    }

    /// What a row's value field shows: a secret's from the store.
    package func value(at index: Int) -> String {
        guard rows.indices.contains(index) else { return "" }
        let row = rows[index]
        guard row.secret else { return row.value }
        return stored(Self.secretKey(row)) ?? row.value
    }

    /// A secret's value in the store, read once.
    private func stored(_ key: String) -> String? {
        if let known = secretValues[key] { return known }
        guard !key.isEmpty, key != "~", let value = secrets?.value(collection: collectionRoot, environment: name, name: key) else { return nil }
        secretValues[key] = value
        return value
    }

    /// The store's value now, not the one read before — what a move takes.
    private func fresh(_ key: String) -> String? {
        secretValues[key] = nil
        return stored(key)
    }

    private func store(_ value: String?, for key: String) {
        guard !key.isEmpty, key != "~" else { return }
        secrets?.set(value, collection: collectionRoot, environment: name, name: key)
        secretValues[key] = value
        if value != nil { pendingRemovals.remove(key) }
    }

    /// The buffer no longer names `key`: its value goes once that is saved.
    private func release(_ key: String) {
        guard !key.isEmpty, key != "~" else { return }
        pendingRemovals.insert(key)
    }

    /// A secret's value copied to the name it is kept under now; the old
    /// one released, not removed (`saved`).
    private func move(from old: String, to new: String) {
        guard old != new else { return }
        if let value = fresh(old) { store(value, for: new) }
        release(old)
    }

    // MARK: Edits

    /// A row's new name — when its field is done with, not on every
    /// keystroke: a secret's value moves with its name, and typing through
    /// another's name would have overwritten it. Refused (false, and
    /// `nameProblem` says why) when another row has it, or a secret's when
    /// the saved file names it as one.
    @discardableResult
    package func setName(at index: Int, _ new: String) -> Bool {
        guard rows.indices.contains(index) else { return false }
        let new = new.trimmingCharacters(in: .whitespaces)
        guard rows[index].name != new else {
            nameProblem = nil
            return true
        }
        let row = rows[index]
        if let problem = refusal(renaming: index, to: new) {
            nameProblem = problem
            return false
        }
        nameProblem = nil
        var changed = rows
        changed[index].name = new
        if row.secret { move(from: Self.secretKey(row), to: Self.secretKey(changed[index])) }
        commit(changed)
        return true
    }

    private func refusal(renaming index: Int, to new: String) -> String? {
        if rows.indices.contains(where: { $0 != index && rows[$0].name == new && !new.isEmpty }) {
            return "“\(new)” is already a variable of this environment."
        }
        guard rows[index].secret else { return nil }
        if new.isEmpty { return "A secret needs a name to be kept by." }
        // Saved, the file names it: its value in the store is that one's.
        var renamed = rows[index]
        renamed.name = new
        let onDisk = (try? String(contentsOf: url, encoding: .utf8)).map { BruFile(parsing: $0).secretNames } ?? []
        if onDisk.contains(Self.secretKey(renamed)) {
            return "The saved file names a secret “\(new)”: save or revert first, so its value isn't overwritten."
        }
        return nil
    }

    package func setValue(at index: Int, _ new: String) {
        guard rows.indices.contains(index) else { return }
        if rows[index].secret {
            guard value(at: index) != new else { return }
            store(new, for: Self.secretKey(rows[index]))
            objectWillChange.send()
            return
        }
        var changed = rows
        changed[index].value = new
        commit(changed)
    }

    // MARK: This checkout's own values (API-N5)

    /// Whether the row can be given a value of this checkout's: a plain
    /// variable with a name, where there is a store.
    package func canOverride(at index: Int) -> Bool { overrideStore != nil && overrideRefusal(at: index) == nil }

    /// Why the row can't be given a value of this checkout's, nil when it
    /// can: a secret's value is the keychain's already, and a value under a
    /// name that looks secret belongs there too — not in a plain file of
    /// Overterm's.
    package func overrideRefusal(at index: Int) -> String? {
        guard rows.indices.contains(index), !rows[index].name.isEmpty else { return "A variable without a name." }
        if rows[index].secret { return "A secret's value is in the keychain, per checkout already." }
        if Secrets.isSecret(rows[index].name) { return "A secret-looking name: make it a secret, and its value goes to the keychain." }
        return nil
    }

    /// The row's value in this checkout, nil when it has none.
    package func override(at index: Int) -> String? {
        guard rows.indices.contains(index), !rows[index].secret else { return nil }
        return overridden[rows[index].name]
    }

    /// Gives the row a value of this checkout's — nil takes it away, the
    /// file's value back. Kept in Overterm's folder; the file is left as it is.
    package func setOverride(at index: Int, _ value: String?) {
        // Taking one away is always allowed: one kept before its name was refused.
        guard canOverride(at: index) || (value == nil && override(at: index) != nil), let overrideStore else { return }
        let name = rows[index].name
        overrideStore.set(value, name: name, environment: self.name, collection: collectionRoot)
        overridden[name] = value
    }

    package func setEnabled(at index: Int, _ enabled: Bool) {
        guard rows.indices.contains(index), rows[index].enabled != enabled else { return }
        var changed = rows
        changed[index].enabled = enabled
        // Switched off, a secret is listed as `~name`, and kept so.
        if changed[index].secret { move(from: Self.secretKey(rows[index]), to: Self.secretKey(changed[index])) }
        commit(changed)
    }

    /// Whether a row can be made a secret: a store, and a name to keep it by.
    package func canBeSecret(at index: Int) -> Bool {
        secrets != nil && rows.indices.contains(index) && !rows[index].name.trimmingCharacters(in: .whitespaces).isEmpty
    }

    /// Marked secret, its value moves into the store and out of the file; no
    /// longer, it comes back into the file, and leaves the store once that
    /// is saved.
    package func setSecret(at index: Int, _ secret: Bool) {
        guard rows.indices.contains(index), rows[index].secret != secret, !secret || canBeSecret(at: index) else { return }
        var changed = rows
        let key = Self.secretKey(changed[index])
        if secret {
            store(changed[index].value, for: key)
            changed[index].value = ""
        } else {
            changed[index].value = fresh(key) ?? changed[index].value
            release(key)
        }
        changed[index].secret = secret
        commit(changed)
    }

    package func add() {
        commit(rows + [APIEnvironmentTable.Row(name: "", value: "")])
    }

    package func remove(at index: Int) {
        guard rows.indices.contains(index) else { return }
        var changed = rows
        let row = changed.remove(at: index)
        if row.secret { release(Self.secretKey(row)) }
        commit(changed)
    }

    /// A secret's value still in a row — a hand-written file that keeps one
    /// in `vars` too — goes to the store unless the store has one; then the
    /// rows into the file's text, which never holds a secret's value.
    private func commit(_ new: [APIEnvironmentTable.Row]) {
        var changed = new
        for index in changed.indices where changed[index].secret && !changed[index].value.isEmpty {
            let key = Self.secretKey(changed[index])
            if stored(key)?.isEmpty != false { store(changed[index].value, for: key) }
            changed[index].value = ""
        }
        var copy = file
        APIEnvironmentTable.write(changed, into: &copy)
        rows = changed
        guard copy != file else { return }
        file = copy
        onEdit?(copy.text)
    }
}

extension APIEnvironmentModel: EditorRequestPart {}
