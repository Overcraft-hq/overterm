import AppKit
import Combine
import Foundation

/// Whether what an init puts into a folder came with its repository instead.
/// A plan, a test, validate and terraform-ls start the programs that are
/// there: an init of the person's fetched those, checked against the lock
/// file, but a repository can carry a `.terraform` of its own, with any
/// program in it and a lock file to match, or have an init take them from its
/// own files. Opening one of its files was enough to run it.
///
/// An init takes a provider from the root's own `terraform.d/plugins` too, or
/// from wherever the person's settings say, and leaves a link to it or a
/// copy. So a link is what it leads to, and those places count once there was
/// an init.
package struct TerraformCarried: Equatable, Sendable {
    /// Each file, with what tells it from another in its place. What a
    /// person says yes to is these.
    package var files: Set<String> = []
    /// The folders they are in, sorted: `live/.terraform`.
    package var places: [String] = []
    /// There is a repository, and git doesn't answer, or not all could be read.
    package var isUnsure = false
    /// A file of the repository that terraform has its own settings from,
    /// `shop/dev.tfrc`, and how many of `files` it is (a link, and what it leads to).
    package var settings: String?
    /// The same file where nobody can tell what it names: a person's own, too.
    package var untold: String?
    package var settingsFiles = 0
    /// Where the files are: what to look at for a change.
    package var paths: Set<String> = []

    /// What is to start them, and so what counts.
    package enum Scope: Hashable, Sendable {
        /// A folder's validate, or an agent's read of it: that folder, with settings of ours.
        case root
        /// terraform-ls: a checkout with every folder in it, its submodules' too.
        case checkout
        /// A run with the person's variables, which can name a file that
        /// terraform has its own settings from (`TerraformEnvironment.settingsFile`):
        /// that can name a program for a provider, and no init is needed
        /// (`TerraformChosen`).
        case run(settings: TerraformSettings?)
        /// An init with those: what is there for it to take counts already.
        case initialize(settings: TerraformSettings?)

        var settings: TerraformSettings? {
            switch self {
            case .root, .checkout: nil
            case .run(let settings), .initialize(let settings): settings
            }
        }

        var isInit: Bool { if case .initialize = self { true } else { false } }
    }

    package static let question = "Start providers that came with the repository?"
    package var detail: String {
        "terraform validate and Terraform's language server start the providers \(said): programs that no init of yours fetched. "
            + "They get none of your credentials, but run as you."
    }

    /// In a sentence, after "the providers".
    package var said: String {
        if isUnsure { return "here, and git can't say whether they are the repository's own" }
        let count = files.count - settingsFiles
        return "in \(named), and \(count == 1 ? "1 file there is" : "\(count) files there are") the repository's own"
    }

    private var named: String {
        let named = places.prefix(3).map { VisibleText.displayed($0) }.joined(separator: ", ")
        return named + (places.count > 3 ? " and \(places.count - 3) more" : "")
    }

    /// Of its own, in a question about something that starts them.
    package var sentence: String {
        if isUnsure { return "Git can't say whether the providers in .terraform came with the repository: they may be any program." }
        var sentences: [String] = []
        if !places.isEmpty {
            let count = files.count - settingsFiles
            sentences.append(
                "It may start providers that came with the repository, not from a registry: \(count == 1 ? "1 file" : "\(count) files") in \(named). They may be any program."
            )
        }
        if let settings {
            sentences.append(
                "Terraform has its own settings from a file of the repository, \(VisibleText.displayed(settings)): they can name any program as a provider.")
        }
        if let untold {
            sentences.append("What Terraform's settings in \(VisibleText.displayed(untold)) name can't be told: it may be a program of the repository.")
        }
        return sentences.joined(separator: " ")
    }

    /// Nil: there is nothing to start, or an init here put it there; where
    /// there is no repository nobody can have carried it.
    package static func read(_ folder: URL, _ scope: Scope = .root) async -> TerraformCarried? {
        let given = folder.path
        let ground = await TerraformPanelModel.blocking { () -> (folder: String, top: String, hasInit: Bool)? in
            let hasInit = scope == .checkout || exists(given + "/.terraform") || (scope.isInit && exists(given + "/terraform.d"))
            guard hasInit || scope.settings != nil else { return nil }
            // One name for each file, whichever way was gone to it.
            guard let folder = TerraformMCPPath.real(given), let top = top(of: folder) else { return nil }
            return (folder, top, hasInit)
        }
        guard let ground else { return nil }
        var looks = TerraformCarriedLooks(top: ground.top)
        do {
            if ground.hasInit { try await looks.all(in: ground.folder, scope) }
            if let settings = scope.settings {
                guard let files = await TerraformPanelModel.blocking({ settings.files() }) else { throw TerraformCarriedLooks.Unsure() }
                for file in files { try await looks.settings(file, from: ground.folder, hasInit: ground.hasInit || scope.isInit) }
            }
        } catch {
            return TerraformCarried(files: ["\(ground.folder) can't be told"], isUnsure: true)
        }
        return looks.found.files.isEmpty ? nil : looks.found
    }

    /// The part of a path up to its `.terraform`, or to its `terraform.d`
    /// where that has plugins: a folder, or a link or another repository in
    /// its place.
    package static func place(of path: String) -> String? {
        let parts = path.split(separator: "/", omittingEmptySubsequences: false)
        for index in parts.indices {
            let name = parts[index].lowercased()
            let hasPlugins = index + 1 == parts.endIndex || parts[index + 1].lowercased() == "plugins"
            if name == ".terraform" || (name == "terraform.d" && hasPlugins) { return parts[...index].joined(separator: "/") }
        }
        return nil
    }

    /// Whether a file is of a provider, by where it is in a mirror: packed in
    /// `host/namespace/type/terraform-provider-….zip`, or
    /// `host/namespace/type/1.0.0/platform/…`.
    static func isInMirror(_ path: String) -> Bool {
        let parts = path.split(separator: "/", omittingEmptySubsequences: false)
        if parts.count == 4 { return isProgram(String(parts[3])) }
        return parts.count >= 6 && parts[3].first.map { ("0"..."9").contains($0) } == true && parts[4].contains("_")
    }

    /// How the name of a provider's program begins, and of one that is packed.
    static let program = "terraform-provider-"
    /// In any capitals: terraform takes a packed one so.
    static func isProgram(_ name: String) -> Bool { name.lowercased().hasPrefix(program) }

    /// Whether a repository is at `folder` or above it.
    package static func isInRepository(_ folder: URL) -> Bool { top(of: folder.standardizedFileURL.path) != nil }

    /// The outermost repository a folder is in: a submodule comes with the
    /// repository too. Bounded, and it stops at "/".
    private static func top(of folder: String) -> String? {
        var (directory, found) = (folder, String?.none)
        // No path has more parts: it is 1,024 bytes at most.
        for _ in 0..<1_024 {
            if exists(directory + "/.git") { found = directory }
            guard directory != "/", let slash = directory.lastIndex(of: "/") else { break }
            directory = slash == directory.startIndex ? "/" : String(directory[..<slash])
        }
        return found
    }

    /// A link that leads nowhere is there, too.
    static func exists(_ path: String) -> Bool {
        var info = stat()
        return lstat(path, &info) == 0
    }
}

