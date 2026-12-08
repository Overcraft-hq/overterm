import Foundation

/// What a cache's Clean does (Activity ▸ Disk ▸ Caches). Nothing is ever
/// cleaned on its own, nor without being asked (`WriteConfirmation`).
package enum DiskCacheClean: Equatable, Sendable {
    /// The tool's own command, typed into a new tab exactly as shown and
    /// left for the person's Return (D-7) — its dry run first, where the
    /// tool has one (`DiskCacheEntry.dryRun`).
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
    /// Not read until the person asks (D-9): a protected folder, whose
    /// first listing is macOS's question.
    case look(String)

    /// What the row's Clean column says. Pure.
    package func said(home: String) -> String {
        switch self {
        case .command(let command): command
        case .trash(let paths):
            paths.count == 1 ? "Move \(DiskBytes.tilde(paths[0], home: home)) to the Trash" : "Move \(paths.count) items to the Trash"
        case .docker: "Clean Up on the Docker page"
        case .none(let why), .look(let why): why
        }
    }

    package var cleans: Bool {
        switch self {
        case .none, .look: false
        default: true
        }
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
    /// The tool's own dry run, typed first: it lists what would go.
    package var dryRun: String?
    /// Its Clean removes everything measured: "could go" counts it whole.
    /// False where the command keeps part (`pnpm store prune`, `brew
    /// cleanup`): said "up to".
    package var removesWhole: Bool

    package init(
        id: String, name: String, paths: [String], clean: DiskCacheClean, note: String = "", strong: Bool = false, dryRun: String? = nil, removesWhole: Bool = true
    ) {
        self.id = id
        self.name = name
        self.paths = paths
        self.clean = clean
        self.note = note
        self.strong = strong
        self.dryRun = dryRun
        self.removesWhole = removesWhole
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
    /// Folders under it macOS didn't let the walk list.
    package var unreadable = 0
    /// Its dry run was typed: Clean types the command itself next.
    package var dryRunTyped = false

    package init(entry: DiskCacheEntry, bytes: Int64? = nil, partial: Bool = false, state: State = .measuring, unreadable: Int = 0) {
        self.entry = entry
        self.bytes = bytes
        self.partial = partial
        self.state = state
        self.unreadable = unreadable
    }

    package var id: String { entry.id }

    /// The size as Finder says it, "at least" when the walk stopped short.
    package var sizeText: String {
        switch state {
        case .measuring: return "measuring…"
        case .unreadable(let why): return why
        case .measured, .ranInTab:
            guard let bytes else { return "—" }
            var words = (partial || unreadable > 0 ? "≥ " : "") + DiskBytes.text(bytes)
            if unreadable > 0 { words += " (\(unreadable) folder\(unreadable == 1 ? "" : "s") not readable)" }
            return words
        }
    }

    /// What its Clean would free at most, when there is anything to: the
    /// whole only where the command removes the whole (`removesWhole`).
    package var reclaimable: Int64? {
        guard entry.clean.cleans, state == .measured, let bytes, bytes > 0 else { return nil }
        return bytes
    }

    /// What its Clean frees as said: "up to" where the tool keeps part.
    package var reclaimableText: String? {
        reclaimable.map { (entry.removesWhole ? "" : "up to ") + DiskBytes.text($0) }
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
    /// Downloads is protected by macOS (design 3.5): it is listed only when
    /// `downloads` — the person pressed its row (D-9) —, else its row is
    /// there unread and nothing so much as looks whether it exists. mise's
    /// versions that `pinned` names are kept (`MisePins`).
    package static func catalog(
        home: URL, docker: Bool, now: Date = Date(), downloads: Bool = false, pinned: MisePins = MisePins(), fileManager: FileManager = .default
    ) -> [DiskCacheEntry] {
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
        for item in commands where exists(at(item.path)) {
            entries.append(
                DiskCacheEntry(
                    id: item.id, name: item.name, paths: [at(item.path)], clean: .command(item.command), note: item.note, strong: item.strong, dryRun: item.dryRun,
                    removesWhole: item.whole))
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
            let old = miseOldVersions(root: mise, pinned: pinned, fileManager: fileManager)
            entries.append(
                DiskCacheEntry(
                    id: "mise-old", name: "Old mise tool versions", paths: old.map(\.path),
                    clean: old.isEmpty ? .none("only the newest of each tool and what your checkouts pin") : .command(miseUninstall(old)),
                    note: old.isEmpty ? "" : "keeps each tool's newest and every version a known checkout's mise.toml or .tool-versions pins",
                    dryRun: old.isEmpty ? nil : miseUninstall(old, dryRun: true)))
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
        if downloads {
            let folder = at("Downloads")
            let old = exists(folder) ? oldInstallers(in: folder, now: now, fileManager: fileManager) : []
            entries.append(
                DiskCacheEntry(
                    id: downloadsID, name: "Old installers in Downloads", paths: old,
                    clean: old.isEmpty ? .none("none older than \(installerAgeDays) days") : .trash(old),
                    note: ".dmg .pkg .zip .iso .xip older than \(installerAgeDays) days — yours: a .zip is as often work as an installer", strong: true))
        } else {
            entries.append(
                DiskCacheEntry(
                    id: downloadsID, name: "Old installers in Downloads", paths: [], clean: .look("not read until you press Look in Downloads"),
                    note: "macOS may ask first: Downloads is one of the folders it protects"))
        }
        return entries
    }

    package static let downloadsID = "downloads-installers"

    /// The tools' own commands: what each removes, its dry run where it has
    /// one, and whether it takes everything measured.
    package static let commands: [(id: String, name: String, path: String, command: String, note: String, strong: Bool, dryRun: String?, whole: Bool)] = [
        ("pnpm", "pnpm store", "Library/pnpm/store", "pnpm store prune", "only what no project references goes", false, nil, false),
        ("npm", "npm cache", ".npm/_cacache", "npm cache clean --force", "npm heals its cache itself: clearing it only costs downloads", false, nil, true),
        ("yarn", "Yarn cache", "Library/Caches/Yarn", "yarn cache clean", "", false, nil, true),
        ("uv", "uv cache", ".cache/uv", "uv cache clean", "", false, nil, true),
        ("pip", "pip cache", "Library/Caches/pip", "pip3 cache purge", "", false, nil, true),
        ("go-build", "Go build cache", "Library/Caches/go-build", "go clean -cache", "", false, "go clean -n -cache", true),
        ("go-mod", "Go module cache", "go/pkg/mod", "go clean -modcache", "modules download again on the next build", true, "go clean -n -modcache", true),
        (
            "brew", "Homebrew cache", "Library/Caches/Homebrew", "brew cleanup -s",
            "also removes old installed versions of every formula and cask — not counted here", true, "brew cleanup -n -s", false
        ),
    ]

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

    /// Every installed version but each tool's newest, by numeric order,
    /// and but what `pinned` keeps; mise's own aliases ("latest", "1.26")
    /// are links, left out.
    package static func miseOldVersions(root: String, pinned: MisePins = MisePins(), fileManager: FileManager = .default) -> [MiseVersion] {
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
            for version in versions.dropLast() where !pinned.keeps(tool: tool, version: version) {
                old.append(MiseVersion(tool: tool, version: version, path: (folder as NSString).appendingPathComponent(version)))
            }
        }
        return old
    }

    /// `mise uninstall node@18.0.0 …`, each argument quoted where it must be.
    package static func miseUninstall(_ versions: [MiseVersion], dryRun: Bool = false) -> String {
        "mise uninstall " + (dryRun ? "--dry-run " : "") + versions.map { quoted("\($0.tool)@\($0.version)") }.joined(separator: " ")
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
        /// Folders it couldn't list (macOS's privacy protection, mostly):
        /// at least this much too.
        package var unreadable = 0
    }

    /// The allocated bytes under `paths` (a file's own), or nil when none
    /// of them is there. `deadline` and `maxEntries` bound the walk.
    package static func measure(_ paths: [String], deadline: Date, maxEntries: Int = 2_000_000, isCancelled: () -> Bool = { false }) -> Size? {
        DiskWalkThread.withoutMaterialising { walk(paths, deadline: deadline, maxEntries: maxEntries, isCancelled: isCancelled) }
    }

    private static func walk(_ paths: [String], deadline: Date, maxEntries: Int, isCancelled: () -> Bool) -> Size? {
        let fileManager = FileManager.default
        let errors = DiskErrorCount()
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
            // An error is a folder not listed: counted, the walk goes on.
            guard let walk = fileManager.enumerator(at: url, includingPropertiesForKeys: keys, options: [], errorHandler: { _, _ in errors.add() }) else { continue }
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
        size.unreadable = errors.count
        return found ? size : nil
    }
}

/// The folders a `FileManager` walk couldn't list, from its error handler.
private final class DiskErrorCount: @unchecked Sendable {
    private let lock = NSLock()
    private var counted = 0

    var count: Int { lock.withLock { counted } }

    func add() -> Bool {
        lock.withLock { counted += 1 }
        return true
    }
}

/// The versions of each tool that a known checkout pins (`mise.toml`,
/// `.mise.toml`, `.tool-versions`): mise's old-versions row leaves them
/// out (D-9). A pin is matched as mise resolves a prefix — "20" keeps
/// every 20.x —, and one it can't read (`lts`, `ref:`, `path:`) keeps
/// every version of its tool. Pure but `read`.
package struct MisePins: Equatable, Sendable {
    /// By tool: the versions or prefixes pinned; nil keeps every version.
    package var byTool: [String: Set<String>?] = [:]

    package init(byTool: [String: Set<String>?] = [:]) { self.byTool = byTool }

    package func keeps(tool: String, version: String) -> Bool {
        guard let pins = byTool[tool] else { return false }
        guard let pins else { return true }
        return pins.contains { version == $0 || version.hasPrefix($0 + ".") }
    }

    mutating func add(tool: String, _ value: String) {
        let pin = value.trimmingCharacters(in: CharacterSet(charactersIn: " \t\"'"))
        guard !tool.isEmpty, !pin.isEmpty, pin != "latest" else { return }
        if byTool[tool] == .some(nil) { return }
        let plain = pin.hasPrefix("v") ? String(pin.dropFirst()) : pin
        guard plain.first?.isNumber == true, plain.allSatisfy({ $0.isNumber || $0 == "." || $0.isLetter || $0 == "-" }) else {
            byTool[tool] = .some(nil)
            return
        }
        var set = byTool[tool].flatMap { $0 } ?? []
        set.insert(plain)
        byTool[tool] = .some(set)
    }

    /// `.tool-versions`: "node 20.1.0 18.0.0" a line.
    package mutating func addToolVersions(_ text: String) {
        for line in text.split(whereSeparator: \.isNewline) {
            let words = line.split(separator: "#", maxSplits: 1).first.map { $0.split(whereSeparator: \.isWhitespace).map(String.init) } ?? []
            guard words.count >= 2 else { continue }
            for version in words.dropFirst() { add(tool: words[0], version) }
        }
    }

    /// `mise.toml`'s `[tools]`: `node = "20"`, `python = ["3.12", "3.11"]`,
    /// `go = { version = "1.22" }`; the rest of the file is not read.
    package mutating func addMiseToml(_ text: String) {
        var inTools = false
        for raw in text.split(whereSeparator: \.isNewline) {
            let line = raw.split(separator: "#", maxSplits: 1).first.map(String.init)?.trimmingCharacters(in: .whitespaces) ?? ""
            if line.hasPrefix("[") {
                inTools = line == "[tools]"
                continue
            }
            guard inTools, let equals = line.firstIndex(of: "=") else { continue }
            let tool = line[..<equals].trimmingCharacters(in: CharacterSet(charactersIn: " \t\"'"))
            var value = line[line.index(after: equals)...].trimmingCharacters(in: .whitespaces)
            if value.hasPrefix("{") {
                // `{ version = "1.22", … }`
                guard let range = value.range(of: #"version\s*=\s*"([^"]*)""#, options: .regularExpression) else {
                    byTool[tool] = .some(nil)
                    continue
                }
                value = String(value[range]).components(separatedBy: "\"").dropFirst().first ?? ""
            }
            for item in value.trimmingCharacters(in: CharacterSet(charactersIn: "[]")).split(separator: ",") { add(tool: tool, String(item)) }
        }
    }

    /// The pins of `checkouts`' own files, at their top: two small files
    /// each, nothing walked.
    package static func read(checkouts: [String]) -> MisePins {
        var pins = MisePins()
        for checkout in checkouts {
            for name in ["mise.toml", ".mise.toml", ".config/mise.toml"] {
                if let text = try? String(contentsOfFile: (checkout as NSString).appendingPathComponent(name), encoding: .utf8) { pins.addMiseToml(text) }
            }
            if let text = try? String(contentsOfFile: (checkout as NSString).appendingPathComponent(".tool-versions"), encoding: .utf8) { pins.addToolVersions(text) }
        }
        return pins
    }
}
