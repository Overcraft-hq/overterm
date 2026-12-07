import Darwin
import Foundation

/// Reload on save (BROW-G10): whether a page reloads for the files that
/// changed — its own switch over the setting, and the setting's patterns
/// of files that matter. Pure.
package enum BrowserReload {
    /// Whether a page reloads: its own switch when it was set, else the setting.
    package static func reloads(page override: Bool?, setting: Bool) -> Bool { override ?? setting }

    /// Whether `changed` (paths, absolute or from the checkout) asks for a
    /// reload under `patterns`: no patterns — or nothing known of what
    /// changed — always does; else one changed path matching one pattern.
    /// A pattern without `/` matches a file's name (`*.css`), one with `/`
    /// the path or its end (`src/*.tsx`); `*` crosses folders there.
    package static func shouldReload(changed: [String], patterns: [String]) -> Bool {
        let patterns = patterns.map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        guard !patterns.isEmpty, !changed.isEmpty else { return true }
        return changed.contains { path in patterns.contains { matches(path, $0) } }
    }

    package static func matches(_ path: String, _ pattern: String) -> Bool {
        if !pattern.contains("/") {
            return fnmatch(pattern, (path as NSString).lastPathComponent, 0) == 0
        }
        return fnmatch(pattern, path, 0) == 0 || fnmatch("*/" + pattern, path, 0) == 0
    }

    /// The paths whose entry in the changes moved between two reads: new,
    /// gone, or counted differently.
    package static func changedPaths(from old: [ChangedFile], to new: [ChangedFile]) -> [String] {
        Array(Set(Set(old).symmetricDifference(Set(new)).map(\.path))).sorted()
    }
}
