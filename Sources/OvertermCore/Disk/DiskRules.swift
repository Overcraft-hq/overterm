import Foundation

/// What a folder inside a checkout is (design 6.4): the class says whether
/// it comes back and by what.
package enum DiskClass: String, CaseIterable, Sendable, Codable {
    case build, dependencies, cache, state, source, notRecognised

    package var title: String {
        switch self {
        case .build: "Build output"
        case .dependencies: "Dependencies"
        case .cache: "Cache"
        case .state: "State"
        case .source: "Source"
        case .notRecognised: "Not recognised"
        }
    }

    /// Its "comes back by" when no rule says more.
    package var comesBack: String {
        switch self {
        case .build: "a build"
        case .dependencies: "the install command — it needs the network"
        case .cache: "the tool, as it needs it"
        case .state: "never — it is kept nowhere else"
        case .source: "git"
        case .notRecognised: "not said"
        }
    }
}

/// One rule: a folder's exact name (or a prefix, `cmake-build-*`), what
/// must be beside it, and its class (design 6.4).
package struct DiskRule: Equatable, Sendable {
    package enum Marker: Equatable, Sendable {
        /// An entry of this exact name in the folder's parent.
        case beside(String)
        /// An entry of the parent ending so (`.csproj`, `.xcodeproj`, `.tf`).
        case besideEnding(String)
        /// An entry of the parent starting so (`requirements`).
        case besidePrefix(String)
        /// An entry of this name inside the folder itself (`pyvenv.cfg`).
        case inside(String)
        /// An entry of this name in any folder from the parent up to the
        /// checkout (Python's tool caches sit anywhere under the project).
        case upTo(String)
        /// The parent itself is named so (`DerivedData` under `ios/`).
        case parentNamed(String)
    }

    /// The folder's name; a trailing `*` matches a prefix.
    package var name: String
    /// Any one of them is enough.
    package var markers: [Marker]
    package var diskClass: DiskClass
    /// How it comes back, said in the row and the question.
    package var comesBack: String
    /// A word anyone uses for anything (`build`, `dist`, `bin`): its
    /// marker and git's ignore are both required, and its marker is never
    /// a broad one.
    package var generic = false

    package init(_ name: String, _ markers: [Marker], _ diskClass: DiskClass, _ comesBack: String, generic: Bool = false) {
        self.name = name
        self.markers = markers
        self.diskClass = diskClass
        self.comesBack = comesBack
        self.generic = generic
    }

    package func matches(name folder: String) -> Bool {
        name.hasSuffix("*") ? folder.hasPrefix(String(name.dropLast())) : folder == name
    }
}

