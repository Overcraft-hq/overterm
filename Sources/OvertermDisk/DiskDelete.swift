import Foundation

/// A permanent delete (docs/design/disk/analysis.md, stage 6; D-10's
/// alternative, for when the disk is too full to wait for the Trash): only
/// a folder Move to Trash would take that a rule names **Build output**
/// inside a checkout Overterm knows — never Dependencies (they come back
/// only with the network), never anything else. Pure: the policy over what
/// `DiskReclaimCheck` already decided, tested as a table.
package enum DiskDeleteCheck {
    /// Why `item` is not deleted permanently; nil: it may be asked about —
    /// the never-list and the class first (`DiskReclaimCheck.refusal`),
    /// then only a ruled Build output folder inside a known checkout, read
    /// whole, with what it was at the scan known.
    package static func refusal(_ item: DiskReclaimItem, facts: DiskPathFacts, context: DiskReclaimContext) -> String? {
        if let why = DiskReclaimCheck.refusal(item, facts: facts, context: context) { return why }
        let name = item.name
        guard case .folders = context.source, case .checkout = DiskReclaimCheck.place(of: item.path, facts: facts, in: context) else {
            return "Only build output inside a checkout Overterm knows is deleted permanently: “\(name)” goes to the Trash, or nowhere."
        }
        guard facts.isDirectory, !facts.isSymlink else { return "Only a folder is deleted permanently." }
        switch item.diskClass {
        case .build? where item.ruled: break
        case .dependencies?:
            return "“\(name)” is dependencies: an install brings them back only with the network — Move to Trash, never a permanent delete."
        default:
            return "Only a folder a rule recognises as build output is deleted permanently: Move to Trash is the way for “\(name)”."
        }
        if item.unreadWhole { return "Not all of “\(name)” was read: what it holds isn't known." }
        guard item.identity != nil else { return "What “\(name)” was at the scan isn't known: Measure Again." }
        return nil
    }

    /// The question's lines (rule 7's strongest): the path, what it is and
    /// what brings it back, its size and what it frees — at once, since
    /// nothing waits in a Trash —, and that nothing undoes it.
    package static func detail(_ row: DiskReviewRow, frees: Int64?, home: String) -> String {
        let how = row.item.comesBack ?? DiskClass.build.comesBack
        var size = row.item.size.map(DiskBytes.text) ?? "Its size isn't known"
        if let files = row.files { size += " in \(files.formatted(.number.locale(Locale(identifier: "en_US")))) files" }
        let freed = frees.map { "frees about \(DiskBytes.text($0)) at once" } ?? "what it frees isn't known"
        return [
            DiskBytes.tilde(row.item.path, home: home),
            "",
            "Build output — it comes back by \(how). \(size); \(freed).",
            "",
            "It is deleted permanently: it does not go to the Trash, and nothing undoes this. Only a build brings it back (\(how)).",
        ].joined(separator: "\n")
    }

    /// The button's title.
    package static let button = "Delete Permanently"
}

