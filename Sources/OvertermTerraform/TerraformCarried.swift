import AppKit
import Combine
import Foundation

/// Whether what an init puts into a folder came with its repository instead.
/// Validate and terraform-ls start the programs that are in `.terraform`: an
/// init of the person's fetched those, checked against the lock file, but a
/// repository can carry a `.terraform` of its own, with any program in it
/// and a lock file to match. Opening one of its files was enough to run it.
package struct TerraformCarried: Equatable, Sendable {
    /// Each file, with what tells it from another in its place. What a
    /// person says yes to is these.
    package var files: Set<String> = []
    /// The folders they are in, sorted: `live/.terraform`.
    package var places: [String] = []
    /// There is a repository, and git doesn't answer.
    package var isUnsure = false

    package static let question = "Start providers that came with the repository?"
    package var detail: String {
        "terraform validate and Terraform's language server start the providers \(said): programs that no init of yours fetched. "
            + "They get none of your credentials, but run as you."
    }

    /// In a sentence, after "the providers".
    package var said: String {
        if isUnsure { return "here, and git can't say whether they are the repository's own" }
        let named = places.prefix(3).map { VisibleText.displayed($0) }.joined(separator: ", ")
        let more = places.count > 3 ? " and \(places.count - 3) more" : ""
        return "in \(named)\(more), and \(files.count == 1 ? "1 file there is" : "\(files.count) files there are") the repository's own"
    }

    /// Of a folder alone, which is all that validate starts something of, or
    /// (`whole`) of a checkout with every folder in it, its submodules' too,
    /// as terraform-ls does. Nil: there is nothing to start, or an init here
    /// put it there; where there is no repository nobody can have carried it.
    package static func read(_ folder: URL, whole: Bool) async -> TerraformCarried? {
        // One name for each file, whichever way was gone to it.
        let folder = folder.resolvingSymlinksInPath().standardizedFileURL
        if !whole, !exists(folder.appendingPathComponent(".terraform")) { return nil }
        guard isInRepository(folder) else { return nil }
        // By whatever name the disk takes for the same: most see no difference between capitals.
        let name = whole ? ":(icase)*.terraform*" : ":(icase).terraform*"
        let arguments = ["ls-files", "--recurse-submodules", "--stage", "-z", "--", name]
        guard let listed = try? await Git.run(arguments, in: folder, environment: ["GIT_LITERAL_PATHSPECS": "0"]) else {
            return TerraformCarried(files: ["\(folder.path) can't be told"], isUnsure: true)
        }
        var found = TerraformCarried()
        var places: Set<String> = []
        for entry in listed.split(separator: "\0") {
            let parts = entry.split(separator: "\t", maxSplits: 1)
            guard parts.count == 2, let place = place(of: String(parts[1])) else { continue }
            var info = stat()
            // One that isn't on the disk starts nothing.
            guard lstat(folder.appendingPathComponent(String(parts[1])).path, &info) == 0 else { continue }
            // As git has it, and as it is now: somebody may have written over it.
            found.files.insert("\(folder.path)/\(parts[1]) \(parts[0]) \(info.st_size) \(info.st_mtimespec.tv_sec).\(info.st_mtimespec.tv_nsec)")
            places.insert(folder.lastPathComponent + "/" + place)
        }
        found.places = places.sorted()
        return found.files.isEmpty ? nil : found
    }

    /// The part of a path up to its `.terraform`: a folder, or a link or
    /// another repository in its place.
    package static func place(of path: String) -> String? {
        let parts = path.split(separator: "/", omittingEmptySubsequences: false)
        guard let index = parts.firstIndex(where: { $0.lowercased() == ".terraform" }) else { return nil }
        return parts[...index].joined(separator: "/")
    }

    /// Whether a repository is at `folder` or above it. Bounded, and it stops at "/".
    package static func isInRepository(_ folder: URL) -> Bool {
        var directory = folder.standardizedFileURL
        for _ in 0..<256 {
            if exists(directory.appendingPathComponent(".git")) { return true }
            if directory.pathComponents.count <= 1 { return false }
            directory = directory.deletingLastPathComponent().standardizedFileURL
        }
        return true
    }

    /// A link that leads nowhere is there, too.
    private static func exists(_ url: URL) -> Bool {
        var info = stat()
        return lstat(url.path, &info) == 0
    }
}

/// Which of those the person said yes to, for as long as the app runs, and
/// the checkouts whose terraform-ls waits for a yes.
@MainActor
package final class TerraformCarriedProviders: ObservableObject {
    package static let shared = TerraformCarriedProviders()

    private var agreed: Set<String> = []
    /// A checkout's, as it was looked at last, by its path.
    @Published private var looked: [String: TerraformCarried?] = [:]
    private var looking: Set<String> = []
    /// A test's stand-in.
    package var read: @Sendable (_ folder: URL, _ whole: Bool) async -> TerraformCarried? = { await TerraformCarried.read($0, whole: $1) }
    /// Asks the person, over a window; a scenario's stand-in. An isolated run without one says no.
    package var asks: (@MainActor (TerraformCarried, NSWindow?) async -> Bool)?

    package init() {}

    package func agree(_ carried: TerraformCarried) {
        agreed.formUnion(carried.files)
        NotificationCenter.default.post(name: .languageServersMayStart, object: nil)
        objectWillChange.send()
    }

    /// What `folder` carries that nobody said yes to.
    package func notAgreed(_ folder: URL) async -> TerraformCarried? {
        await read(folder, false).flatMap { $0.files.isSubset(of: agreed) ? nil : $0 }
    }

    /// What keeps the checkout's terraform-ls from being started.
    package func holds(_ checkout: URL) -> TerraformCarried? {
        guard case .some(.some(let carried)) = looked[checkout.standardizedFileURL.path], !carried.files.isSubset(of: agreed) else { return nil }
        return carried
    }

    /// Whether terraform-ls may start for a checkout now. Unknown at first:
    /// no, and `languageServersMayStart` says when it may. A yes is good for
    /// one start: somebody may have pulled another provider by the next.
    package func mayServe(_ checkout: URL) -> Bool {
        let key = checkout.standardizedFileURL.path
        guard TerraformCarried.isInRepository(checkout) else { return true }
        guard let known = looked[key] else {
            look(checkout)
            return false
        }
        if let carried = known, !carried.files.isSubset(of: agreed) { return false }
        looked[key] = nil
        return true
    }

    /// A file of the checkout opens: what kept its terraform-ls may be gone, or another.
    package func lookAgain(_ checkout: URL) {
        if holds(checkout) != nil { look(checkout) }
    }

    private func look(_ checkout: URL) {
        let key = checkout.standardizedFileURL.path
        guard looking.insert(key).inserted else { return }
        Task {
            let found = await read(checkout, true)
            looking.remove(key)
            looked[key] = .some(found)
            if holds(checkout) == nil { NotificationCenter.default.post(name: .languageServersMayStart, object: nil) }
        }
    }

    /// The question, as a sheet.
    package func ask(_ carried: TerraformCarried, over window: NSWindow?) async -> Bool {
        if let asks { return await asks(carried, window) }
        guard !AppEnvironment.isIsolated, let window else { return false }
        let alert = NSAlert()
        alert.messageText = TerraformCarried.question
        alert.informativeText = carried.detail
        // Never by a Return that was meant for the text.
        alert.addButton(withTitle: "Start").keyEquivalent = ""
        alert.addButton(withTitle: "Cancel")
        return await alert.beginSheetModal(for: window) == .alertFirstButtonReturn
    }
}
