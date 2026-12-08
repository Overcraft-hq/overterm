import AppKit

/// Each checkout's files last shown in the editor, most recent first
/// (EDIT-N3): what Go to File lists before anything is typed, and its
/// tie-break once something is. Paths relative to the checkout; at most
/// `perCheckout` a checkout and `checkoutLimit` checkouts. Pure.
package struct RecentFiles: Codable, Equatable {
    package static let perCheckout = 50
    package static let checkoutLimit = 100

    package struct Checkout: Codable, Equatable {
        /// The checkout's folder, standardized.
        package var root: String
        package var files: [String]

        package init(root: String, files: [String]) {
            self.root = root
            self.files = files
        }
    }

    /// The checkouts, the one used last first.
    package private(set) var checkouts: [Checkout] = []

    package init(checkouts: [Checkout] = []) {
        self.checkouts = checkouts
    }

    package static func key(_ root: URL) -> String { root.standardizedFileURL.path }

    /// `path` (relative to `root`) was shown: it goes first, and so does its checkout.
    package mutating func used(_ path: String, in root: URL) {
        guard !path.isEmpty else { return }
        let key = Self.key(root)
        var checkout = checkouts.first { $0.root == key } ?? Checkout(root: key, files: [])
        checkouts.removeAll { $0.root == key }
        checkout.files.removeAll { $0 == path }
        checkout.files.insert(path, at: 0)
        if checkout.files.count > Self.perCheckout { checkout.files.removeLast(checkout.files.count - Self.perCheckout) }
        checkouts.insert(checkout, at: 0)
        if checkouts.count > Self.checkoutLimit { checkouts.removeLast(checkouts.count - Self.checkoutLimit) }
    }

    /// `root`'s files, most recent first.
    package func files(in root: URL) -> [String] {
        let key = Self.key(root)
        return checkouts.first { $0.root == key }?.files ?? []
    }

    /// Drops `root`'s files that `keep` turns down (gone from disk);
    /// whether any went.
    @discardableResult
    package mutating func prune(in root: URL, keep: (String) -> Bool) -> Bool {
        let key = Self.key(root)
        guard let index = checkouts.firstIndex(where: { $0.root == key }) else { return false }
        let before = checkouts[index].files.count
        checkouts[index].files.removeAll { !keep($0) }
        return checkouts[index].files.count != before
    }

    /// `url` relative to `root`, or nil when it isn't inside it.
    package static func relativePath(of url: URL, in root: URL) -> String? {
        let path = url.standardizedFileURL.path
        let rootPath = root.standardizedFileURL.path
        guard path.hasPrefix(rootPath + "/") else { return nil }
        return String(path.dropFirst(rootPath.count + 1))
    }
}

/// The app's recent files on disk: `AppEnvironment.recentFilesFile`, an
/// isolated run's own. A use is written a moment later (switching files is
/// often); files gone from disk are dropped when Go to File shows them.
@MainActor
package final class RecentFilesStore {
    package static let shared = RecentFilesStore(file: AppEnvironment.recentFilesFile)

    package private(set) var recent: RecentFiles
    package let file: URL
    private var pendingSave: DispatchWorkItem?

    package init(file: URL) {
        self.file = file
        recent = Self.load(file) ?? RecentFiles()
    }

    /// The file's list; nil when there is none or it can't be read.
    package static func load(_ file: URL) -> RecentFiles? {
        guard let data = try? Data(contentsOf: file) else { return nil }
        return try? JSONDecoder().decode(RecentFiles.self, from: data)
    }

    /// `url` relative to `root` through symlinks (/var is /private/var: a
    /// tab's folder and a file's path may spell it differently), or nil.
    package static func relativePath(of url: URL, in root: URL) -> String? {
        RecentFiles.relativePath(of: url, in: root) ?? RecentFiles.relativePath(of: url.resolvingSymlinksInPath(), in: root.resolvingSymlinksInPath())
    }

    package func used(_ url: URL, in root: URL) {
        guard let path = Self.relativePath(of: url, in: root) else { return }
        let before = recent
        recent.used(path, in: root.resolvingSymlinksInPath())
        if recent != before { saveSoon() }
    }

    /// `root`'s recent files that are still there, most recent first; the
    /// ones gone are forgotten.
    package func existing(in root: URL) -> [String] {
        let root = root.resolvingSymlinksInPath()
        let exists = { (path: String) in FileManager.default.fileExists(atPath: root.appendingPathComponent(path).path) }
        if recent.prune(in: root, keep: exists) { saveSoon() }
        return recent.files(in: root)
    }

    private func saveSoon() {
        pendingSave?.cancel()
        let work = DispatchWorkItem { [weak self] in MainActor.assumeIsolated { self?.saveNow() } }
        pendingSave = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 1, execute: work)
    }

    /// Written now, readable by its owner only: it is what they worked on.
    package func saveNow() {
        pendingSave?.cancel()
        pendingSave = nil
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        guard let data = try? encoder.encode(recent) else { return }
        try? FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        guard (try? data.write(to: file, options: .atomic)) != nil else { return }
        try? FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file.path)
    }
}

/// ⌃` through the open files in the order they were last used (EDIT-N3):
/// the order is taken at the first press, each press while the modifier
/// is held goes one further, and the file it stops on becomes the most
/// recent once the modifier is let go. Pure.
package struct RecentFileCycle<ID: Hashable> {
    package private(set) var order: [ID]
    package private(set) var step = 0

    /// `stamps`' ids, the highest stamp first; equal stamps keep their order.
    package static func order(_ stamps: [(ID, Int)]) -> [ID] {
        stamps.enumerated().sorted { a, b in
            a.element.1 != b.element.1 ? a.element.1 > b.element.1 : a.offset < b.offset
        }.map(\.element.0)
    }

    package init(order: [ID]) {
        self.order = order
    }

    /// The next file, those closed meanwhile left out; back to the first
    /// after the last. Nil with fewer than two open.
    package mutating func next(open: Set<ID>) -> ID? {
        let current = order.indices.contains(step) ? order[step] : nil
        order.removeAll { !open.contains($0) }
        guard order.count > 1 else { return nil }
        step = (current.flatMap { order.firstIndex(of: $0) } ?? 0) + 1
        step %= order.count
        return order[step]
    }
}
