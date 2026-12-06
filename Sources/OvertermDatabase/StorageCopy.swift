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

    /// How long a presigned link stays good: SigV4 allows a week at most.
    package static let linkLifetimes: [(title: String, seconds: TimeInterval)] = [
        ("Valid for 1 Hour", 3600), ("Valid for 1 Day", 86_400), ("Valid for 7 Days", 604_800),
    ]
}
