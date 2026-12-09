import Foundation

/// What Move to Trash reads of a path — at the verb, at the question and
/// again at the button: `lstat`'s identity, and the few facts the
/// never-list asks. Nothing is opened.
package struct DiskPathFacts: Equatable, Sendable {
    /// Nil: nothing is at the path now.
    package var identity: DiskIdentity?
    package var isSymlink = false
    package var isDirectory = false
    /// The folder it is in: another device than this one's makes it a mount point.
    package var parentDevice: Int64?
    /// A `.git` at its top: a repository, known to Overterm or not.
    package var hasGit = false
    /// macOS draws it as one file (an app, a Photos library).
    package var isPackage = false
    /// The folders above it, nearest first, as `stat` finds them (a link
    /// followed: what the kernel says the folder is) and whether each has
    /// a `.git` — up to the home, never it, and never `/`; bounded. Nil:
    /// not read (a test's facts), then only the path is compared.
    package var ancestors: [DiskAncestor]?
    /// Its folder couldn't be resolved (`realpath` failed): where it is
    /// isn't known — refused.
    package var parentUnresolved = false

    package init(
        identity: DiskIdentity?, isSymlink: Bool = false, isDirectory: Bool = false, parentDevice: Int64? = nil, hasGit: Bool = false, isPackage: Bool = false
    ) {
        self.identity = identity
        self.isSymlink = isSymlink
        self.isDirectory = isDirectory
        self.parentDevice = parentDevice
        self.hasGit = hasGit
        self.isPackage = isPackage
    }

    package var isMountPoint: Bool {
        guard let device = identity?.device, let parentDevice else { return false }
        return device != parentDevice
    }

    /// Read now: three `lstat`s and the package flag.
    package static func read(_ path: String) -> DiskPathFacts {
        var info = stat()
        guard lstat(path, &info) == 0 else { return DiskPathFacts(identity: nil) }
        let kind = info.st_mode & S_IFMT
        var facts = DiskPathFacts(identity: DiskIdentity(device: Int64(info.st_dev), inode: UInt64(info.st_ino)))
        facts.isSymlink = kind == S_IFLNK
        facts.isDirectory = kind == S_IFDIR
        facts.parentDevice = DiskIdentity.read((path as NSString).deletingLastPathComponent)?.device
        if facts.isDirectory {
            facts.hasGit = DiskIdentity.read((path as NSString).appendingPathComponent(".git")) != nil
            facts.isPackage = (try? URL(fileURLWithPath: path, isDirectory: true).resourceValues(forKeys: [.isPackageKey]))?.isPackage == true
        }
        if let ancestors = DiskAncestor.read(above: path) { facts.ancestors = ancestors } else { facts.parentUnresolved = true }
        return facts
    }
}

/// A folder above a row: what it is by `stat` and whether a `.git` is at
/// its top — a repository, known to Overterm or not.
package struct DiskAncestor: Equatable, Sendable {
    package var path: String
    package var identity: DiskIdentity?
    package var hasGit: Bool

    package init(path: String, identity: DiskIdentity?, hasGit: Bool) {
        self.path = path
        self.identity = identity
        self.hasGit = hasGit
    }

    /// How far up a row's folders are read, at most.
    package static let limit = 64

    /// `stat`, following a link: the folder the kernel walks through.
    package static func identity(_ path: String) -> DiskIdentity? {
        var info = stat()
        guard stat(path, &info) == 0 else { return nil }
        return DiskIdentity(device: Int64(info.st_dev), inode: UInt64(info.st_ino))
    }

    /// `realpath`: the folder as the kernel finds it, every link followed.
    package static func real(_ path: String) -> String? {
        guard let resolved = Darwin.realpath(path, nil) else { return nil }
        defer { free(resolved) }
        return String(cString: resolved)
    }

    /// The folders above `path`, nearest first, from its folder resolved —
    /// a link anywhere above it followed, so a row reached through one is
    /// walked where it really is: stopping before the home (the test run's
    /// or the person's, resolved too) and before `/`, by components —
    /// never a comparison with "/" (CLAUDE.md) —, at most `limit`. Nil: its
    /// folder couldn't be resolved.
    package static func read(above path: String, homes: [String] = [AppEnvironment.diskHome.path, NSHomeDirectory()]) -> [DiskAncestor]? {
        let homes = Set(homes.flatMap { [DiskReclaimCheck.standard($0), real($0) ?? DiskReclaimCheck.standard($0)] }.map(DiskReclaimCheck.components))
        guard let parent = real((DiskReclaimCheck.standard(path) as NSString).deletingLastPathComponent) else { return nil }
        var found: [DiskAncestor] = []
        var at = DiskReclaimCheck.standard(parent)
        while found.count < limit {
            let parts = DiskReclaimCheck.components(at)
            guard parts.count > 1, !homes.contains(parts) else { break }
            found.append(DiskAncestor(path: at, identity: identity(at), hasGit: DiskIdentity.read((at as NSString).appendingPathComponent(".git")) != nil))
            at = (at as NSString).deletingLastPathComponent
        }
        return found
    }
}

