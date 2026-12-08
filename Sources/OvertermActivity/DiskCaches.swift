import Foundation

/// What a cache's Clean does (Activity ▸ Disk ▸ Caches). Nothing is ever
/// cleaned on its own, nor without being asked (`WriteConfirmation`).
package enum DiskCacheClean: Equatable, Sendable {
    /// The tool's own command, run in a new tab exactly as shown.
    case command(String)
    /// These files and folders moved to the Trash — never `rm`: put back
    /// from there until the Trash is emptied.
    case trash([String])
    /// Docker's Clean Up on the Docker page: what nothing uses, listed
    /// before it goes, the engine named, and its guards (production
    /// typed, a read-only engine refused).
    case docker
    /// Nothing Overterm does: why.
    case none(String)

    /// What the row's Clean column says. Pure.
    package func said(home: String) -> String {
        switch self {
        case .command(let command): command
        case .trash(let paths):
            paths.count == 1 ? "Move \(DiskBytes.tilde(paths[0], home: home)) to the Trash" : "Move \(paths.count) items to the Trash"
        case .docker: "Clean Up on the Docker page"
        case .none(let why): why
        }
    }

    package var cleans: Bool {
        if case .none = self { return false }
        return true
    }
}

/// One cache Activity ▸ Disk lists: where it is and what cleans it.
package struct DiskCacheEntry: Identifiable, Equatable, Sendable {
    package var id: String
    package var name: String
    /// What is measured; empty for Docker's, which its engine says.
    package var paths: [String]
    package var clean: DiskCacheClean
    /// What cleaning costs, said beside it: "modules download again".
    package var note: String
    /// Cleaning it costs more than time: asked in stronger words.
    package var strong: Bool

    package init(id: String, name: String, paths: [String], clean: DiskCacheClean, note: String = "", strong: Bool = false) {
        self.id = id
        self.name = name
        self.paths = paths
        self.clean = clean
        self.note = note
        self.strong = strong
    }
}

/// A cache as the list shows it: its entry and what was measured.
package struct DiskCacheRow: Identifiable, Equatable, Sendable {
    package enum State: Equatable, Sendable {
        case measuring
        case measured
        /// Its clean ran in a tab: measured again when asked.
        case ranInTab
        /// Couldn't be read: why.
        case unreadable(String)
    }

    package var entry: DiskCacheEntry
    package var bytes: Int64?
    /// The walk stopped at its bound: `bytes` is at least this much.
    package var partial = false
    package var state: State = .measuring

    package init(entry: DiskCacheEntry, bytes: Int64? = nil, partial: Bool = false, state: State = .measuring) {
        self.entry = entry
        self.bytes = bytes
        self.partial = partial
        self.state = state
    }

    package var id: String { entry.id }

    /// The size as Finder says it, "at least" when the walk stopped short.
    package var sizeText: String {
        switch state {
        case .measuring: return "measuring…"
        case .unreadable(let why): return why
        case .measured, .ranInTab:
            guard let bytes else { return "—" }
            return (partial ? "≥ " : "") + DiskBytes.text(bytes)
        }
    }

    /// What its Clean would free, when there is anything to.
    package var reclaimable: Int64? {
        guard entry.clean.cleans, state == .measured, let bytes, bytes > 0 else { return nil }
        return bytes
    }
}

/// Sizes as Finder says them, and paths with `~`. Pure.
package enum DiskBytes {
    /// Finder's words for a size: decimal units, its own rounding.
    package static func text(_ bytes: Int64) -> String {
        ByteCountFormatter.string(fromByteCount: max(bytes, 0), countStyle: .file)
    }

    /// A change: "+1.2 GB", "−300 MB".
    package static func delta(_ bytes: Int64) -> String {
        (bytes < 0 ? "−" : "+") + text(bytes == .min ? .max : abs(bytes))
    }

    /// `path` with `home` said as `~`.
    package static func tilde(_ path: String, home: String) -> String {
        if path == home { return "~" }
        let prefix = home.hasSuffix("/") ? home : home + "/"
        return path.hasPrefix(prefix) ? "~/" + path.dropFirst(prefix.count) : path
    }
}