/// The one removal Disk makes itself: a folder emptied and removed through
/// descriptors (design stage 6). The folder is opened by name in its
/// parent with `O_NOFOLLOW` and its device and inode compared with what
/// the scan listed; every folder below is opened the same way from its
/// parent's descriptor, so a link is removed as a link and never followed,
/// a path renamed meanwhile changes nothing, and another volume mounted
/// inside stops it. It stops at the first error — nothing goes past it —
/// and says what was removed and what wasn't. Blocking: a GCD queue's
/// (`DiskQueues.remove`), never a Swift-concurrency thread.
package enum DiskDelete {
    /// Entries removed in one delete, at most: past it, it stops and says so.
    package static let entryLimit = 5_000_000
    /// Folders deep, at most: one descriptor a level is held.
    package static let depthLimit = 128

    package struct Removal: Equatable, Sendable {
        /// Files, links and folders removed, the folder itself included.
        package var removed = 0
        /// The folder is gone.
        package var complete = false
        /// Where it stopped, relative to the folder; nil: before anything.
        package var stoppedAt: String?
        /// Why it stopped; nil when complete.
        package var why: String?
    }

    /// Removes the folder at `path` — the same folder as `identity`, on
    /// its parent's volume — and everything in it, links as links. The
    /// gate is asked first, the standard one: in a test run or a scenario
    /// only the run's own folders.
    package static func remove(_ path: String, identity: DiskIdentity, entryLimit: Int = entryLimit, depthLimit: Int = depthLimit) -> Removal {
        if let why = DiskGate.standard.refusal(path) { return Removal(why: why) }
        let standard = DiskReclaimCheck.standard(path)
        let name = (standard as NSString).lastPathComponent
        let parentPath = (standard as NSString).deletingLastPathComponent
        guard DiskReclaimCheck.components(standard).count > 2, !name.isEmpty, name != ".", name != "..", name != "/" else {
            return Removal(why: "“\(standard)” is never deleted.")
        }
        return DiskWalkThread.withoutMaterialising {
            let parent = open(parentPath, O_RDONLY | O_DIRECTORY | O_CLOEXEC)
            guard parent >= 0 else { return Removal(why: "Its folder couldn't be opened: \(lastError())") }
            defer { close(parent) }
            var parentInfo = stat()
            guard fstat(parent, &parentInfo) == 0 else { return Removal(why: "Its folder couldn't be read: \(lastError())") }
            let top = openat(parent, name, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)
            guard top >= 0 else { return Removal(why: "“\(name)” couldn't be opened as a folder (a link, or gone): \(lastError())") }
            var topInfo = stat()
            guard fstat(top, &topInfo) == 0 else {
                close(top)
                return Removal(why: "“\(name)” couldn't be read: \(lastError())")
            }
            guard Int64(topInfo.st_dev) == identity.device, UInt64(topInfo.st_ino) == identity.inode else {
                close(top)
                return Removal(why: "It changed since it was listed — something else is at that path now: Scan Again.")
            }
            guard topInfo.st_dev == parentInfo.st_dev else {
                close(top)
                return Removal(why: "“\(name)” is another volume mounted here: never deleted.")
            }
            var walk = Walk(device: topInfo.st_dev, entryLimit: entryLimit, depthLimit: depthLimit)
            let emptied = walk.empty(top, relative: "", depth: 0)
            close(top)
            guard emptied else { return Removal(removed: walk.removed, stoppedAt: walk.stoppedAt, why: walk.why) }
            // The folder itself, if it is still the one opened.
            var now = stat()
            guard fstatat(parent, name, &now, AT_SYMLINK_NOFOLLOW) == 0, now.st_dev == topInfo.st_dev, now.st_ino == topInfo.st_ino else {
                return Removal(removed: walk.removed, stoppedAt: ".", why: "Something else is at “\(name)” now: it was emptied, the folder left.")
            }
            guard unlinkat(parent, name, AT_REMOVEDIR) == 0 else {
                return Removal(removed: walk.removed, stoppedAt: ".", why: "“\(name)” was emptied but not removed: \(lastError())")
            }
            return Removal(removed: walk.removed + 1, complete: true)
        }
    }

    private static func lastError() -> String { String(cString: strerror(errno)) }

    /// One removal's walk: what it removed, and where and why it stopped.
    private struct Walk {
        let device: dev_t
        let entryLimit: Int
        let depthLimit: Int
        var removed = 0
        var stoppedAt: String?
        var why: String?

        init(device: dev_t, entryLimit: Int, depthLimit: Int) {
            self.device = device
            self.entryLimit = entryLimit
            self.depthLimit = depthLimit
        }

        private mutating func stop(_ relative: String, _ why: String) -> Bool {
            stoppedAt = relative.isEmpty ? "." : relative
            self.why = why
            return false
        }

        /// Everything in the folder `fd` removed; false: stopped.
        mutating func empty(_ fd: Int32, relative: String, depth: Int) -> Bool {
            guard depth < depthLimit else { return stop(relative, "It is more than \(depthLimit) folders deep: stopped there.") }
            let names: [String]
            switch list(fd) {
            case .success(let listed): names = listed
            case .failure(let message): return stop(relative, "It couldn't be listed: \(message.text)")
            }
            // A repository inside: nothing more goes (the press looked first).
            if names.contains(where: DiskHeldFolder.isGit) {
                return stop(relative.isEmpty ? ".git" : relative + "/.git", "A git repository is inside it: stopped before it.")
            }
            for name in names {
                let at = relative.isEmpty ? name : relative + "/" + name
                guard removed < entryLimit else { return stop(at, "\(entryLimit.formatted(.number.locale(Locale(identifier: "en_US")))) items removed, the bound: stopped.") }
                var info = stat()
                guard fstatat(fd, name, &info, AT_SYMLINK_NOFOLLOW) == 0 else { return stop(at, DiskDelete.lastError()) }
                if info.st_mode & S_IFMT == S_IFDIR {
                    guard info.st_dev == device else { return stop(at, "Another volume is mounted there: never deleted.") }
                    let child = openat(fd, name, O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC)
                    guard child >= 0 else { return stop(at, DiskDelete.lastError()) }
                    var opened = stat()
                    let same = fstat(child, &opened) == 0 && opened.st_dev == info.st_dev && opened.st_ino == info.st_ino
                    guard same else {
                        close(child)
                        return stop(at, "It changed while it was being deleted: stopped.")
                    }
                    let emptied = empty(child, relative: at, depth: depth + 1)
                    close(child)
                    guard emptied else { return false }
                    guard unlinkat(fd, name, AT_REMOVEDIR) == 0 else { return stop(at, DiskDelete.lastError()) }
                } else {
                    // A file, a link (itself), a socket: unlinked, never followed.
                    guard unlinkat(fd, name, 0) == 0 else { return stop(at, DiskDelete.lastError()) }
                }
                removed += 1
            }
            return true
        }

        private struct Failure: Error {
            var text: String
        }

        /// The folder's names, `.` and `..` left out, from a descriptor of its own.
        private func list(_ fd: Int32) -> Result<[String], Failure> {
            let copy = dup(fd)
            guard copy >= 0 else { return .failure(Failure(text: DiskDelete.lastError())) }
            guard let directory = fdopendir(copy) else {
                close(copy)
                return .failure(Failure(text: DiskDelete.lastError()))
            }
            defer { closedir(directory) }
            var names: [String] = []
            errno = 0
            while let entry = readdir(directory) {
                let name = withUnsafePointer(to: entry.pointee.d_name) { pointer in
                    pointer.withMemoryRebound(to: CChar.self, capacity: Int(entry.pointee.d_namlen) + 1) { String(cString: $0) }
                }
                if name != ".", name != ".." { names.append(name) }
                errno = 0
            }
            if errno != 0 { return .failure(Failure(text: DiskDelete.lastError())) }
            return .success(names)
        }
    }
}