/// One row Move to Trash would take, as it was listed.
package struct DiskReclaimItem: Equatable, Sendable {
    package var path: String
    /// What it was at the scan, or at the question for a cache's folder:
    /// the button moves only the same thing.
    package var identity: DiskIdentity?
    /// The row wasn't all read (a bound, a folder macOS refused).
    package var unreadWhole = false
    /// Its class at the scan, inside a checkout the census classed (6.4);
    /// nil: not classed.
    package var diskClass: DiskClass?
    /// A rule named this folder itself — not a folder inside one it named.
    package var ruled = false
    /// How it comes back, as its rule says ("cargo build").
    package var comesBack: String?
    /// Its Size at the scan; nil: not known.
    package var size: Int64?
    /// When the scan that listed it read it: past `DiskReclaimCheck.stale`
    /// at the press, it is skipped — Measure Again (6.8, check 6).
    package var scanned: Date?

    package init(
        path: String, identity: DiskIdentity? = nil, unreadWhole: Bool = false, diskClass: DiskClass? = nil, ruled: Bool = false, comesBack: String? = nil,
        size: Int64? = nil, scanned: Date? = nil
    ) {
        self.scanned = scanned
        self.path = path
        self.identity = identity
        self.unreadWhole = unreadWhole
        self.diskClass = diskClass
        self.ruled = ruled
        self.comesBack = comesBack
        self.size = size
    }

    package var name: String { (path as NSString).lastPathComponent }
}

/// What is going on in and around a folder, read at the question and again
/// at the press (design 6.8, checks 3–5): what runs in it or holds a file
/// open in it, what container mounts it, a terraform write in its checkout.
package struct DiskLiveFacts: Equatable, Sendable {
    /// The processes, "name (pid N)"; nil: they couldn't be read in time.
    package var processes: [String]?
    /// The containers that bind-mount it, or a folder holding it.
    package var mountedBy: [String] = []
    /// Why what mounts it isn't known (Docker connecting, off in Settings
    /// with an engine there): refused, never "nothing mounts it".
    package var mountsUnknown: String?
    /// A terraform write running in its checkout, said.
    package var terraformWrite: String?
    /// The repositories inside it (a `.git` below its top), at most a few;
    /// nil: not looked through whole — the bound came first.
    package var repositories: [String]? = []

    package init(
        processes: [String]?, mountedBy: [String] = [], mountsUnknown: String? = nil, terraformWrite: String? = nil, repositories: [String]? = []
    ) {
        self.processes = processes
        self.mountedBy = mountedBy
        self.mountsUnknown = mountsUnknown
        self.terraformWrite = terraformWrite
        self.repositories = repositories
    }

    /// Nothing runs, mounts or writes there.
    package static let quiet = DiskLiveFacts(processes: [])
}

/// Where a Move to Trash comes from: what decides what it may take (D-8).
package struct DiskReclaimContext: Equatable, Sendable {
    package enum Source: Equatable, Sendable {
        /// A row of a Folders (Big Files) scan of `root`: Not recognised —
        /// behind the never-list, its name typed from 1 GB.
        case folders(root: String, rootDevice: Int64?, partial: Bool)
        /// A cache catalogue's Trash row: recognised by the catalogue.
        case catalog
    }

    package var home: String
    /// Every checkout Overterm knows: the window's tabs' and their
    /// repositories' worktrees.
    package var checkouts: [String]
    package var source: Source
    /// Each checkout's identity and its folders' above it, nearest first
    /// (`resolved()`): a row is matched to a checkout by what the kernel
    /// says the folder is, whatever its spelling — a link, a case typed
    /// otherwise on a case-insensitive volume. Empty: by path alone.
    package var chains: [String: [DiskIdentity]] = [:]

    package init(home: String, checkouts: [String], source: Source, chains: [String: [DiskIdentity]] = [:]) {
        self.home = home
        self.checkouts = checkouts
        self.source = source
        self.chains = chains
    }

    /// With every checkout's chain read now: a few `stat`s each, bounded.
    package func resolved() -> DiskReclaimContext {
        var copy = self
        for checkout in checkouts where copy.chains[checkout] == nil {
            guard let own = DiskAncestor.identity(checkout) else { continue }
            copy.chains[checkout] = [own] + (DiskAncestor.read(above: checkout, homes: []) ?? []).compactMap(\.identity)
        }
        return copy
    }
}

