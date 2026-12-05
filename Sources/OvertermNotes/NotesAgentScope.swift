import Foundation

/// Which of the vault's folders agents' notes tools reach (NOTE-G5,
/// Settings ▸ Notes ▸ "Folders agents can read", `notes.agentFolders`):
/// `notes_search`, `notes_read`, `notes_branch` and `notes_draw` all ask it
/// before they name, read or write a note. A folder takes its subfolders;
/// `*` is the whole vault — what an install from before the setting keeps.
/// A new install starts with `Branches` alone (`FreshInstall`).
///
/// A path is allowed twice over: as written (no `..`, inside a folder of
/// the list) and as the disk resolves it (its symlinks followed, still in
/// one of the folders, themselves resolved) — a link in an open folder to a
/// note elsewhere is refused. A note whose properties say `agents: false`
/// is never handed to an agent, whatever the list says.
package struct NotesAgentScope: Equatable, Sendable {
    /// The whole vault: the setting's `*` (or `/`).
    package let isEverything: Bool
    /// Vault-relative folders, as `relative` makes them; none empty.
    package let folders: [String]

    package init(_ entries: [String]) {
        var everything = false
        var folders: [String] = []
        for entry in entries {
            let trimmed = entry.trimmingCharacters(in: .whitespacesAndNewlines)
            if trimmed == "*" || trimmed == "/" {
                everything = true
                continue
            }
            guard let folder = Self.relative(trimmed), !folder.isEmpty else { continue }
            if !folders.contains(where: { $0.lowercased() == folder.lowercased() }) { folders.append(folder) }
        }
        isEverything = everything
        self.folders = everything ? [] : folders
    }

    /// The whole vault, as before the setting.
    package static let everything = NotesAgentScope(["*"])

    /// Nothing at all: an empty list.
    package var isNothing: Bool { !isEverything && folders.isEmpty }

    /// A vault-relative path made plain: empty and `.` parts dropped, a
    /// leading slash too; nil when a part is `..` — never counted inside a
    /// folder, whatever follows it. Pure.
    package static func relative(_ path: String) -> String? {
        var parts: [String] = []
        for part in path.split(separator: "/", omittingEmptySubsequences: true) {
            if part == "." { continue }
            if part == ".." { return nil }
            parts.append(String(part))
        }
        return parts.joined(separator: "/")
    }

    /// Whether `path` (vault-relative) is in one of the folders as written.
    /// Case is ignored where the disk ignores it (`foldsCase`, the Mac's
    /// usual volumes); a case-sensitive one compares exactly. Pure.
    package func allows(written path: String, foldsCase: Bool = true) -> Bool {
        guard let plain = Self.relative(path), !plain.isEmpty else { return false }
        if isEverything { return true }
        return folders.contains { folder in Self.isInside(plain, folder, foldsCase: foldsCase) }
    }

    /// `path` is `folder` or below it.
    private static func isInside(_ path: String, _ folder: String, foldsCase: Bool) -> Bool {
        let (path, folder) = foldsCase ? (path.lowercased(), folder.lowercased()) : (path, folder)
        return path == folder || path.hasPrefix(folder + "/")
    }

    /// Whether the vault's volume ignores case in names, as APFS usually does;
    /// unknown counts as sensitive — the stricter.
    package static func foldsCase(_ vault: NotesVault) -> Bool {
        let sensitive = try? vault.root.resourceValues(forKeys: [.volumeSupportsCaseSensitiveNamesKey]).volumeSupportsCaseSensitiveNames
        return sensitive == false
    }

    /// Whether `path` is allowed both as written and as the disk resolves
    /// it, its folders' own links resolved too. The whole vault takes the
    /// index's notes as they are, as before the setting.
    package func allows(_ path: String, in vault: NotesVault) -> Bool {
        if isEverything { return allows(written: path) }
        let folds = Self.foldsCase(vault)
        guard allows(written: path, foldsCase: folds), let plain = Self.relative(path) else { return false }
        let resolved = Self.resolved(vault.root.appendingPathComponent(plain))
        return folders.contains { folder in
            Self.isInside(resolved, Self.resolved(vault.root.appendingPathComponent(folder, isDirectory: true)), foldsCase: folds)
        }
    }

    /// Whether a note's properties keep it from agents: `agents: false`.
    package static func isWithheld(_ document: NoteDocument?) -> Bool {
        switch document?.properties["agents"] {
        case .bool(false): true
        case .text(let text): ["false", "no", "off"].contains(text.trimmingCharacters(in: .whitespaces).lowercased())
        default: false
        }
    }

    /// `url` with its symlinks resolved — the part that exists; what
    /// follows it (a folder a drawing will make) appended as written.
    /// A dangling link counts as there: never stepped over. Bounded, and
    /// never past `/`.
    package static func resolved(_ url: URL) -> String {
        let files = FileManager.default
        var existing = url.standardizedFileURL
        var rest: [String] = []
        var steps = 0
        while (try? files.attributesOfItem(atPath: existing.path)) == nil, existing.pathComponents.count > 1, steps < 256 {
            rest.insert(existing.lastPathComponent, at: 0)
            existing = existing.deletingLastPathComponent()
            steps += 1
        }
        return rest.reduce(existing.resolvingSymlinksInPath()) { url, part in url.appendingPathComponent(part) }.standardizedFileURL.path
    }

    /// What an agent is told when a tool finds nothing it may reach.
    package static let settingName = "Settings ▸ Notes ▸ Folders agents can read"
}