/// The rules: what a checkout's folders are, by name and marker (design
/// 6.4, kondo's and npkill's lists narrowed). Pure: what is beside a
/// folder is read by the caller (`DiskRules.Facts`), git's answers too.
/// A class is never raised by a setting; a wrong rule is a bug with a test.
package enum DiskRules {
    private static let node: [DiskRule.Marker] = [.beside("package.json")]
    private static let python: [DiskRule.Marker] = [.upTo("pyproject.toml"), .upTo("setup.py"), .upTo("setup.cfg"), .upTo("requirements.txt")]

    package static let rules: [DiskRule] = [
        DiskRule(".build", [.beside("Package.swift")], .build, "swift build"),
        DiskRule("target", [.beside("Cargo.toml")], .build, "cargo build"),
        DiskRule("target", [.beside("pom.xml")], .build, "mvn package"),
        DiskRule("DerivedData", [.besideEnding(".xcodeproj"), .besideEnding(".xcworkspace"), .parentNamed("ios")], .build, "an Xcode build"),
        DiskRule(".next", node, .build, "next build"),
        DiskRule(".nuxt", node, .build, "a Nuxt build"),
        DiskRule(".output", node, .build, "a build"),
        DiskRule(".svelte-kit", node, .build, "a SvelteKit build"),
        DiskRule(".turbo", node, .build, "turbo"),
        DiskRule(".parcel-cache", node, .build, "a Parcel build"),
        DiskRule(".angular", node, .build, "ng build"),
        DiskRule(".vite", node, .build, "a Vite build"),
        DiskRule("storybook-static", node, .build, "build-storybook"),
        DiskRule("dist", node, .build, "a build", generic: true),
        DiskRule("build", node, .build, "a build", generic: true),
        DiskRule("out", node, .build, "a build", generic: true),
        DiskRule("__pycache__", python, .build, "Python, as it runs"),
        DiskRule(".mypy_cache", python, .build, "mypy"),
        DiskRule(".pytest_cache", python, .build, "pytest"),
        DiskRule(".ruff_cache", python, .build, "ruff"),
        DiskRule(".tox", python, .build, "tox"),
        DiskRule(".nox", python, .build, "nox"),
        DiskRule(".gradle", [.beside("build.gradle"), .beside("build.gradle.kts"), .beside("settings.gradle"), .beside("settings.gradle.kts")], .build, "gradle"),
        DiskRule("build", [.beside("build.gradle"), .beside("build.gradle.kts")], .build, "gradle build", generic: true),
        DiskRule("zig-cache", [.beside("build.zig")], .build, "zig build"),
        DiskRule(".zig-cache", [.beside("build.zig")], .build, "zig build"),
        DiskRule("zig-out", [.beside("build.zig")], .build, "zig build"),
        DiskRule("_build", [.beside("mix.exs")], .build, "mix compile"),
        DiskRule(".dart_tool", [.beside("pubspec.yaml")], .build, "dart pub get"),
        DiskRule("cmake-build-*", [.beside("CMakeLists.txt")], .build, "a CMake build"),
        DiskRule("bin", [.besideEnding(".csproj")], .build, "dotnet build", generic: true),
        DiskRule("obj", [.besideEnding(".csproj")], .build, "dotnet build", generic: true),
        DiskRule(".stack-work", [.beside("stack.yaml")], .build, "stack build"),
        DiskRule("dist-newstyle", [.beside("cabal.project"), .besideEnding(".cabal")], .build, "cabal build"),
        DiskRule("node_modules", node, .dependencies, "the package manager's install (it needs the network)"),
        DiskRule("Pods", [.beside("Podfile")], .dependencies, "pod install (it needs the network)"),
        DiskRule(".venv", [.inside("pyvenv.cfg")], .dependencies, "the virtual environment made again (it needs the network)"),
        DiskRule("venv", [.inside("pyvenv.cfg")], .dependencies, "the virtual environment made again (it needs the network)"),
        DiskRule("deps", [.beside("mix.exs")], .dependencies, "mix deps.get (it needs the network)", generic: true),
        DiskRule("providers", [.besideEnding(".tf")], .dependencies, "terraform init (it needs the network)"),
        DiskRule("modules", [.besideEnding(".tf")], .dependencies, "terraform init (it needs the network)"),
        DiskRule(".swiftpm", [.beside("Package.swift")], .cache, "SwiftPM"),
    ]

    /// Every name a rule has, for a quick first look.
    package static let names: Set<String> = Set(rules.map(\.name))

    /// The State names inside a checkout: never offered, never classed as
    /// anything else (design 6.4).
    package static func isState(_ name: String) -> Bool {
        let lower = name.lowercased()
        if [".git", ".terraform", ".claude", ".codex", "data", "pgdata"].contains(name) { return true }
        return lower.hasPrefix(".env") || lower.hasSuffix(".tfstate") || lower.contains(".sqlite")
    }

    /// What is around one folder, read by the caller with `stat`s and the
    /// listings of the folders above it inside the checkout.
    package struct Facts: Equatable, Sendable {
        package var name: String
        /// The parent's entries' names.
        package var beside: Set<String>
        /// The parent's own name.
        package var parentName: String
        /// The names inside the folder that a rule asks for (`pyvenv.cfg`,
        /// `CACHEDIR.TAG`), where present.
        package var inside: Set<String>
        /// The entries' names of each folder from the parent's parent up
        /// to the checkout's top.
        package var above: [Set<String>]
        /// It is inside `.terraform` (its providers and modules).
        package var inTerraform = false

        package init(name: String, beside: Set<String>, parentName: String = "", inside: Set<String> = [], above: [Set<String>] = [], inTerraform: Bool = false) {
            self.name = name
            self.beside = beside
            self.parentName = parentName
            self.inside = inside
            self.above = above
            self.inTerraform = inTerraform
        }
    }

    /// The rule a folder matches by its name and markers, before git is
    /// asked; nil: none.
    package static func rule(for facts: Facts) -> DiskRule? {
        if facts.inside.contains("CACHEDIR.TAG") {
            return DiskRule(facts.name, [.inside("CACHEDIR.TAG")], .cache, "the tool that tagged it")
        }
        for rule in rules where rule.matches(name: facts.name) {
            // Terraform's two live inside `.terraform`, and only there.
            if rule.name == "providers" || rule.name == "modules" { guard facts.inTerraform else { continue } }
            if rule.markers.contains(where: { has($0, facts) }) { return rule }
        }
        return nil
    }

    private static func has(_ marker: DiskRule.Marker, _ facts: Facts) -> Bool {
        switch marker {
        case .beside(let name): facts.beside.contains(name)
        case .besideEnding(let ending): facts.beside.contains { $0.hasSuffix(ending) && $0 != ending }
        case .besidePrefix(let prefix): facts.beside.contains { $0.hasPrefix(prefix) }
        case .inside(let name): facts.inside.contains(name)
        case .upTo(let name): facts.beside.contains(name) || facts.above.contains { $0.contains(name) }
        case .parentNamed(let name): facts.parentName == name
        }
    }

    /// A candidate's class once git has answered (design 6.4's three
    /// conditions): a tracked file inside makes it Source; a rule needs
    /// git to ignore it — else, by name alone, it is Not recognised.
    package static func decide(_ rule: DiskRule, tracksInside: Bool, ignored: Bool) -> DiskClass {
        if tracksInside { return .source }
        return ignored ? rule.diskClass : .notRecognised
    }
}