/// Whether a container's bind mount reaches a folder (6.8, check 4): by
/// what the kernel says each folder is — the source resolved, then the
/// identities of each and of the folders above —, so a link's spelling or
/// another case doesn't hide it. A source or folder that can't be resolved
/// counts as reaching it: refused, never "nothing mounts it".
package enum DiskMountMatch {
    package static func reaches(source given: String, folder: String) -> Bool {
        let source = given.hasPrefix("/host_mnt/") ? String(given.dropFirst("/host_mnt".count)) : given
        guard let sourceChain = chain(source), let folderChain = chain(folder), let sourceID = sourceChain.first, let folderID = folderChain.first else {
            return true
        }
        return folderChain.contains(sourceID) || sourceChain.contains(folderID)
    }

    /// The folder's identity, then those above it, resolved; nil: not resolved.
    static func chain(_ path: String) -> [DiskIdentity]? {
        guard let real = DiskAncestor.real(path), let own = DiskAncestor.identity(real), let above = DiskAncestor.read(above: real, homes: []) else { return nil }
        let ids = above.compactMap(\.identity)
        guard ids.count == above.count else { return nil }
        return [own] + ids
    }
}

/// Where a row is (6.8): in a checkout Overterm knows, in a repository it
/// doesn't — a `.git` above it below the home —, or in neither.
package enum DiskPlace: Equatable, Sendable {
    case checkout(String)
    case unknownRepository(String)
    case outside
}

