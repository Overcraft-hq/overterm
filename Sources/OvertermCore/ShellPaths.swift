import Foundation

/// A path as typed into a shell: relative to the pane's folder where it is
/// inside it, quoted where it needs to be.
package enum ShellPaths {
    package nonisolated static func relativePath(_ url: URL, cwd: String?) -> String {
        let path = url.standardizedFileURL.path
        guard let cwd = cwd.map({ URL(fileURLWithPath: $0).standardizedFileURL.path }) else { return path }
        if path == cwd { return "." }
        return path.hasPrefix(cwd + "/") ? String(path.dropFirst(cwd.count + 1)) : path
    }

    package nonisolated static func shellQuoted(_ path: String) -> String {
        let safe = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "/._-+,:@%"))
        if path.unicodeScalars.allSatisfy(safe.contains) { return path }
        if ShellWord.hasControl(path) { return ShellWord.ansiC(path) }
        return "'" + path.replacingOccurrences(of: "'", with: "'\\''", options: .literal) + "'"
    }
}