/// A checkout's tree in classes (design 6.3): bytes by class, the largest
/// folders named in each, and what each class frees. Pure.
package struct DiskClassReport: Equatable, Sendable {
    package struct Row: Equatable, Sendable, Identifiable {
        /// The class shown: Source and State are said together.
        package var diskClass: DiskClass
        package var bytes: Int64
        /// What its folders free together; nil: not known.
        package var frees: Int64?
        /// Its largest folders' names, relative to the checkout, largest first.
        package var folders: [String]
        package var id: String { diskClass.rawValue }

        package init(diskClass: DiskClass, bytes: Int64, frees: Int64?, folders: [String]) {
            self.diskClass = diskClass
            self.bytes = bytes
            self.frees = frees
            self.folders = folders
        }

        /// The row's title: "Source and git" for the checkout's own.
        package var title: String {
            switch diskClass {
            case .source: "Source and git"
            case .notRecognised: "Other"
            default: diskClass.title
            }
        }
    }

    package var total: Int64
    /// What removing the whole checkout frees; nil: not known.
    package var frees: Int64?
    package var partial: Bool
    package var rows: [Row]

    package init(total: Int64, frees: Int64?, partial: Bool, rows: [Row]) {
        self.total = total
        self.frees = frees
        self.partial = partial
        self.rows = rows
    }

    /// The order rows are shown in, before size.
    static let order: [DiskClass] = [.build, .dependencies, .cache, .source, .notRecognised]

    /// `classes` by folder path (from `DiskRules`, read with git), laid
    /// over the scan: a classed folder's whole size to its class; the rest
    /// of a folder to Source when git tracks something in it, else to
    /// Other. State is said with Source ("Source and git"). `excluding`:
    /// folders left out whole — another known checkout inside this one
    /// (the Disk page's Checkouts, a worktree under `.worktrees/`), counted
    /// on its own row; the total less them, and Frees not said for the
    /// whole (what they share with the rest isn't apart). One under
    /// `DiskScanner.keepMinimum` was folded by the walk into its parent:
    /// it stays counted here, under 1 MB.
    package init(_ result: DiskScanResult, classes: [String: DiskClass], tracksInside: (String) -> Bool, excluding: Set<String> = []) {
        var bytes: [DiskClass: Int64] = [:]
        var folders: [DiskClass: [(String, Int64)]] = [:]
        var paths: [DiskClass: [String]] = [:]
        let rootPath = result.root.path
        func relative(_ path: String) -> String { path.count > rootPath.count ? String(path.dropFirst(rootPath.count + 1)) : path }
        func shown(_ diskClass: DiskClass) -> DiskClass { diskClass == .state ? .source : diskClass }
        var excluded: Int64 = 0
        /// The excluded folders under `folder` (a classed one is counted
        /// whole, so they come off it here): their sizes, added to `excluded`.
        func excludedInside(_ folder: DiskFolder) -> Int64 {
            var sum: Int64 = 0
            for child in folder.children {
                if excluding.contains(child.path) {
                    sum += child.size
                } else if excluding.contains(where: { $0.hasPrefix(child.path + "/") }) {
                    sum += excludedInside(child)
                }
            }
            return sum
        }
        func visit(_ folder: DiskFolder) {
            if !excluding.isEmpty, folder !== result.root, excluding.contains(folder.path) {
                excluded += folder.size
                return
            }
            if folder !== result.root, let diskClass = classes[folder.path], diskClass != .source {
                var size = folder.size
                // A checkout left out inside a classed folder (a worktree
                // under an ignored `.worktrees/`, classed with its `.git`).
                if !excluding.isEmpty, excluding.contains(where: { $0.hasPrefix(folder.path + "/") }) {
                    let inside = excludedInside(folder)
                    excluded += inside
                    size -= inside
                }
                // State holding classed folders (`.terraform`'s providers): those apart.
                if diskClass == .state {
                    for child in folder.children where !excluding.contains(child.path) && classes[child.path].map({ $0 != .state && $0 != .source }) ?? false {
                        size -= child.size
                        visit(child)
                    }
                }
                let key = shown(diskClass)
                bytes[key, default: 0] += max(0, size)
                if key != .source { folders[key, default: []].append((relative(folder.path), size)) }
                paths[key, default: []].append(folder.path)
                return
            }
            var rest = folder.size
            for child in folder.children {
                rest -= child.size
                visit(child)
            }
            let key: DiskClass = folder === result.root || tracksInside(folder.path) ? .source : .notRecognised
            bytes[key, default: 0] += max(0, rest)
            if key == .notRecognised, folder !== result.root, rest > 0 { folders[key, default: []].append((relative(folder.path), rest)) }
        }
        visit(result.root)
        let known = result.freesKnown
        var rows: [Row] = []
        for diskClass in Self.order {
            guard let size = bytes[diskClass], size > 0 else { continue }
            let named = (folders[diskClass] ?? []).sorted { $0.1 > $1.1 }.prefix(3).map(\.0)
            var frees: Int64?
            if known, diskClass != .source, let classPaths = paths[diskClass] { frees = DiskSizes.of(classPaths, size: size, in: result.shared).frees }
            rows.append(Row(diskClass: diskClass, bytes: size, frees: frees, folders: named))
        }
        self.init(
            total: result.root.size - excluded, frees: known && excluded == 0 ? result.root.frees : nil,
            partial: result.partial, rows: rows)
    }

    /// Of the total, what a class holds: "3.2 GB of it build output".
    package func bytes(of diskClass: DiskClass) -> Int64 { rows.first { $0.diskClass == diskClass }?.bytes ?? 0 }

    /// The line a removal's question gains (design 6.3): "Frees about 3.9
    /// GB; 3.2 GB of it build output." — at least, the Trash not involved.
    package var removalLine: String {
        var words = (partial ? "Frees at least " : "Frees about ") + DiskBytes.text(frees ?? total)
        let build = bytes(of: .build)
        let deps = bytes(of: .dependencies)
        var parts: [String] = []
        if build > 0 { parts.append("\(DiskBytes.text(build)) of it build output") }
        if deps > 0 { parts.append("\(DiskBytes.text(deps)) dependencies") }
        if !parts.isEmpty { words += "; " + parts.joined(separator: ", ") }
        return words + "."
    }
}

extension DiskClassReport {
    /// Several checkouts' line together (Clean Up Merged): their Frees and
    /// build output summed — each checkout's own Frees, so clones shared
    /// between them count for none: "about", at least. nil: none read.
    package static func removalLine(_ reports: [DiskClassReport]) -> String? {
        guard !reports.isEmpty else { return nil }
        let together = DiskClassReport(
            total: reports.reduce(0) { $0 + $1.total },
            frees: reports.allSatisfy { $0.frees != nil } ? reports.reduce(0) { $0 + ($1.frees ?? 0) } : nil,
            partial: reports.contains(where: \.partial),
            rows: DiskClassReport.order.compactMap { diskClass in
                let bytes = reports.reduce(0) { $0 + $1.bytes(of: diskClass) }
                return bytes > 0 ? Row(diskClass: diskClass, bytes: bytes, frees: nil, folders: []) : nil
            })
        return together.removalLine
    }
}