/// Whether Move to Trash may take a row, and why not (design 6.8): the
/// never-list, then — inside a known checkout — the classes (stage 3):
/// only a folder a rule names Build output or Dependencies, git tracking
/// nothing in it and ignoring it; then what runs in it, mounts it or
/// writes its checkout's state (`liveRefusal`). Pure: the facts are read
/// by the caller, the policy is a table (`DiskStageThreeTests`).
package enum DiskReclaimCheck {
    /// A Not recognised row this large asks for its name typed (D-8).
    package static let typedNameFrom: Int64 = 1_000_000_000

    /// The names that are a person's or a tool's state: never offered.
    package static let stateNames: Set<String> = [
        ".ssh", ".gnupg", ".kube", ".aws", ".config", ".claude", ".codex", ".docker", ".terraform", ".git", "Keychains", ".azure", ".gcloud",
    ]

    /// Why `item` is not offered; nil: it may be asked about.
    package static func refusal(_ item: DiskReclaimItem, facts: DiskPathFacts, context: DiskReclaimContext) -> String? {
        let path = standard(item.path)
        let home = standard(context.home)
        let name = (path as NSString).lastPathComponent
        let parts = components(path)
        if parts.count <= 1 { return "The disk's root is never moved to the Trash." }
        if path == home { return "Your home folder is never moved to the Trash." }
        if parts.count == 3, parts[1] == "Volumes" { return "“\(name)” is a volume: eject it in Finder, never the Trash." }
        if isInside(path, home), components(path).count == components(home).count + 1 {
            return "“\(name)” is one of your home folder's own: a scan can open it, not take it whole."
        }
        for given in context.checkouts {
            let checkout = standard(given)
            let chain = context.chains[given] ?? []
            if checkout == path || (facts.identity != nil && chain.first == facts.identity) {
                return "“\(name)” is a checkout Overterm knows: Remove Worktree… is the way to remove one."
            }
            if isInside(checkout, path) || (facts.identity.map { chain.dropFirst().contains($0) } ?? false) {
                return "“\(name)” holds the checkout “\((checkout as NSString).lastPathComponent)”: Remove Worktree… is the way to remove one."
            }
        }
        if DiskHeldFolder.isGit(name) { return "“.git” is a repository's history: it is never moved to the Trash." }
        if facts.hasGit {
            return "“\(name)” is a git repository — its history and any uncommitted work would go with it. Overterm never moves one to the Trash; Finder can, if you mean to."
        }
        if let why = stateRefusal(name: name, parent: ((path as NSString).deletingLastPathComponent as NSString).lastPathComponent) { return why }
        if facts.identity == nil { return "“\(name)” isn't there any more: Scan Again." }
        if facts.isSymlink { return "“\(name)” is a link: what it points at is not here." }
        if facts.isMountPoint { return "“\(name)” is another volume mounted here: eject it in Finder, never the Trash." }
        if facts.isPackage { return "macOS shows “\(name)” as one item (a package): Reveal in Finder to decide about it there." }
        if facts.parentUnresolved { return "Where “\(name)” really is couldn't be read: Scan Again." }
        switch context.source {
        case .catalog:
            // A cache inside a checkout or a repository (a plugin cache set
            // there): the checkout's rules, not the catalogue's.
            switch place(of: path, facts: facts, in: context) {
            case .checkout(let checkout):
                return "“\(name)” is inside the checkout “\((checkout as NSString).lastPathComponent)”: scan the checkout to see it by rule."
            case .unknownRepository(let repository): return unknownRepository(name, repository)
            case .outside: return nil
            }
        case .folders(let root, let rootDevice, let partial):
            let root = standard(root)
            guard isInside(path, root), path != root else { return "Only what the scan listed is offered." }
            if let rootDevice, let device = facts.identity?.device, device != rootDevice { return "“\(name)” is on another volume than the scan's folder." }
            if partial { return "The scan stopped at its bound: Scan Again before moving anything." }
            if item.unreadWhole { return "Not all of “\(name)” was read: what it holds isn't known." }
            switch place(of: path, facts: facts, in: context) {
            case .checkout(let checkout): return classRefusal(item, facts: facts, checkout: checkout)
            case .unknownRepository(let repository): return unknownRepository(name, repository)
            case .outside: return nil
            }
        }
    }

    /// The sentence for a row inside a repository Overterm doesn't know.
    package static func unknownRepository(_ name: String, _ repository: String) -> String {
        "“\(name)” is inside “\((repository as NSString).lastPathComponent)”, a git repository Overterm doesn't know: open it in a tab and scan it from Checkouts — then its build output and dependencies go by rule."
    }

    /// Where `path` is (6.8): the innermost of a known checkout — by path,
    /// or by identity through the context's chains — and a repository with
    /// a `.git` of its own, read from `facts.ancestors`; without them, by
    /// path alone.
    package static func place(of path: String, facts: DiskPathFacts, in context: DiskReclaimContext) -> DiskPlace {
        guard let ancestors = facts.ancestors else { return checkout(of: path, in: context).map { .checkout($0) } ?? .outside }
        let standardCheckouts = context.checkouts.map { (given: $0, path: standard($0), identity: context.chains[$0]?.first) }
        for ancestor in ancestors {
            if let known = standardCheckouts.first(where: { $0.path == standard(ancestor.path) || ($0.identity != nil && $0.identity == ancestor.identity) }) {
                return .checkout(known.path)
            }
            if ancestor.hasGit { return .unknownRepository(ancestor.path) }
        }
        // Above the home or past the bound: the path's own answer.
        return checkout(of: path, in: context).map { .checkout($0) } ?? .outside
    }

    /// The checkout a row is in, known or not (an unknown repository's top).
    package static func checkout(of path: String, facts: DiskPathFacts, in context: DiskReclaimContext) -> String? {
        switch place(of: path, facts: facts, in: context) {
        case .checkout(let checkout), .unknownRepository(let checkout): return checkout
        case .outside: return nil
        }
    }

    /// The known checkout `path` is inside — the innermost —, never itself.
    package static func checkout(of path: String, in context: DiskReclaimContext) -> String? {
        let path = standard(path)
        return context.checkouts.map(standard).filter { isInside(path, $0) && path != $0 }.max { components($0).count < components($1).count }
    }

    /// Inside a checkout (6.8, check 2): only the folder a rule names Build
    /// output or Dependencies — the class read at the scan; the press reads
    /// it again (`DiskClassify.classNow`).
    package static func classRefusal(_ item: DiskReclaimItem, facts: DiskPathFacts, checkout: String) -> String? {
        let name = item.name
        let inCheckout = "the checkout “\((checkout as NSString).lastPathComponent)”"
        guard facts.isDirectory else {
            return "“\(name)” is a file in \(inCheckout): only a folder a rule recognises as build output or dependencies goes to the Trash here."
        }
        switch item.diskClass {
        case .build?, .dependencies?:
            guard item.ruled else {
                return "“\(name)” is part of a folder a rule recognises: move that whole folder, or nothing — a part of it is not offered."
            }
            return nil
        case .source?:
            return "Git tracks files in “\(name)”: it is source, never moved to the Trash here."
        case .state?:
            return "“\(name)” keeps state — data kept nowhere else: never moved to the Trash."
        case .cache?:
            return "“\(name)” is a tool's cache inside \(inCheckout): the tool clears it as it needs — Reveal in Finder."
        case .notRecognised?:
            return "No rule recognises “\(name)” as build output or dependencies — a rule needs its marker beside it and git ignoring it: Reveal in Finder."
        case nil:
            return "“\(name)” in \(inCheckout) isn't classed — scan the checkout itself (↩ on its row in Checkouts), or Measure Again if git wasn't read."
        }
    }

    /// Checks 3–5 of 6.8: nothing runs in it or holds a file open there, no
    /// container mounts it, no terraform write runs in its checkout; what
    /// couldn't be read in time refuses too — never taken for "nothing".
    package static func liveRefusal(_ item: DiskReclaimItem, live: DiskLiveFacts?) -> String? {
        let name = item.name
        guard let live, let processes = live.processes else {
            return "What runs in “\(name)” couldn't be read in time: try again."
        }
        if !processes.isEmpty {
            let named = processes.prefix(3).joined(separator: ", ") + (processes.count > 3 ? ", …" : "")
            return "“\(name)” is not offered: \(processes.count == 1 ? "1 process runs" : "\(processes.count) processes run") in it — \(named). Show in Activity."
        }
        if !live.mountedBy.isEmpty {
            return "A container mounts “\(name)”: \(live.mountedBy.prefix(3).joined(separator: ", ")) — stop it on the Docker page first."
        }
        if let unknown = live.mountsUnknown { return "What mounts “\(name)” isn't known — \(unknown)." }
        if let write = live.terraformWrite { return "A terraform write runs in its checkout (\(write)): wait for it to end." }
        guard let repositories = live.repositories else {
            return "“\(name)” holds too much to look through for a repository inside it: Finder can move it, if you mean to."
        }
        if let first = repositories.first {
            return "“\(name)” holds a git repository — \(first)\(repositories.count > 1 ? " and \(repositories.count - 1) more" : "") — its history and any unpushed work would go with it."
        }
        return nil
    }

    /// The state names, `.env*`, `*.tfstate`, a keychain, a database file,
    /// and a Library folder's own folders.
    package static func stateRefusal(name: String, parent: String) -> String? {
        let lower = name.lowercased()
        if stateNames.contains(where: { $0.lowercased() == lower }) || lower.hasPrefix(".env") || lower.hasSuffix(".tfstate") || lower.hasSuffix(".tfstate.backup") || lower.contains(".sqlite")
            || lower.hasSuffix(".keychain") || lower.hasSuffix(".keychain-db") || lower.hasSuffix(".photoslibrary") || lower.hasSuffix(".db")
        {
            return "“\(name)” keeps state — credentials, history or data kept nowhere else: never moved to the Trash here."
        }
        if parent == "Library" { return "“\(name)” is one of a Library folder's own: apps keep their state there." }
        return nil
    }

    /// A scan older than this is read again before anything goes (6.8, 6).
    package static let stale: TimeInterval = 600

    /// More folders than this at once ask "N folders" typed (6.8).
    package static let typedCountFrom = 10

    /// What is typed before a batch goes (6.8, rule 8's shape), nil: none —
    /// a Not recognised folder of 1 GB or more (D-8, its name); more than
    /// ten folders ("N folders"); Dependencies in a checkout with a tab
    /// open, or anything in a checkout with a production Terraform root or
    /// Kubernetes binding (the checkout's name). Several rows that ask one:
    /// "N folders".
    package static func typedName(
        _ items: [DiskReclaimItem], context: DiskReclaimContext, tabsOpen: Set<String> = [], production: Set<String> = []
    ) -> String? {
        if items.count > typedCountFrom { return "\(items.count) folders" }
        var asks: [String] = []
        let tabsOpen = Set(tabsOpen.map(standard))
        let production = Set(production.map(standard))
        for item in items {
            let checkout = checkout(of: item.path, in: context)
            if case .folders = context.source, checkout == nil, (item.size ?? typedNameFrom) >= typedNameFrom { asks.append(item.name) }
            guard let checkout else { continue }
            let name = (checkout as NSString).lastPathComponent
            if item.diskClass == .dependencies, tabsOpen.contains(checkout) { asks.append(name) }
            if production.contains(checkout) { asks.append(name) }
        }
        guard let first = asks.first else { return nil }
        return items.count == 1 ? first : "\(items.count) folders"
    }

    /// A row's name typed before it goes (D-8): a Folders row of 1 GB or more.
    package static func typedName(for item: DiskReclaimItem, size: Int64?, context: DiskReclaimContext) -> String? {
        var item = item
        item.size = size
        return typedName([item], context: context)
    }

    /// What the question says a Not recognised row is.
    package static let notRecognised = "Overterm does not know what this is. Nothing here says it can be made again."

    package static func standard(_ path: String) -> String {
        let standard = (path as NSString).standardizingPath
        return standard.count > 1 && standard.hasSuffix("/") ? String(standard.dropLast()) : standard
    }

    package static func components(_ path: String) -> [String] { (path as NSString).pathComponents }

    /// `path` is `root` or under it, by components.
    package static func isInside(_ path: String, _ root: String) -> Bool {
        let mine = components(path)
        let theirs = components(root)
        return mine.count >= theirs.count && Array(mine.prefix(theirs.count)) == theirs
    }
}

