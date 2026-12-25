import Foundation

/// The keys a file's Rename…, Move… and Copy… make (DB-G11), and how long
/// a link stays good. Pure.
package enum StorageCopy {
    /// The folder a key is in: `logs/2026/app.log` → `logs/2026/`; `""` at the top.
    package static func folder(of key: String) -> String {
        guard let slash = key.lastIndex(of: "/") else { return "" }
        return String(key[...slash])
    }

    /// The key's last part: its name.
    package static func name(of key: String) -> String {
        key.split(separator: "/", omittingEmptySubsequences: false).last.map(String.init) ?? key
    }

    /// The same folder, another name; nil for a name that is empty or has a slash.
    package static func renamed(_ key: String, to name: String) -> String? {
        let name = name.trimmingCharacters(in: .whitespaces)
        guard !name.isEmpty, !name.contains("/") else { return nil }
        return folder(of: key) + name
    }

    /// A key as Move… takes it: no leading slash, not a folder.
    package static func moved(to key: String) -> String? {
        var key = key.trimmingCharacters(in: .whitespaces)
        while key.hasPrefix("/") { key.removeFirst() }
        guard !key.isEmpty, !key.hasSuffix("/") else { return nil }
        return key
    }

    /// Copy…'s first suggestion: `report.csv` → `report copy.csv`.
    package static func copyName(_ key: String) -> String {
        let name = name(of: key)
        let ext = (name as NSString).pathExtension
        let base = ext.isEmpty ? name : String(name.dropLast(ext.count + 1))
        return folder(of: key) + base + " copy" + (ext.isEmpty ? "" : "." + ext)
    }

    /// What a Rename, Move or Copy asks before it runs; nil when it asks
    /// nothing. It asks over a file already at `target` — the copy would
    /// replace it, and a Rename or Move then deletes the source — or when
    /// that couldn't be read (`exists` nil), and always on production,
    /// through production's guard (the connection's name typed).
    @MainActor
    package static func question(
        _ key: String, to target: String, move: Bool, exists: Bool?, path: String, on connection: DatabaseConnection
    ) -> WriteConfirmation? {
        let verb = move ? (folder(of: key) == folder(of: target) ? "Rename" : "Move") : "Copy"
        let overwrites = exists != false
        guard overwrites || connection.isProduction else { return nil }
        var detail = "\(name(of: key)) → \(target)"
        if exists == true {
            detail += "\n\nA file is already at \(target): it is replaced, and what it held can't be had back."
        } else if exists == nil {
            detail += "\n\nWhether a file is already at \(target) couldn't be read: if one is, it is replaced."
        }
        if move { detail += "\n\n\(name(of: key)) is deleted once the copy is there." }
        let question = WriteConfirmation(
            title: overwrites ? "Replace “\(name(of: target))”?" : "\(verb) “\(name(of: key))”?", scope: path, detail: detail,
            button: overwrites ? "Replace" : verb, destroys: overwrites || move)
        return DatabaseProduction.guarded(question, on: connection)
    }

    /// What an upload asks before it runs: nothing off production, as
    /// before; on production — names or a hand setting, any bucket store —
    /// production's guard, the connection's name typed, since a file there
    /// under the same key is replaced. `names`, what was picked or dropped.
    @MainActor
    package static func uploadQuestion(_ names: [String], to path: String, on connection: DatabaseConnection) -> WriteConfirmation? {
        guard connection.isProduction, !names.isEmpty else { return nil }
        let title = names.count == 1 ? "Upload “\(names[0])”?" : "Upload \(names.count) items?"
        let listed = names.count > 1 ? names.prefix(5).joined(separator: "\n") + (names.count > 5 ? "\n…" : "") + "\n\n" : ""
        let question = WriteConfirmation(
            title: title, scope: path,
            detail: listed + "To \(path). A file already there under the same name is replaced, and what it held can't be had back.",
            button: "Upload", destroys: true)
        return DatabaseProduction.guarded(question, on: connection)
    }

    /// How long a presigned link stays good: SigV4 allows a week at most.
    package static let linkLifetimes: [(title: String, seconds: TimeInterval)] = [
        ("Valid for 1 Hour", 3600), ("Valid for 1 Day", 86_400), ("Valid for 7 Days", 604_800),
    ]
}
