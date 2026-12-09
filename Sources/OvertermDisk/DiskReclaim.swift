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
        return facts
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

    package init(
        path: String, identity: DiskIdentity? = nil, unreadWhole: Bool = false, diskClass: DiskClass? = nil, ruled: Bool = false, comesBack: String? = nil,
        size: Int64? = nil
    ) {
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
    /// A terraform write running in its checkout, said.
    package var terraformWrite: String?

    package init(processes: [String]?, mountedBy: [String] = [], terraformWrite: String? = nil) {
        self.processes = processes
        self.mountedBy = mountedBy
        self.terraformWrite = terraformWrite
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

    package init(home: String, checkouts: [String], source: Source) {
        self.home = home
        self.checkouts = checkouts
        self.source = source
    }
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
        for checkout in context.checkouts.map(standard) {
            if checkout == path { return "“\(name)” is a checkout Overterm knows: Remove Worktree… is the way to remove one." }
            if isInside(checkout, path) {
                return "“\(name)” holds the checkout “\((checkout as NSString).lastPathComponent)”: Remove Worktree… is the way to remove one."
            }
        }
        if name == ".git" { return "“.git” is a repository's history: it is never moved to the Trash." }
        if facts.hasGit {
            return "“\(name)” is a git repository — its history and any uncommitted work would go with it. Overterm never moves one to the Trash; Finder can, if you mean to."
        }
        if let why = stateRefusal(name: name, parent: ((path as NSString).deletingLastPathComponent as NSString).lastPathComponent) { return why }
        if facts.identity == nil { return "“\(name)” isn't there any more: Scan Again." }
        if facts.isSymlink { return "“\(name)” is a link: what it points at is not here." }
        if facts.isMountPoint { return "“\(name)” is another volume mounted here: eject it in Finder, never the Trash." }
        if facts.isPackage { return "macOS shows “\(name)” as one item (a package): Reveal in Finder to decide about it there." }
        switch context.source {
        case .catalog:
            return nil
        case .folders(let root, let rootDevice, let partial):
            let root = standard(root)
            guard isInside(path, root), path != root else { return "Only what the scan listed is offered." }
            if let rootDevice, let device = facts.identity?.device, device != rootDevice { return "“\(name)” is on another volume than the scan's folder." }
            if partial { return "The scan stopped at its bound: Scan Again before moving anything." }
            if item.unreadWhole { return "Not all of “\(name)” was read: what it holds isn't known." }
            if let checkout = checkout(of: path, in: context) { return classRefusal(item, facts: facts, checkout: checkout) }
            return nil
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
            return "“\(name)” in \(inCheckout) isn't classed — git wasn't read, or it is too small to list: Measure Again."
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
        if let write = live.terraformWrite { return "A terraform write runs in its checkout (\(write)): wait for it to end." }
        return nil
    }

    /// The state names, `.env*`, `*.tfstate`, a keychain, a database file,
    /// and a Library folder's own folders.
    package static func stateRefusal(name: String, parent: String) -> String? {
        let lower = name.lowercased()
        if stateNames.contains(name) || lower.hasPrefix(".env") || lower.hasSuffix(".tfstate") || lower.hasSuffix(".tfstate.backup") || lower.contains(".sqlite")
            || lower.hasSuffix(".keychain") || lower.hasSuffix(".keychain-db") || lower.hasSuffix(".photoslibrary") || lower.hasSuffix(".db")
        {
            return "“\(name)” keeps state — credentials, history or data kept nowhere else: never moved to the Trash here."
        }
        if parent == "Library" { return "“\(name)” is one of a Library folder's own: apps keep their state there." }
        return nil
    }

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
    }

    package struct Skipped: Equatable, Sendable {
        package var path: String
        package var why: String
    }

    /// `live`: by path, what the press read of each row (6.8, checks 3–5) —
    /// a row inside a checkout without it is skipped; for any other row it
    /// is asked where given.
    package static func run(
        _ items: [DiskReclaimItem], context: DiskReclaimContext, gate: DiskGate = .standard, git: DiskClassify.Git = .live, live: [String: DiskLiveFacts] = [:]
    ) -> Outcome {
        var outcome = Outcome()
        for item in items {
            let facts = DiskPathFacts.read(item.path)
            if let why = recheck(item, facts: facts, context: context, git: git, live: live) {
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
            do {
                try moveToTrash(item.path)
                outcome.moved.append(item.path)
            } catch {
                outcome.skipped.append(Skipped(path: item.path, why: error.localizedDescription))
            }
        }
        return outcome
    }

    /// The checks read again for one row at the press; nil: it may go.
    package static func recheck(
        _ item: DiskReclaimItem, facts: DiskPathFacts, context: DiskReclaimContext, git: DiskClassify.Git, live: [String: DiskLiveFacts]
    ) -> String? {
        if let why = DiskReclaimCheck.refusal(item, facts: facts, context: context) { return why }
        guard case .folders = context.source, let checkout = DiskReclaimCheck.checkout(of: item.path, in: context) else {
            return live[item.path].flatMap { DiskReclaimCheck.liveRefusal(item, live: $0) }
        }
        let now = DiskClassify.classNow(item.path, checkout: checkout, git: git)
        if let why = now.why { return why }
        var read = item
        read.diskClass = now.diskClass
        read.ruled = true
        if let why = DiskReclaimCheck.classRefusal(read, facts: facts, checkout: checkout) { return "Read again now: " + why }
        if now.diskClass != item.diskClass { return "Its class changed since the scan: Measure Again." }
        return DiskReclaimCheck.liveRefusal(item, live: live[item.path])
    }

    package struct Refused: LocalizedError {
        package var why: String
        package var errorDescription: String? { why }
    }

    /// The one call that moves anything: the standard gate asked again,
    /// then the Trash — a guarded run's own folder in an isolated run.
    package static func moveToTrash(_ path: String) throws {
        if let why = DiskGate.standard.refusal(path) { throw Refused(why: why) }
        let url = URL(fileURLWithPath: path)
        guard AppEnvironment.guardsDisk else {
            try FileManager.default.trashItem(at: url, resultingItemURL: nil)
            return
        }
        let trash = AppEnvironment.diskTrashDirectory
        try FileManager.default.createDirectory(at: trash, withIntermediateDirectories: true)
        var target = trash.appendingPathComponent(url.lastPathComponent)
        var count = 1
        while FileManager.default.fileExists(atPath: target.path) {
            count += 1
            target = trash.appendingPathComponent("\(url.lastPathComponent) \(count)")
        }
        try FileManager.default.moveItem(at: url, to: target)
    }
}
