import Foundation

/// A checkout's scan in classes (design 6.4): the kept folders matched
/// against `DiskRules` by name and what is beside them, then git asked
/// whether a candidate holds a tracked file and whether it is ignored.
/// Blocking: called only on the census's queue (`DiskQueues.walk`), git
/// on that GCD thread through `Git.runBlocking` — never a Swift-concurrency
/// thread.
package enum DiskClassify {
    /// What a checkout's scan says once classed.
    package struct Classes: Sendable, Equatable {
        /// Folder path → class, for the folders a rule or State names.
        package var byPath: [String: DiskClass] = [:]
        /// Folders (paths) git tracks something in, as HEAD's trees say.
        package var tracked: Set<String> = []
        /// git answered: without it nothing is classed by rule.
        package var gitRead = false
        /// Folder path → how it comes back, for the folders a rule named
        /// (`DiskRule.comesBack`): what the question says.
        package var comesBack: [String: String] = [:]

        package init(byPath: [String: DiskClass] = [:], tracked: Set<String> = [], gitRead: Bool = false, comesBack: [String: String] = [:]) {
            self.byPath = byPath
            self.tracked = tracked
            self.gitRead = gitRead
            self.comesBack = comesBack
        }
    }

    /// The most candidates asked of git: past it the rest stay unclassed.
    package static let maxCandidates = 400

    /// What git says, injectable for the tests (whose folders are their own
    /// repositories anyway).
    package struct Git: Sendable {
        /// Folders (relative to the checkout) HEAD has a tree for.
        package var trees: @Sendable (_ checkout: String) -> Set<String>?
        /// Of `relative`, those holding at least one tracked file; nil: git
        /// failed or timed out — never "tracks nothing".
        package var tracksInside: @Sendable (_ checkout: String, _ relative: [String]) -> Set<String>?
        /// Of `relative`, those git ignores; nil: git failed.
        package var ignored: @Sendable (_ checkout: String, _ relative: [String]) -> Set<String>?

        package static let live = Git(
            trees: { checkout in
                guard let out = run(["ls-tree", "-r", "-d", "-z", "--name-only", "HEAD"], in: checkout, outputLimit: 16_000_000) else { return nil }
                return Set(out.split(separator: "\0").map(String.init))
            },
            tracksInside: { checkout, relative in
                var found: Set<String> = []
                for path in relative {
                    // One tracked file is enough: the output is cut at once.
                    // A failure (an error, a timeout) is no answer at all.
                    guard let out = run(["ls-files", "-z", "--"] + pathspecs(path), in: checkout, outputLimit: 4_096) else { return nil }
                    if !out.isEmpty { found.insert(path) }
                }
                return found
            },
            ignored: { checkout, relative in
                var found: Set<String> = []
                for start in stride(from: 0, to: relative.count, by: 500) {
                    let batch = Array(relative[start..<min(relative.count, start + 500)])
                    // `-z` needs `--stdin`: a line a path, never quoted.
                    guard let out = run(["-c", "core.quotePath=false", "check-ignore", "--"] + batch, in: checkout, success: [0, 1]) else { return nil }
                    for path in out.split(separator: "\n") { found.insert(String(path)) }
                }
                return found
            })

        /// `path` as git is asked for it: by its letters, not their case. The
        /// disk takes `dist` for `Dist`, and git goes on tracking the name it
        /// has — asked for the other it would name nothing, and say ignored.
        /// git folds only ASCII's case, so another letter stands for any: one
        /// folder too many is kept, never one too few.
        static func pathspecs(_ path: String) -> [String] {
            let path = path.precomposedStringWithCanonicalMapping
            guard path.utf8.contains(where: { $0 >= 0x80 }) else { return [":(literal,icase)" + path] }
            var pattern = ""
            for character in path {
                if character.utf8.count == 1 {
                    pattern += "*?[\\".contains(character) ? "\\\(character)" : String(character)
                } else {
                    // `i̇` is `İ` in small: the letter goes with its mark. An
                    // accent after a `/` makes one letter with it, and takes
                    // nothing of the path with it.
                    pattern += character.unicodeScalars.contains("/") ? "*/*" : "*"
                }
            }
            // A submodule is listed as the folder itself.
            return [":(glob,icase)" + pattern, ":(glob,icase)" + pattern + "/**"]
        }

        private static func run(_ arguments: [String], in checkout: String, success: Set<Int32> = [0], outputLimit: Int? = nil) -> String? {
            try? Overterm.Git.runBlocking(
                Overterm.Git.executable, arguments, in: URL(fileURLWithPath: checkout), success: success, timeout: 20, outputLimit: outputLimit)
        }

        package init(
            trees: @escaping @Sendable (String) -> Set<String>?, tracksInside: @escaping @Sendable (String, [String]) -> Set<String>?,
            ignored: @escaping @Sendable (String, [String]) -> Set<String>?
        ) {
            self.trees = trees
            self.tracksInside = tracksInside
            self.ignored = ignored
        }
    }

    /// The scan's folders in classes. `checkout` is the checkout's top;
    /// the scan's root is it or a folder inside it.
    package static func classify(_ result: DiskScanResult, checkout: String, git: Git = .live) -> Classes {
        var classes = Classes()
        guard let trees = git.trees(checkout) else { return classes }
        classes.gitRead = true
        let top = checkout.hasSuffix("/") ? String(checkout.dropLast()) : checkout
        func relative(_ path: String) -> String? {
            if path == top { return "" }
            guard path.hasPrefix(top + "/") else { return nil }
            return String(path.dropFirst(top.count + 1))
        }
        // Every folder HEAD has, and the checkout itself, by full path.
        classes.tracked = Set(trees.map { top + "/" + $0 })
        classes.tracked.insert(top)

        var candidates: [(path: String, relative: String, rule: DiskRule)] = []
        var listings: [String: Set<String>] = [:]
        func listing(_ folder: String) -> Set<String> {
            if let known = listings[folder] { return known }
            let names = Set((try? FileManager.default.contentsOfDirectory(atPath: folder)) ?? [])
            listings[folder] = names
            return names
        }
        func visit(_ folder: DiskFolder) {
            for child in folder.children where !child.otherVolume {
                let path = child.path
                guard let rel = relative(path) else { continue }
                if DiskRules.isState(child.name) {
                    classes.byPath[path] = .state
                    // Terraform's providers and modules are Dependencies inside it.
                    if child.name == ".terraform" { visit(child) }
                    continue
                }
                if candidates.count < maxCandidates, let rule = rule(for: child, folder: folder, top: top, listing: listing) {
                    candidates.append((path, rel, rule))
                    continue
                }
                visit(child)
            }
        }
        visit(result.root)
        guard !candidates.isEmpty else { return classes }
        let names = candidates.map(\.relative)
        // git failed: the candidates stay unclassed — refused, never taken
        // for "tracks nothing".
        guard let tracks = git.tracksInside(top, names), let ignored = git.ignored(top, names) else { return classes }
        for candidate in candidates {
            classes.byPath[candidate.path] = DiskRules.decide(
                candidate.rule, tracksInside: tracks.contains(candidate.relative), ignored: ignored.contains(candidate.relative))
            classes.comesBack[candidate.path] = candidate.rule.comesBack
        }
        // What git tracks under other capitals is the checkout's too, with
        // all that is in it that isn't ignored.
        classes.tracked.formUnion(tracks.map { top + "/" + $0 })
        return classes
    }

    /// A folder classed again now, as the scan classed it (design 6.8, at
    /// the press): its rule by its name and what is beside, inside and
    /// above it up to the checkout — read from the disk now —, then git
    /// asked again whether it tracks anything inside it and ignores it.
    /// `why` when it can't be classed at all: not inside `checkout`, or
    /// inside another repository below it. Blocking: on a GCD queue.
    package static func classNow(_ path: String, checkout: String, git: Git = .live) -> (diskClass: DiskClass?, comesBack: String?, why: String?) {
        let top = DiskCensus.standard(checkout)
        let path = DiskCensus.standard(path)
        let parts = (path as NSString).pathComponents
        let topParts = (top as NSString).pathComponents
        guard parts.count > topParts.count, Array(parts.prefix(topParts.count)) == topParts else {
            return (nil, nil, "It is not inside the checkout it was listed in.")
        }
        let name = (path as NSString).lastPathComponent
        if DiskRules.isState(name) { return (.state, nil, nil) }
        // A folder inside State is State (`.terraform`'s own two by rule:
        // only as their direct parent).
        for (index, folder) in parts[topParts.count..<(parts.count - 1)].enumerated().reversed() {
            let isParent = topParts.count + index == parts.count - 2
            if DiskRules.isState(folder), !(isParent && folder == ".terraform") { return (.state, nil, nil) }
        }
        let fileManager = FileManager.default
        func listing(_ folder: String) -> Set<String> { Set((try? fileManager.contentsOfDirectory(atPath: folder)) ?? []) }
        if let nested = nestedRepository(path, checkout: top, hasGit: { fileManager.fileExists(atPath: ($0 as NSString).appendingPathComponent(".git")) }) {
            return (nil, nil, "It is inside “\((nested as NSString).lastPathComponent)”, another repository: its own git decides what is in it.")
        }
        let parent = (path as NSString).deletingLastPathComponent
        let inside = Set(["CACHEDIR.TAG", "pyvenv.cfg"].filter { fileManager.fileExists(atPath: (path as NSString).appendingPathComponent($0)) })
        // The folders from the parent's parent up to the checkout's top, by
        // components — bounded, never above the top, never up to "/".
        var above: [Set<String>] = []
        var at = (parent as NSString).deletingLastPathComponent
        var steps = 0
        while steps < 32 {
            let atParts = (at as NSString).pathComponents
            guard atParts.count > 1, atParts.count >= topParts.count, Array(atParts.prefix(topParts.count)) == topParts else { break }
            above.append(listing(at))
            if atParts.count == topParts.count { break }
            at = (at as NSString).deletingLastPathComponent
            steps += 1
        }
        let parentName = (parent as NSString).lastPathComponent
        let facts = DiskRules.Facts(name: name, beside: listing(parent), parentName: parentName, inside: inside, above: above, inTerraform: parentName == ".terraform")
        guard let rule = DiskRules.rule(for: facts) else { return (.notRecognised, nil, nil) }
        let relative = String(path.dropFirst(top.count + 1))
        guard let tracked = git.tracksInside(top, [relative]), let ignoredSet = git.ignored(top, [relative]) else {
            return (nil, nil, "git couldn't say whether it tracks anything in “\(name)” just now: try again.")
        }
        return (DiskRules.decide(rule, tracksInside: tracked.contains(relative), ignored: ignoredSet.contains(relative)), rule.comesBack, nil)
    }

    /// Entries looked through for a repository inside a folder, at most.
    package static let insideLimit = 2_000_000
    /// …and for how long.
    package static let insideSeconds: TimeInterval = 5

    /// The repositories inside `path` (a `.git` below its top, a folder or
    /// a worktree's file), at most `keep` named; `complete` false when the
    /// bound or the time came first — what wasn't looked at isn't known.
    /// Links are never followed, other volumes never entered, iCloud's
    /// placeholders never downloaded. Blocking: a GCD thread's.
    package static func repositoriesInside(
        _ path: String, limit: Int = insideLimit, seconds: TimeInterval = insideSeconds, keep: Int = 3
    ) -> (found: [String], complete: Bool) {
        DiskWalkThread.withoutMaterialising {
            let deadline = Date().addingTimeInterval(seconds)
            var found: [String] = []
            let path = (path as NSString).standardizingPath
            guard let root = strdup(path) else { return ([], false) }
            defer { free(root) }
            var argv: [UnsafeMutablePointer<CChar>?] = [root, nil]
            guard let stream = fts_open(&argv, FTS_PHYSICAL | FTS_NOCHDIR | FTS_NOSTAT | FTS_XDEV, nil) else { return ([], false) }
            defer { fts_close(stream) }
            var seen = 0
            while let entry = fts_read(stream) {
                seen += 1
                if seen > limit || (seen % 1_024 == 0 && Date() > deadline) { return (found, false) }
                guard entry.pointee.fts_level > 0 else { continue }
                let info = Int32(entry.pointee.fts_info)
                if info == FTS_DP { continue }
                // A folder macOS wouldn't open: what it holds isn't known.
                if info == FTS_DNR || info == FTS_ERR { return (found, false) }
                let full = String(cString: entry.pointee.fts_path)
                // Any case: a case-insensitive volume opens `.GIT` as `.git`.
                guard (full as NSString).lastPathComponent.lowercased() == ".git" else { continue }
                let holder = (full as NSString).deletingLastPathComponent
                found.append(holder == path ? "." : String(holder.dropFirst(path.count + 1)))
                if found.count >= keep { return (found, true) }
                fts_set(stream, entry, FTS_SKIP)
            }
            return (found, true)
        }
    }


    /// The folder between `path` and the checkout's top (both left out)
    /// that has a `.git` of its own — a repository inside the checkout —,
    /// nearest first; nil: none. Bounded by the components between them.
    package static func nestedRepository(_ path: String, checkout: String, hasGit: (String) -> Bool) -> String? {
        let topCount = (checkout as NSString).pathComponents.count
        var at = (path as NSString).deletingLastPathComponent
        var steps = 0
        while steps < 64, (at as NSString).pathComponents.count > topCount {
            if hasGit(at) { return at }
            at = (at as NSString).deletingLastPathComponent
            steps += 1
        }
        return nil
    }

    /// A folder's rule from what is beside it, inside it and above it up to
    /// the checkout — bounded, never above the checkout's top.
    private static func rule(for folder: DiskFolder, folder parent: DiskFolder, top: String, listing: (String) -> Set<String>) -> DiskRule? {
        let name = folder.name
        let maybe = DiskRules.names.contains(name) || name.hasPrefix("cmake-build-")
        let path = folder.path
        let inside: Set<String> = Set(["CACHEDIR.TAG", "pyvenv.cfg"].filter { FileManager.default.fileExists(atPath: path + "/" + $0) })
        guard maybe || inside.contains("CACHEDIR.TAG") else { return nil }
        var above: [Set<String>] = []
        var at: DiskFolder? = parent.parent
        var steps = 0
        while let folder = at, steps < 32 {
            let folderPath = folder.path
            guard folderPath == top || folderPath.hasPrefix(top + "/") else { break }
            above.append(listing(folderPath))
            if folderPath == top { break }
            at = folder.parent
            steps += 1
        }
        let facts = DiskRules.Facts(
            name: name, beside: listing(parent.path), parentName: parent.name, inside: inside, above: above, inTerraform: parent.name == ".terraform")
        return DiskRules.rule(for: facts)
    }
}