/// The caches Activity ▸ Disk knows (Signalbox's list): each tool's
/// folder where macOS installs put it, the command that cleans it, or the
/// folders that go to the Trash. Only the ones whose folder is there are
/// listed; nothing here runs a tool.
package enum DiskCaches {
    /// An installer older than this in Downloads is offered.
    package static let installerAgeDays = 30
    package static let installerExtensions: Set<String> = ["dmg", "pkg", "zip", "iso", "xip"]

    /// Each cache under `home` (the person's, or a test run's own folder):
    /// those present on disk, and Docker's four when `docker` is on.
    package static func catalog(home: URL, docker: Bool, now: Date = Date(), fileManager: FileManager = .default) -> [DiskCacheEntry] {
        let root = home.standardizedFileURL.path
        func at(_ relative: String) -> String { (root as NSString).appendingPathComponent(relative) }
        func exists(_ path: String) -> Bool { fileManager.fileExists(atPath: path) }
        var entries: [DiskCacheEntry] = []
        if docker {
            entries += [
                DiskCacheEntry(id: "docker-build", name: "Docker build cache", paths: [], clean: .docker),
                DiskCacheEntry(id: "docker-images", name: "Docker images", paths: [], clean: .docker),
                DiskCacheEntry(id: "docker-containers", name: "Docker stopped containers", paths: [], clean: .docker),
                DiskCacheEntry(
                    id: "docker-volumes", name: "Docker volumes", paths: [], clean: .docker, note: "a volume's data is gone for good", strong: true),
            ]
        }
        let commands: [(id: String, name: String, path: String, command: String, note: String, strong: Bool)] = [
            ("pnpm", "pnpm store", "Library/pnpm/store", "pnpm store prune", "", false),
            ("npm", "npm cache", ".npm/_cacache", "npm cache clean --force", "", false),
            ("yarn", "Yarn cache", "Library/Caches/Yarn", "yarn cache clean", "", false),
            ("uv", "uv cache", ".cache/uv", "uv cache clean", "", false),
            ("pip", "pip cache", "Library/Caches/pip", "pip3 cache purge", "", false),
            ("go-build", "Go build cache", "Library/Caches/go-build", "go clean -cache", "", false),
            ("go-mod", "Go module cache", "go/pkg/mod", "go clean -modcache", "modules download again on the next build", true),
            ("brew", "Homebrew cache", "Library/Caches/Homebrew", "brew cleanup -s", "", false),
        ]
        for item in commands where exists(at(item.path)) {
            entries.append(DiskCacheEntry(id: item.id, name: item.name, paths: [at(item.path)], clean: .command(item.command), note: item.note, strong: item.strong))
        }
        let cargo = at(".cargo/registry")
        if exists(cargo) {
            let parts = [cargo + "/cache", cargo + "/src"].filter(exists)
            entries.append(
                DiskCacheEntry(
                    id: "cargo", name: "Cargo registry", paths: [cargo], clean: parts.isEmpty ? .none("nothing to clean") : .trash(parts),
                    note: "crates download again on the next build"))
        }
        let folders: [(id: String, name: String, path: String, note: String, strong: Bool)] = [
            ("gradle", "Gradle caches", ".gradle/caches", "dependencies download again on the next build", false),
            ("puppeteer", "Puppeteer browsers", ".cache/puppeteer", "Chrome downloads again on the next install", false),
            ("playwright", "Playwright browsers", "Library/Caches/ms-playwright", "again with npx playwright install", false),
            ("huggingface", "Hugging Face models", ".cache/huggingface/hub", "models download again on their next use", true),
        ]
        for item in folders where exists(at(item.path)) {
            entries.append(DiskCacheEntry(id: item.id, name: item.name, paths: [at(item.path)], clean: .trash([at(item.path)]), note: item.note, strong: item.strong))
        }
        let derived = at("Library/Developer/Xcode/DerivedData")
        if exists(derived) {
            let inside = children(of: derived, fileManager: fileManager)
            entries.append(
                DiskCacheEntry(
                    id: "xcode-derived", name: "Xcode DerivedData", paths: [derived], clean: inside.isEmpty ? .none("nothing to clean") : .trash(inside),
                    note: "projects build from scratch next time"))
        }
        let mise = at(".local/share/mise/installs")
        if exists(mise) {
            let old = miseOldVersions(root: mise, fileManager: fileManager)
            entries.append(
                DiskCacheEntry(
                    id: "mise-old", name: "Old mise tool versions", paths: old.map(\.path),
                    clean: old.isEmpty ? .none("only the newest of each tool") : .command(miseUninstall(old)),
                    note: old.isEmpty ? "" : "keeps the newest of each tool; a project pinning an older one installs it again"))
        }
        let caches = at("Library/Caches")
        if exists(caches) {
            entries.append(
                DiskCacheEntry(
                    id: "lib-caches", name: "~/Library/Caches", paths: [caches], clean: .none("apps' own: each app cleans its own"),
                    note: "counts several caches above again"))
        }
        let trash = at(".Trash")
        if exists(trash) {
            entries.append(DiskCacheEntry(id: "trash", name: "Trash", paths: [trash], clean: .none("emptied in Finder"), note: "what was moved there stays on disk until it is emptied"))
        }
        let downloads = at("Downloads")
        if exists(downloads) {
            let old = oldInstallers(in: downloads, now: now, fileManager: fileManager)
            entries.append(
                DiskCacheEntry(
                    id: "downloads-installers", name: "Old installers in Downloads", paths: old,
                    clean: old.isEmpty ? .none("none older than \(installerAgeDays) days") : .trash(old),
                    note: ".dmg .pkg .zip .iso .xip older than \(installerAgeDays) days", strong: true))
        }
        return entries
    }

    /// A folder's direct entries, hidden ones too, sorted.
    package static func children(of folder: String, fileManager: FileManager = .default) -> [String] {
        ((try? fileManager.contentsOfDirectory(atPath: folder)) ?? []).filter { $0 != ".DS_Store" }.sorted().map { (folder as NSString).appendingPathComponent($0) }
    }

    /// One installed version of a tool mise manages.
    package struct MiseVersion: Equatable, Sendable {
        package var tool: String
        package var version: String
        package var path: String
    }

    /// Every installed version but each tool's newest, by numeric order;
    /// mise's own aliases ("latest", "1.26") are links, left out.
    package static func miseOldVersions(root: String, fileManager: FileManager = .default) -> [MiseVersion] {
        var old: [MiseVersion] = []
        for tool in ((try? fileManager.contentsOfDirectory(atPath: root)) ?? []).sorted() where !tool.hasPrefix(".") {
            let folder = (root as NSString).appendingPathComponent(tool)
            let versions = ((try? fileManager.contentsOfDirectory(atPath: folder)) ?? [])
                .filter { name in
                    guard !name.hasPrefix(".") else { return false }
                    let attributes = try? fileManager.attributesOfItem(atPath: (folder as NSString).appendingPathComponent(name))
                    return attributes?[.type] as? FileAttributeType == .typeDirectory
                }
                .sorted { $0.compare($1, options: .numeric) == .orderedAscending }
            for version in versions.dropLast() {
                old.append(MiseVersion(tool: tool, version: version, path: (folder as NSString).appendingPathComponent(version)))
            }
        }
        return old
    }

    /// `mise uninstall node@18.0.0 …`, each argument quoted where it must be.
    package static func miseUninstall(_ versions: [MiseVersion]) -> String {
        "mise uninstall " + versions.map { quoted("\($0.tool)@\($0.version)") }.joined(separator: " ")
    }

    /// Installers at the top of `folder` older than the cutoff, by their
    /// modification date.
    package static func oldInstallers(in folder: String, now: Date = Date(), fileManager: FileManager = .default) -> [String] {
        let keys: [URLResourceKey] = [.isRegularFileKey, .contentModificationDateKey]
        guard
            let entries = try? fileManager.contentsOfDirectory(
                at: URL(fileURLWithPath: folder, isDirectory: true), includingPropertiesForKeys: keys, options: [.skipsHiddenFiles])
        else { return [] }
        let cutoff = now.addingTimeInterval(-Double(installerAgeDays) * 86_400)
        return
            entries.compactMap { entry -> String? in
                guard installerExtensions.contains(entry.pathExtension.lowercased()), let values = try? entry.resourceValues(forKeys: Set(keys)),
                    values.isRegularFile == true, let modified = values.contentModificationDate, modified < cutoff
                else { return nil }
                return (folder as NSString).appendingPathComponent(entry.lastPathComponent)
            }
            .sorted()
    }

    /// A word as zsh reads it: plain when it is only safe characters, else
    /// single-quoted.
    package static func quoted(_ word: String) -> String {
        let safe = CharacterSet(charactersIn: "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789@%+=:,./-_")
        if !word.isEmpty, word.unicodeScalars.allSatisfy(safe.contains) { return word }
        return "'" + word.replacingOccurrences(of: "'", with: "'\\''") + "'"
    }

    /// Docker's four rows' sizes from the engine's `/system/df`, by row id.
    /// Pure.
    package static func dockerSizes(images: Int64, buildCache: Int64, containers: Int64, volumes: Int64) -> [String: Int64] {
        ["docker-images": images, "docker-build": buildCache, "docker-containers": containers, "docker-volumes": volumes]
    }
}

