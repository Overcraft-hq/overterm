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
        /// Of `relative`, those holding at least one tracked file.
        package var tracksInside: @Sendable (_ checkout: String, _ relative: [String]) -> Set<String>
        /// Of `relative`, those git ignores.
        package var ignored: @Sendable (_ checkout: String, _ relative: [String]) -> Set<String>

        package static let live = Git(
            trees: { checkout in
                guard let out = run(["ls-tree", "-r", "-d", "-z", "--name-only", "HEAD"], in: checkout, outputLimit: 16_000_000) else { return nil }
                return Set(out.split(separator: "\0").map(String.init))
            },
            tracksInside: { checkout, relative in
                var found: Set<String> = []
                for path in relative {
                    // One tracked file is enough: the output is cut at once.
                    if let out = run(["ls-files", "-z", "--", path], in: checkout, outputLimit: 4_096), !out.isEmpty { found.insert(path) }
                }
                return found
            },
            ignored: { checkout, relative in
                var found: Set<String> = []
                for start in stride(from: 0, to: relative.count, by: 500) {
                    let batch = Array(relative[start..<min(relative.count, start + 500)])
                    // `-z` needs `--stdin`: a line a path, never quoted.
                    guard let out = run(["-c", "core.quotePath=false", "check-ignore", "--"] + batch, in: checkout, success: [0, 1]) else { continue }
                    for path in out.split(separator: "\n") { found.insert(String(path)) }
                }
                return found
            })

        private static func run(_ arguments: [String], in checkout: String, success: Set<Int32> = [0], outputLimit: Int? = nil) -> String? {
            try? Overterm.Git.runBlocking(
                Overterm.Git.executable, arguments, in: URL(fileURLWithPath: checkout), success: success, timeout: 20, outputLimit: outputLimit)
        }

        package init(
            trees: @escaping @Sendable (String) -> Set<String>?, tracksInside: @escaping @Sendable (String, [String]) -> Set<String>,
            ignored: @escaping @Sendable (String, [String]) -> Set<String>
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
        let tracks = git.tracksInside(top, names)
        let ignored = git.ignored(top, names)
        for candidate in candidates {
            classes.byPath[candidate.path] = DiskRules.decide(
                candidate.rule, tracksInside: tracks.contains(candidate.relative), ignored: ignored.contains(candidate.relative))
            classes.comesBack[candidate.path] = candidate.rule.comesBack
        }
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
        let tracks = git.tracksInside(top, [relative]).contains(relative)
        let ignored = git.ignored(top, [relative]).contains(relative)
        return (DiskRules.decide(rule, tracksInside: tracks, ignored: ignored), rule.comesBack, nil)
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