extension DiskReclaim {
    /// What a permanent delete did: gone, left (with why), or stopped
    /// partway (what was removed, where it stopped and why).
    package struct Deletion: Equatable, Sendable {
        package var deleted: [String] = []
        package var skipped: [Skipped] = []
        package var partial: [Partial] = []

        package init(deleted: [String] = [], skipped: [Skipped] = [], partial: [Partial] = []) {
            self.deleted = deleted
            self.skipped = skipped
            self.partial = partial
        }
    }

    package struct Partial: Equatable, Sendable {
        package var path: String
        package var removed: Int
        package var stoppedAt: String
        package var why: String
    }

    /// A permanent delete's one path: one folder, every check Move to
    /// Trash reads at the press (`recheck`: the scan's age, the never-list,
    /// what runs, mounts or writes, a repository inside, the class from
    /// disk and git), then the delete's own (`DiskDeleteCheck`: Build
    /// output only), its identity compared, the gate, `liveWindow` — then
    /// `DiskDelete.remove`, which compares the identity again on the
    /// descriptor it removes through. Blocking: on `DiskQueues.remove`.
    package static func delete(
        _ item: DiskReclaimItem, context: DiskReclaimContext, gate: DiskGate = .standard, git: DiskClassify.Git = .live, live: [String: DiskLiveFacts],
        liveRead: Date = Date(), now: @Sendable () -> Date = { Date() }
    ) -> Deletion {
        let context = context.resolved()
        let facts = DiskPathFacts.read(item.path)
        func skipped(_ why: String) -> Deletion { Deletion(skipped: [Skipped(path: item.path, why: why)]) }
        if let why = recheck(item, facts: facts, context: context, git: git, live: live, now: now()) { return skipped(why) }
        if let why = DiskDeleteCheck.refusal(item, facts: facts, context: context) { return skipped(why) }
        guard let listed = item.identity, listed == facts.identity else {
            return skipped("It changed since it was listed — something else is at that path now: Scan Again.")
        }
        if let why = gate.refusal(item.path) { return skipped(why) }
        if now().timeIntervalSince(liveRead) > liveWindow { return skipped("What runs in it was read too long ago: Delete Permanently again.") }
        let removal = DiskDelete.remove(item.path, identity: listed)
        if removal.complete { return Deletion(deleted: [item.path]) }
        guard removal.removed > 0 else { return skipped(removal.why ?? "It couldn't be deleted.") }
        return Deletion(partial: [Partial(path: item.path, removed: removal.removed, stoppedAt: removal.stoppedAt ?? ".", why: removal.why ?? "It stopped.")])
    }

    /// What a delete did, as the person reads it after.
    package static func said(_ deletion: Deletion, home: String) -> [String] {
        var lines: [String] = []
        for partial in deletion.partial {
            lines.append(
                "\(DiskBytes.tilde(partial.path, home: home)): partly deleted — \(partial.removed.formatted(.number.locale(Locale(identifier: "en_US")))) items removed, then it stopped at \(partial.stoppedAt): \(partial.why) What is left is still there; nothing past that was touched."
            )
        }
        for skipped in deletion.skipped { lines.append("\(DiskBytes.tilde(skipped.path, home: home)): not deleted — \(skipped.why)") }
        return lines
    }
}