/// A folder's size on disk, walked off the main thread and bounded: by
/// time, by entries, never past a symbolic link (FileManager's walk
/// doesn't follow one).
package enum DiskSizer {
    package struct Size: Equatable, Sendable {
        package var bytes: Int64
        package var files: Int
        /// The walk stopped at a bound: at least this much.
        package var partial: Bool
    }

    /// The allocated bytes under `paths` (a file's own), or nil when none
    /// of them is there. `deadline` and `maxEntries` bound the walk.
    package static func measure(_ paths: [String], deadline: Date, maxEntries: Int = 2_000_000, isCancelled: () -> Bool = { false }) -> Size? {
        let fileManager = FileManager.default
        let keys: [URLResourceKey] = [.isRegularFileKey, .totalFileAllocatedSizeKey, .fileAllocatedSizeKey]
        var size = Size(bytes: 0, files: 0, partial: false)
        var found = false
        var entries = 0
        for path in paths {
            var isFolder: ObjCBool = false
            guard fileManager.fileExists(atPath: path, isDirectory: &isFolder) else { continue }
            found = true
            let url = URL(fileURLWithPath: path, isDirectory: isFolder.boolValue)
            guard isFolder.boolValue else {
                let values = try? url.resourceValues(forKeys: Set(keys))
                size.bytes += Int64(values?.totalFileAllocatedSize ?? values?.fileAllocatedSize ?? 0)
                size.files += 1
                continue
            }
            guard let walk = fileManager.enumerator(at: url, includingPropertiesForKeys: keys, options: [], errorHandler: { _, _ in true }) else { continue }
            for case let item as URL in walk {
                entries += 1
                if entries % 2_048 == 0, Date() >= deadline || isCancelled() {
                    size.partial = true
                    return size
                }
                if entries >= maxEntries {
                    size.partial = true
                    return size
                }
                guard let values = try? item.resourceValues(forKeys: Set(keys)), values.isRegularFile == true else { continue }
                size.bytes += Int64(values.totalFileAllocatedSize ?? values.fileAllocatedSize ?? 0)
                size.files += 1
            }
        }
        return found ? size : nil
    }
}