/// What was found so far. What it throws: nobody can say.
private struct TerraformCarriedLooks {
    fileprivate struct Unsure: Error {}

    /// From `providers`: its host, namespace, type, version, platform, and the files there.
    private static let deepest = 6
    /// So much is looked at in one root's, and so many links are followed one after another.
    private static let most = 20_000
    private static let steps = 16

    /// The repository's own folder, as the disk names it.
    let top: String
    var found = TerraformCarried()

    init(top: String) { self.top = top }

    mutating func all(in folder: String, _ scope: TerraformCarried.Scope) async throws {
        let isWhole = scope == .checkout
        // By whatever name the disk takes for the same: most see no difference between capitals.
        let names = isWhole ? [":(icase)*.terraform*", ":(icase)*terraform.d*"] : [":(icase).terraform*", ":(icase)terraform.d*"]
        for entry in try await listed(in: folder, names) {
            guard let place = TerraformCarried.place(of: entry.path) else { continue }
            let own = folder + "/" + place
            let isInit = place.lowercased().hasSuffix(".terraform")
            guard isInit || scope.isInit || TerraformCarried.exists((own as NSString).deletingLastPathComponent + "/.terraform") else { continue }
            has(folder + "/" + entry.path, entry.stage, place: (folder as NSString).lastPathComponent + "/" + place)
        }
        var roots: Set<String> = [folder]
        if isWhole {
            // Where there is a root in it. Those that git doesn't have aren't looked for.
            let files = try await listed(in: folder, [":(icase)*.tf", ":(icase)*.tf.json"])
            roots.formUnion(files.map { ((folder + "/" + $0.path) as NSString).deletingLastPathComponent })
        }
        let isInit = scope.isInit
        for root in roots.sorted() {
            guard let links = await TerraformPanelModel.blocking({ Self.links(in: root, isInit: isInit) }) else { throw Unsure() }
            for link in links { _ = try await leads(link) }
        }
    }