/// The isolated runs' gate (design 6.8): in a scenario, a layout dump or
/// a unit test (`AppEnvironment.guardsDisk`), Move to Trash takes only
/// what is under the run's own folders, and into a Trash of its own.
/// Checked by `DiskReclaim.run` with the gate it is handed, and again by
/// `DiskReclaim.moveToTrash` with the standard one — so neither a gate
/// handed in nor a new caller widens what a test can move.
package struct DiskGate: Equatable, Sendable {
    package var guards: Bool
    package var roots: [String]

    package init(guards: Bool, roots: [String]) {
        self.guards = guards
        self.roots = roots
    }

    package static var standard: DiskGate {
        DiskGate(guards: AppEnvironment.guardsDisk, roots: [AppEnvironment.diskHome.path, AppEnvironment.supportDirectory.path])
    }

    package func refusal(_ path: String) -> String? {
        guard guards else { return nil }
        let real = Self.real(path)
        guard roots.contains(where: { root in DiskReclaimCheck.isInside(real, Self.real(root)) && real != Self.real(root) }) else {
            return "A test run moves only what is in its own folders."
        }
        return nil
    }

    /// Its folder's real path, the last name as it is: a link is itself.
    private static func real(_ path: String) -> String {
        let standard = DiskReclaimCheck.standard(path)
        let parent = URL(fileURLWithPath: (standard as NSString).deletingLastPathComponent, isDirectory: true).resolvingSymlinksInPath().path
        return DiskReclaimCheck.standard((parent as NSString).appendingPathComponent((standard as NSString).lastPathComponent))
    }
}

