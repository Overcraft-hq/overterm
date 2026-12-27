import Foundation
import os

/// A state file that exists but can't be read — a hand edit gone wrong, a
/// newer version's format. It is moved aside rather than left in place: the
/// next save would write over it, and what was in it would be gone.
package enum UnreadableFile {
    private static let logger = Logger(subsystem: AppEnvironment.bundleIdentifier, category: "state")

    /// What `url` holds; nil where there is no file. One that is there and
    /// can't be read — `accepts` refuses a version it doesn't know — is set
    /// aside: its store begins empty, and its next save would write over it.
    package static func read<T: Decodable>(
        _ type: T.Type, from url: URL, decoder: JSONDecoder = JSONDecoder(), accepts: (T) -> Bool = { _ in true }
    ) -> T? {
        guard FileManager.default.fileExists(atPath: url.path) else { return nil }
        if let data = try? Data(contentsOf: url), let value = try? decoder.decode(type, from: data), accepts(value) { return value }
        setAside(url)
        return nil
    }

    /// Whether a file of `url`'s name was set aside and still lies there.
    package static func isAnyAside(of url: URL) -> Bool {
        let names = (try? FileManager.default.contentsOfDirectory(atPath: url.deletingLastPathComponent().path)) ?? []
        return names.contains { $0.hasPrefix(url.deletingPathExtension().lastPathComponent + ".unreadable-") }
    }

    /// `snippets.json` → `snippets.unreadable-2026-09-27-143005.json`, next to
    /// it — `…-143005-2.json` when one was set aside that second already.
    /// Returns where it went (nil if it couldn't be moved).
    @discardableResult
    package static func setAside(_ url: URL, now: Date = Date()) -> URL? {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd-HHmmss"
        let stem = url.deletingPathExtension().lastPathComponent + ".unreadable-" + formatter.string(from: now)
        let folder = url.deletingLastPathComponent()
        let taken = { (name: String) -> Bool in
            let path = folder.appendingPathComponent(name).appendingPathExtension(url.pathExtension).path
            return FileManager.default.fileExists(atPath: path)
        }
        // Bounded: a hundred in one second is no hand edit.
        let name = ([stem] + (2...100).map { "\(stem)-\($0)" }).first { !taken($0) } ?? stem
        let aside = folder.appendingPathComponent(name).appendingPathExtension(url.pathExtension)
        do {
            try FileManager.default.moveItem(at: url, to: aside)
            logger.error("\(url.lastPathComponent, privacy: .public) unreadable, kept as \(aside.lastPathComponent, privacy: .public)")
            return aside
        } catch {
            logger.error("\(url.lastPathComponent, privacy: .public) unreadable and not moved: \(error.localizedDescription, privacy: .public)")
            return nil
        }
    }
}