    /// The links that an init has left in a root, or takes from there; nil
    /// where not all of it could be read. Blocking.
    private static func links(in root: String, isInit: Bool) -> [String]? {
        let hasInit = TerraformCarried.exists(root + "/.terraform")
        var folders: [(path: String, depth: Int)] = []
        if hasInit { folders += [(root + "/.terraform", 0), (root + "/.terraform/providers", 1)] }
        if hasInit || isInit { folders += [(root + "/terraform.d", 0), (root + "/terraform.d/plugins", 1)] }
        return follow(folders)
    }

    /// The links there are, as deep as a provider is from the folder at 1;
    /// nil where not all of it could be read. Blocking.
    private static func follow(_ start: [(path: String, depth: Int)]) -> [String]? {
        var folders = start
        var (links, led, looked) = ([String](), Set<String>(), 0)
        while let (path, depth) = folders.popLast() {
            var info = stat()
            guard lstat(path, &info) == 0 else { continue }
            if info.st_mode & S_IFMT == S_IFLNK {
                // Many versions of one lead to one place. One that leads nowhere starts nothing.
                if let to = TerraformMCPPath.real(path), led.insert(to).inserted { links.append(path) }
            } else if info.st_mode & S_IFMT == S_IFDIR, (1...deepest).contains(depth) {
                guard let names = try? FileManager.default.contentsOfDirectory(atPath: path) else { return nil }
                looked += names.count
                guard looked <= most else { return nil }
                folders += names.map { (path + "/" + $0, depth + 1) }
            }
        }
        return links
    }

    /// What git has of that which is found by this path, link after link:
    /// the last of them.
    @discardableResult
    mutating func leads(_ start: String) async throws -> String? {
        var (path, found) = (start, String?.none)
        for _ in 0..<Self.steps {
            let next = path as NSString
            // By its folder's own name; of `a/..` there is none but that of all of it.
            let isNamed = !["", ".", "..", "/"].contains(next.lastPathComponent)
            guard let real = TerraformMCPPath.real(isNamed ? next.deletingLastPathComponent : path) else { return found }
            let at = isNamed ? (real == "/" ? "" : real) + "/" + next.lastPathComponent : real
            let (folder, name) = ((at as NSString).deletingLastPathComponent, (at as NSString).lastPathComponent)
            if at == top || at.hasPrefix(top + "/") {
                let place = (top as NSString).lastPathComponent + at.dropFirst(top.count)
                let entries = try await at == top ? listed(in: at, ["."]) : listed(in: folder, [":(literal)" + name])
                for entry in entries where has((at == top ? at : folder) + "/" + entry.path, entry.stage, place: place) { found = place }
            }
            guard let to = try? FileManager.default.destinationOfSymbolicLink(atPath: at) else { return found }
            path = to.hasPrefix("/") ? to : folder + "/" + to
        }
        // A ring leads nowhere, and starts nothing.
        return found
    }