/// Move to Trash's one path (design 6.8): every row read again, the
/// never-list asked again — inside a checkout its class read again now
/// (`DiskClassify.classNow`: its rule, git's tracked and ignored) and what
/// runs in it, mounts it or writes there (`live`, read at the press) —,
/// its identity compared with what was listed, the gate, then
/// `FileManager.trashItem` — and nothing else: no `removeItem`, no `rm`,
/// no shell. A failure is said for its row and nothing falls back to a
/// delete. Blocking: called on a GCD queue, one row at a time.
package enum DiskReclaim {
    package struct Outcome: Equatable, Sendable {
        package var moved: [String] = []
        /// Each row left, and why.
        package var skipped: [Skipped] = []
        /// Something else went to the Trash than the row checked — a folder
        /// above it swapped while it moved —, put back (or said where); the
        /// batch stopped there.
        package var changedWhileMoving = false

        package init(moved: [String] = [], skipped: [Skipped] = [], changedWhileMoving: Bool = false) {
            self.moved = moved
            self.skipped = skipped
            self.changedWhileMoving = changedWhileMoving
        }
    }

    package struct Skipped: Equatable, Sendable {
        package var path: String
        package var why: String
    }

    /// How long what the press read of what runs is good for: a row the
    /// batch reaches later is skipped — Move to Trash again (6.8, at the
    /// press).
    package static let liveWindow: TimeInterval = 15

    /// `live`: by path, what was read of each row just before the press
    /// (6.8, checks 3–5), at `liveRead` — a row without it, or reached more
    /// than `liveWindow` after it, is skipped. Every row's scan age, its
    /// never-list, its place and class (from disk and git), a repository
    /// inside it, its identity and the gate are read again here, one row
    /// at a time, just before it moves.
    package static func run(
        _ items: [DiskReclaimItem], context: DiskReclaimContext, gate: DiskGate = .standard, git: DiskClassify.Git = .live, live: [String: DiskLiveFacts],
        liveRead: Date = Date(), now: @Sendable () -> Date = { Date() }
    ) -> Outcome {
        var outcome = Outcome()
        let context = context.resolved()
        for item in items {
            let facts = DiskPathFacts.read(item.path)
            // Where its folder really is now, read with the facts: the move
            // goes only there (`moveToTrash`).
            let parent = DiskHeldFolder.resolvedParent(of: item.path)
            if let why = recheck(item, facts: facts, context: context, git: git, live: live, now: now()) {
                outcome.skipped.append(Skipped(path: item.path, why: why))
                continue
            }
            if let listed = item.identity, listed != facts.identity {
                outcome.skipped.append(Skipped(path: item.path, why: "It changed since it was listed — something else is at that path now: Scan Again."))
                continue
            }
            if let why = gate.refusal(item.path) {
                outcome.skipped.append(Skipped(path: item.path, why: why))
                continue
            }
            // What runs there was read before the checks above: still now?
            if now().timeIntervalSince(liveRead) > liveWindow {
                outcome.skipped.append(Skipped(path: item.path, why: "What runs in it was read too long ago for this one: Move to Trash again."))
                continue
            }
            guard let identity = facts.identity, let parent else {
                outcome.skipped.append(Skipped(path: item.path, why: "It couldn't be read just before the move: Scan Again."))
                continue
            }
            do {
                beforeMove?(item.path)
                try moveToTrash(item.path, identity: identity, parent: parent)
                outcome.moved.append(item.path)
            } catch let changed as ChangedWhileMoving {
                outcome.skipped.append(Skipped(path: item.path, why: changed.why))
                outcome.changedWhileMoving = true
                for rest in items.drop(while: { $0.path != item.path }).dropFirst() {
                    outcome.skipped.append(Skipped(path: rest.path, why: "Not moved: the batch stopped when a folder changed while it moved."))
                }
                break
            } catch {
                outcome.skipped.append(Skipped(path: item.path, why: error.localizedDescription))
            }
        }
        return outcome
    }

    /// The checks read again for one row at the press; nil: it may go.
    package static func recheck(
        _ item: DiskReclaimItem, facts: DiskPathFacts, context: DiskReclaimContext, git: DiskClassify.Git, live: [String: DiskLiveFacts], now: Date = Date()
    ) -> String? {
        if let scanned = item.scanned, now.timeIntervalSince(scanned) > DiskReclaimCheck.stale {
            return "The scan that listed it is older than 10 minutes: Measure Again."
        }
        if let why = DiskReclaimCheck.refusal(item, facts: facts, context: context) { return why }
        // What runs, mounts or writes there, read just before — every row.
        if let why = DiskReclaimCheck.liveRefusal(item, live: live[item.path]) { return why }
        // A repository inside it, looked through now — a Folders row's; a
        // catalogue's cache holds the tool's own clones (SwiftPM's).
        if facts.isDirectory, case .folders = context.source {
            let inside = DiskClassify.repositoriesInside(item.path)
            if let why = DiskReclaimCheck.liveRefusal(item, live: DiskLiveFacts(processes: [], repositories: inside.complete ? inside.found : nil)) {
                return why
            }
        }
        guard case .folders = context.source, case .checkout(let checkout) = DiskReclaimCheck.place(of: item.path, facts: facts, in: context) else {
            return nil
        }
        let now = DiskClassify.classNow(item.path, checkout: checkout, git: git)
        if let why = now.why { return why }
        var read = item
        read.diskClass = now.diskClass
        read.ruled = true
        if let why = DiskReclaimCheck.classRefusal(read, facts: facts, checkout: checkout) { return "Read again now: " + why }
        if now.diskClass != item.diskClass { return "Its class changed since the scan: Measure Again." }
        return nil
    }

    package struct Refused: LocalizedError {
        package var why: String
        package var errorDescription: String? { why }
    }

    /// The tests' seam: called after every check, just before the move —
    /// where a test swaps a folder above the row for a link.
    nonisolated(unsafe) package static var beforeMove: (@Sendable (String) -> Void)?
    /// The tests' second seam: after the held folder's checks, just before
    /// the Trash is asked to move the path.
    nonisolated(unsafe) package static var beforeTrash: (@Sendable (String) -> Void)?

    /// What went to the Trash wasn't the row checked; `why` says what was
    /// put back, or where both are if it couldn't be.
    package struct ChangedWhileMoving: LocalizedError {
        package var why: String
        package var errorDescription: String? { why }
    }

    /// The one call that moves anything: the standard gate asked again;
    /// then the row's folder `parent` (its real path, read with the checks)
    /// opened component by component with `O_NOFOLLOW` — a folder above it
    /// swapped for a link since refuses —, the kernel's path for that
    /// descriptor compared with it, the row under it compared with
    /// `identity` without following; then the Trash, by that path — a
    /// guarded run's own folder in an isolated run —, and what landed
    /// compared with `identity` again: another folder is put back
    /// (`ChangedWhileMoving`).
    package static func moveToTrash(_ path: String, identity: DiskIdentity, parent: String) throws {
        if let why = DiskGate.standard.refusal(path) { throw Refused(why: why) }
        let name = (path as NSString).lastPathComponent
        guard !name.isEmpty, name != ".", name != ".." else { throw Refused(why: "“\(path)” is never moved.") }
        let held = try DiskHeldFolder.open(parent)
        defer { close(held) }
        var info = stat()
        guard fstatat(held, name, &info, AT_SYMLINK_NOFOLLOW) == 0, Int64(info.st_dev) == identity.device, UInt64(info.st_ino) == identity.inode else {
            throw Refused(why: "It changed since it was checked — something else is at that path now: Scan Again.")
        }
        let target = parent + "/" + name
        if let why = DiskGate.standard.refusal(target) { throw Refused(why: why) }
        beforeTrash?(target)
        // The Trash resolves the path again (Finder's Put Back needs its
        // move): what landed is compared with what was checked, and put
        // back if it isn't the same.
        let landed = try trash(URL(fileURLWithPath: target))
        var now = stat()
        if lstat(landed.path, &now) == 0, Int64(now.st_dev) == identity.device, UInt64(now.st_ino) == identity.inode { return }
        let back = renamex_np(landed.path, target, UInt32(RENAME_EXCL)) == 0
        if back {
            throw ChangedWhileMoving(
                why: "It changed while it moved — a folder above it was swapped — and what went to the Trash was put back. Nothing else is moved this time.")
        }
        throw ChangedWhileMoving(
            why:
                "It changed while it moved — a folder above it was swapped. What went to the Trash couldn't be put back (\(String(cString: strerror(errno)))): it is at “\(landed.path)”; it came from “\(target)”. Drag it back from the Trash if it is yours."
        )
    }

    /// The Trash's move of `url`, and where it landed: the system's, or a
    /// guarded run's own folder — by path too, as the system's is, so the
    /// tests see the same window.
    private static func trash(_ url: URL) throws -> URL {
        guard AppEnvironment.guardsDisk else {
            var landed: NSURL?
            try FileManager.default.trashItem(at: url, resultingItemURL: &landed)
            guard let landed = landed as URL? else { throw Refused(why: "The Trash didn't say where it went.") }
            return landed
        }
        let trash = AppEnvironment.diskTrashDirectory
        try FileManager.default.createDirectory(at: trash, withIntermediateDirectories: true)
        let name = url.lastPathComponent
        var landing = trash.appendingPathComponent(name)
        var count = 1
        while FileManager.default.fileExists(atPath: landing.path) {
            count += 1
            landing = trash.appendingPathComponent("\(name) \(count)")
        }
        guard rename(url.path, landing.path) == 0 else { throw Refused(why: String(cString: strerror(errno))) }
        return landing
    }
}

