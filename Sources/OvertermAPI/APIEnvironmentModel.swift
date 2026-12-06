import AppKit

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
@MainActor
package final class APIEnvironmentModel: ObservableObject {
    package let url: URL
    @Published package private(set) var file: BruFile
    @Published package private(set) var rows: [APIEnvironmentTable.Row]
    /// The editor writes the new text into its buffer.
    package var onEdit: ((String) -> Void)?
    /// Where secrets live (nil: none here, so none can be marked).
    package let secrets: APISecretStore?
    /// The collection the secrets are kept under.
    package let collectionRoot: URL
    /// Secret values read once, then as they are typed: not the keychain
    /// asked on every draw.
    private var secretValues: [String: String] = [:]

    package var name: String { url.deletingPathExtension().lastPathComponent }

    package init(url: URL, text: String, secrets: APISecretStore?, collectionRoot: URL) {
        self.url = url
        self.secrets = secrets
        self.collectionRoot = collectionRoot
        let file = BruFile(parsing: text)
        self.file = file
        rows = APIEnvironmentTable.rows(of: file)
    }

    package convenience init(url: URL, text: String, workspace: APIWorkspace?) {
        let root = workspace?.collection(containing: url)?.root ?? url.deletingLastPathComponent().deletingLastPathComponent()
        self.init(url: url, text: text, secrets: workspace?.secrets, collectionRoot: root)
    }

    /// The buffer's text changed — typed in the source, undone, reloaded.
    package func textChanged(_ text: String) {
        guard text != file.text else { return }
        file = BruFile(parsing: text)
        rows = APIEnvironmentTable.rows(of: file)
    }

    // MARK: Values

    /// What a row's value field shows: a secret's from the store.
    package func value(at index: Int) -> String {
        guard rows.indices.contains(index) else { return "" }
        let row = rows[index]
        guard row.secret else { return row.value }
        return stored(row.name) ?? row.value
    }

    /// A secret's value in the store, read once.
    private func stored(_ secret: String) -> String? {
        if let known = secretValues[secret] { return known }
        guard !secret.isEmpty, let value = secrets?.value(collection: collectionRoot, environment: name, name: secret) else { return nil }
        secretValues[secret] = value
        return value
    }

    private func store(_ value: String?, for secret: String) {
        guard !secret.isEmpty else { return }
        secrets?.set(value, collection: collectionRoot, environment: name, name: secret)
        secretValues[secret] = value
    }

    // MARK: Edits

    package func setName(at index: Int, _ new: String) {
        guard rows.indices.contains(index), rows[index].name != new else { return }
        var changed = rows
        let old = changed[index].name
        if changed[index].secret {
            // The value goes with its name.
            let kept = value(at: index)
            store(nil, for: old)
            store(kept, for: new)
        }
        changed[index].name = new
        commit(changed)
    }

    package func setValue(at index: Int, _ new: String) {
        guard rows.indices.contains(index) else { return }
        if rows[index].secret {
            guard value(at: index) != new else { return }
            store(new, for: rows[index].name)
            objectWillChange.send()
            return
        }
        var changed = rows
        changed[index].value = new
        commit(changed)
    }

    package func setEnabled(at index: Int, _ enabled: Bool) {
        guard rows.indices.contains(index) else { return }
        var changed = rows
        changed[index].enabled = enabled
        commit(changed)
    }

    /// Whether a row can be made a secret: a store, and a name to keep it by.
    package func canBeSecret(at index: Int) -> Bool {
        secrets != nil && rows.indices.contains(index) && !rows[index].name.trimmingCharacters(in: .whitespaces).isEmpty
    }

    /// Marked secret, its value moves into the store and out of the file; no
    /// longer, it comes back into the file and leaves the store.
    package func setSecret(at index: Int, _ secret: Bool) {
        guard rows.indices.contains(index), rows[index].secret != secret, !secret || canBeSecret(at: index) else { return }
        var changed = rows
        if secret {
            store(changed[index].value, for: changed[index].name)
            changed[index].value = ""
        } else {
            changed[index].value = value(at: index)
            store(nil, for: changed[index].name)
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
        if row.secret { store(nil, for: row.name) }
        commit(changed)
    }

    /// A secret's value still in a row — a hand-written file that keeps one
    /// in `vars` too — goes to the store unless the store has one; then the
    /// rows into the file's text, which never holds a secret's value.
    private func commit(_ new: [APIEnvironmentTable.Row]) {
        var changed = new
        for index in changed.indices where changed[index].secret && !changed[index].value.isEmpty {
            if stored(changed[index].name)?.isEmpty != false { store(changed[index].value, for: changed[index].name) }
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