    /// What terraform's settings in a file name, and the file itself, where
    /// they are the repository's. Paths are from `folder`, as terraform takes them.
    mutating func settings(_ named: String, from folder: String, hasInit: Bool) async throws {
        func full(_ path: String) -> String { path.hasPrefix("/") ? path : folder + "/" + path }
        let path = full(named)
        // They have a sentence of their own.
        let (places, count) = (found.places, found.files.count)
        let theirs = try await leads(path)
        found.settings = found.settings ?? theirs
        found.places = places
        let chosen: TerraformChosen
        switch await TerraformPanelModel.blocking({ Self.settings(at: path) }) {
        case .none: chosen = TerraformChosen()
        case .chosen(let read): chosen = read
        case .untold(let file):
            found.files.insert(file)
            found.untold = found.untold ?? theirs ?? path
            chosen = TerraformChosen()
        case .unsure: throw Unsure()
        }
        found.settingsFiles += found.files.count - count
        for programs in chosen.overrides { try await self.programs(full(programs)) }
        if hasInit { for mirror in chosen.mirrors { try await self.mirror(full(mirror)) } }
    }

    private enum Settings: Sendable {
        case none, unsure
        case chosen(TerraformChosen)
        /// The file, with what tells it from another in its place.
        case untold(String)
    }

    /// Blocking.
    private static func settings(at path: String) -> Settings {
        var info = stat()
        guard stat(path, &info) == 0 else { return isNothing(errno) ? .none : .unsure }
        // Not a pipe: it would wait for somebody to write.
        if info.st_mode & S_IFMT == S_IFREG, info.st_size <= TerraformChosen.longest, let data = FileManager.default.contents(atPath: path),
            let text = String(data: data, encoding: .utf8), let chosen = TerraformChosen.read(text)
        {
            return .chosen(chosen)
        }
        return .untold("\(path) can't be told \(now(info))")
    }

    private static func isNothing(_ error: Int32) -> Bool { error == ENOENT || error == ENOTDIR }

    /// As a file is now: somebody may have written over it.
    private static func now(_ info: stat) -> String { "\(info.st_size) \(info.st_mtimespec.tv_sec).\(info.st_mtimespec.tv_nsec)" }

    /// A folder that a provider's program is started in, whatever else is there.
    private mutating func programs(_ folder: String) async throws {
        let programs = await TerraformPanelModel.blocking { () -> [String]? in
            var info = stat()
            guard stat(folder, &info) == 0 else { return Self.isNothing(errno) ? [] : nil }
            guard info.st_mode & S_IFMT == S_IFDIR else { return [] }
            return try? FileManager.default.contentsOfDirectory(atPath: folder).filter(TerraformCarried.isProgram).sorted()
        }
        guard let programs else { throw Unsure() }
        for program in programs { try await leads(folder + "/" + program) }
    }

    /// What an init can take from a folder of the repository's. One elsewhere
    /// is the person's, but for what its links lead back to.
    private mutating func mirror(_ folder: String) async throws {
        let place = await TerraformPanelModel.blocking { () -> (at: String?, isSure: Bool) in
            var info = stat()
            guard stat(folder, &info) == 0 else { return (nil, Self.isNothing(errno)) }
            guard info.st_mode & S_IFMT == S_IFDIR else { return (nil, true) }
            let at = TerraformMCPPath.real(folder)
            return (at, at != nil)
        }
        guard place.isSure else { throw Unsure() }
        guard let at = place.at else { return }
        if at == top || at.hasPrefix(top + "/") {
            let name = (top as NSString).lastPathComponent + at.dropFirst(top.count)
            for entry in try await listed(in: at, ["."]) where TerraformCarried.isInMirror(entry.path) {
                has(at + "/" + entry.path, entry.stage, place: name)
            }
        }
        guard let links = await TerraformPanelModel.blocking({ Self.follow([(at, 1)]) }) else { throw Unsure() }
        for link in links { try await leads(link) }
    }

    @discardableResult
    private mutating func has(_ file: String, _ stage: String, place: String) -> Bool {
        var info = stat()
        // One that isn't on the disk starts nothing.
        guard lstat(file, &info) == 0 else { return false }
        // As git has it, and as it is now.
        if found.files.insert("\(file) \(stage) \(Self.now(info))").inserted,
            !found.places.contains(place)
        {
            found.places = (found.places + [place]).sorted()
        }
        found.paths.insert(file)
        return true
    }