/// Where a row's folder is, read without following a link: the moves'
/// and the delete's guard against a folder above a row swapped for a link
/// between the checks and the move.
package enum DiskHeldFolder {
    /// `.git` in any case: on a case-insensitive volume `.GIT` is git's own.
    package static func isGit(_ name: String) -> Bool { name.lowercased() == ".git" }

    /// The real path of `path`'s folder now (nil: unreadable).
    package static func resolvedParent(of path: String) -> String? {
        let parent = (path as NSString).deletingLastPathComponent
        guard let real = realpath(parent, nil) else { return nil }
        defer { free(real) }
        return String(cString: real)
    }

    /// `folder` (a real path) opened from `/`, each component with
    /// `O_NOFOLLOW` — a link anywhere on the way refuses —, and the
    /// kernel's own path for the descriptor equal to it. The caller closes it.
    package static func open(_ folder: String) throws -> Int32 {
        let parts = (folder as NSString).pathComponents
        guard parts.first == "/", parts.count >= 2, parts.count <= 256, !parts.contains(".."), !parts.contains(".") else {
            throw DiskReclaim.Refused(why: "Its folder “\(folder)” isn't a plain path: never moved.")
        }
        // Search only: an execute-only folder (0711) on the way opens too.
        var fd = Darwin.open("/", O_SEARCH | O_CLOEXEC)
        guard fd >= 0 else { throw DiskReclaim.Refused(why: "/ couldn't be opened.") }
        for part in parts.dropFirst() {
            let next = openat(fd, part, O_SEARCH | O_NOFOLLOW | O_CLOEXEC)
            close(fd)
            guard next >= 0 else {
                throw DiskReclaim.Refused(why: "A folder above it changed — “\(part)” is a link now, or gone: Scan Again. Nothing was moved.")
            }
            fd = next
        }
        var buffer = [CChar](repeating: 0, count: Int(MAXPATHLEN))
        guard fcntl(fd, F_GETPATH, &buffer) == 0, String(cString: buffer) == folder else {
            close(fd)
            throw DiskReclaim.Refused(why: "Its folder isn't where it was checked: Scan Again. Nothing was moved.")
        }
        return fd
    }
}