    /// What git has by these names, each with what git says of it.
    private func listed(in folder: String, _ names: [String]) async throws -> [(stage: String, path: String)] {
        let folder = URL(fileURLWithPath: folder, isDirectory: true)
        func ask(_ how: [String]) async -> String? {
            try? await Git.run(["ls-files", "--recurse-submodules"] + how + ["-z", "--"] + names, in: folder, environment: ["GIT_LITERAL_PATHSPECS": "0"])
        }
        if let staged = await ask(["--stage"]) {
            return staged.split(separator: "\0").compactMap { entry in
                let parts = entry.split(separator: "\t", maxSplits: 1)
                return parts.count == 2 ? (String(parts[0]), String(parts[1])) : nil
            }
        }
        // A git before 2.36 has no `--stage` for submodules.
        guard let plain = await ask([]) else { throw Unsure() }
        return plain.split(separator: "\0").map { ("", String($0)) }
    }
}

/// Which of those the person said yes to, for as long as the app runs — one
/// yes for whatever starts them —, and the checkouts whose terraform-ls waits
/// for a yes.
@MainActor
package final class TerraformCarriedProviders: ObservableObject {
    package static let shared = TerraformCarriedProviders()

    private var agreed: Set<String> = []
    /// A checkout's, as it was looked at last, by its path.
    @Published private var looked: [String: TerraformCarried?] = [:]
    private var looking: Set<String> = []
    /// Those where something changed while they were looked at.
    private var changed: Set<String> = []
    /// Those whose terraform-ls waits for the answer.
    private var wanted: Set<String> = []
    private var watches: [String: Watch] = [:]
    /// A test's stand-in.
    package var read: @Sendable (_ folder: URL, _ scope: TerraformCarried.Scope) async -> TerraformCarried? = { await TerraformCarried.read($0, $1) }
    /// Asks the person, over a window; a scenario's stand-in. An isolated run without one says no.
    package var asks: (@MainActor (TerraformCarried, NSWindow?) async -> Bool)?

    package init() {}

    /// What tells that a checkout's may have changed.
    private struct Watch {
        var watchers: [DirectoryWatcher] = []
        /// The files that were found last, wherever they are.
        var paths: Set<String> = []
    }

    package func isAgreed(_ carried: TerraformCarried) -> Bool { carried.files.isSubset(of: agreed) }

    package func agree(_ carried: TerraformCarried) {
        agreed.formUnion(carried.files)
        NotificationCenter.default.post(name: .languageServersMayStart, object: nil)
        objectWillChange.send()
    }

    /// What `folder` carries that nobody said yes to.
    package func notAgreed(_ folder: URL, _ scope: TerraformCarried.Scope = .root) async -> TerraformCarried? {
        await read(folder, scope).flatMap { isAgreed($0) ? nil : $0 }
    }

    /// Why a run of `name` may not start now: asked for the last time just
    /// before it does, since what the person said yes to may be another by then.
    package func refusal(_ name: String, _ folder: URL, _ scope: TerraformCarried.Scope) async -> String? {
        await notAgreed(folder, scope).map { "Nobody said yes to what \(name) has now. \($0.sentence) Start it again: you are asked first." }
    }

    /// What keeps the checkout's terraform-ls from being started.
    package func holds(_ checkout: URL) -> TerraformCarried? {
        guard case .some(.some(let carried)) = looked[checkout.standardizedFileURL.path], !isAgreed(carried) else { return nil }
        return carried
    }

    /// Whether terraform-ls may start for a checkout now. Unknown at first:
    /// no, and `languageServersMayStart` says when it may. A yes is good for
    /// one start: somebody may have pulled another provider by the next. One
    /// that comes while it runs stops it (`settle`).
    package func mayServe(_ checkout: URL) -> Bool {
        let key = checkout.standardizedFileURL.path
        guard TerraformCarried.isInRepository(checkout) else { return true }
        guard let known = looked[key] else {
            wanted.insert(key)
            look(checkout)
            return false
        }
        if let carried = known, !isAgreed(carried) { return false }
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
        // Watched from before it is looked at: nothing that comes later is missed.
        watch(checkout)
        Task {
            changed.remove(key)
            var found = await read(checkout, .checkout)
            // Somebody still writes: after so many, what was found last, and another look.
            for _ in 0..<8 where changed.remove(key) != nil { found = await read(checkout, .checkout) }
            looking.remove(key)
            settle(checkout, found)
            if changed.remove(key) != nil { look(checkout) }
        }
    }

    private func settle(_ checkout: URL, _ found: TerraformCarried?) {
        let key = checkout.standardizedFileURL.path
        watches[key]?.paths = found?.paths ?? []
        let isWaiting = wanted.remove(key) != nil || holds(checkout) != nil
        if let found, !isAgreed(found) {
            looked[key] = .some(found)
            // One that runs may start them any moment.
            LanguageServers.shared.stop("terraform", root: checkout)
        } else if isWaiting {
            looked[key] = .some(found)
            NotificationCenter.default.post(name: .languageServersMayStart, object: nil)
        }
    }

    private func watch(_ checkout: URL) {
        let key = checkout.standardizedFileURL.path
        guard watches[key] == nil, let real = TerraformMCPPath.real(checkout.path) else { return }
        watches[key] = Watch()
        func add(_ folders: [URL]) {
            let watcher = DirectoryWatcher(roots: folders) { [weak self] (events: [DirectoryWatcher.Event]) in self?.happened(events, in: checkout) }
            if let watcher { watches[key]?.watchers.append(watcher) }
        }
        add([URL(fileURLWithPath: real, isDirectory: true)])
        Task {
            // A worktree's index is elsewhere.
            let folders = await DiffModel.gitDirectories(outside: checkout).compactMap { TerraformMCPPath.real($0.path) }
            guard !folders.isEmpty else { return }
            add(folders.map { URL(fileURLWithPath: $0, isDirectory: true) })
            changes(checkout)
        }
    }

    /// Of all that happens in a checkout: only what can be of the providers, or git's list of files.
    private func happened(_ events: [DirectoryWatcher.Event], in checkout: URL) {
        let paths = watches[checkout.standardizedFileURL.path]?.paths ?? []
        let matters = events.contains { event in
            event.flags.contains(.mustScanSubdirectories) || paths.contains(event.path) || event.path.range(of: ".terraform/", options: .caseInsensitive) != nil
                || event.path.range(of: "terraform.d", options: .caseInsensitive) != nil || event.path.lowercased().hasSuffix("/.terraform")
                || (event.path.hasSuffix("/index") && event.path.contains(".git/"))
        }
        if matters { changes(checkout) }
    }

    private func changes(_ checkout: URL) {
        changed.insert(checkout.standardizedFileURL.path)
        look(checkout)
    }

    /// The question, as a sheet. `detail`: what else than a validate would start them.
    package func ask(_ carried: TerraformCarried, detail: String? = nil, over window: NSWindow?) async -> Bool {
        if let asks { return await asks(carried, window) }
        guard !AppEnvironment.isIsolated, let window else { return false }
        let alert = NSAlert()
        alert.messageText = TerraformCarried.question
        alert.informativeText = detail ?? carried.detail
        // Never by a Return that was meant for the text.
        alert.addButton(withTitle: "Start").keyEquivalent = ""
        alert.addButton(withTitle: "Cancel")
        return await alert.beginSheetModal(for: window) == .alertFirstButtonReturn
    }

    /// The same for something that an agent asks for: the pane's sheet, or a card in the Inbox.
    package func askForAgent(_ carried: TerraformCarried, root: String, by agent: String) async -> Bool {
        if let asks { return await asks(carried, nil) }
        // A guarded run has nobody to answer.
        guard !AppEnvironment.guardsTerraform else { return false }
        var question = WriteConfirmation(
            title: "Start the providers of \(root) for the agent?",
            detail: "\(agent) asks for something that starts them. A provider is a program: it would run on this Mac outside whatever keeps the agent in, without your credentials.\n\n"
                + carried.sentence, button: "Start Them")
        question.returnCancels = true
        guard case .allowed = await MCPApprovals.shared.request(question, pane: MCPAsker.pane) else { return false }
        return true
    }
}
