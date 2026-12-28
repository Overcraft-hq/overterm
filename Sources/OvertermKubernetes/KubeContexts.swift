import Foundation

/// Which kubeconfig files are read, in kubectl's order — and, in an
/// isolated run or a unit test, the guard that none of them is the user's.
///
/// This Mac's current context is production: a scenario or a test that
/// read `~/.kube/config` would reach it. `AppEnvironment.kubeconfigs` is
/// the one place the list is built, and it goes through `paths` below.
package enum KubeconfigSources {
    /// The files, first wins:
    /// - `overterm` (`OVERTERM_KUBECONFIG`, a scenario's fake clusters): its
    ///   files and nothing else. Guarded, never one under `~/.kube`.
    /// - guarded without it: none — no contexts, so no proxy can start.
    /// - else `kubeconfig` (the shell's `KUBECONFIG`, colon-separated, empty
    ///   entries and repeats passed over), or `~/.kube/config` when it names
    ///   none; then the setting's `extra` files, a folder giving every file
    ///   in it.
    package static func paths(
        overterm: String?, guarded: Bool, kubeconfig: String?, extra: [String], home: URL,
        fileManager: FileManager = .default
    ) -> [URL] {
        if let overterm, !overterm.trimmingCharacters(in: .whitespaces).isEmpty {
            let files = list(overterm, home: home)
            return guarded ? files.filter { !isUsersOwn($0, home: home) } : files
        }
        if guarded { return [] }
        var files = list(kubeconfig ?? "", home: home)
        if files.isEmpty { files = [home.appendingPathComponent(".kube/config")] }
        for item in extra {
            let url = expand(item.trimmingCharacters(in: .whitespaces), home: home)
            guard let url else { continue }
            var folder: ObjCBool = false
            if fileManager.fileExists(atPath: url.path, isDirectory: &folder), folder.boolValue {
                let names = (try? fileManager.contentsOfDirectory(atPath: url.path)) ?? []
                for name in names.sorted() where !name.hasPrefix(".") {
                    let file = url.appendingPathComponent(name)
                    var isFolder: ObjCBool = false
                    if fileManager.fileExists(atPath: file.path, isDirectory: &isFolder), !isFolder.boolValue { files.append(file) }
                }
            } else {
                files.append(url)
            }
        }
        var seen = Set<String>()
        return files.filter { seen.insert($0.standardizedFileURL.path).inserted }
    }

    /// A colon-separated list, as KUBECONFIG has it.
    package static func list(_ value: String, home: URL, relativeTo folder: URL? = nil) -> [URL] {
        var seen = Set<String>()
        return value.split(separator: ":").compactMap { expand(String($0).trimmingCharacters(in: .whitespaces), home: home, relativeTo: folder) }
            .filter { seen.insert($0.standardizedFileURL.path).inserted }
    }

    /// `~`, `$HOME` and `${HOME}` (and what follows them) against `home`; a
    /// relative path against `folder` — a command's own folder, for a
    /// `--kubeconfig ./prod.yaml` a pane ran — and without one passed over:
    /// an app has nothing to be relative to.
    package static func expand(_ path: String, home: URL, relativeTo folder: URL? = nil) -> URL? {
        if path.isEmpty { return nil }
        for prefix in ["~", "$HOME", "${HOME}"] {
            if path == prefix { return home }
            if path.hasPrefix(prefix + "/") { return home.appendingPathComponent(String(path.dropFirst(prefix.count + 1))) }
        }
        if path.hasPrefix("/") { return URL(fileURLWithPath: path) }
        guard let folder else { return nil }
        return folder.appendingPathComponent(path).standardizedFileURL
    }

    /// Whether `url` is in the user's own `~/.kube` (its config, its other
    /// files), symlinks followed.
    package static func isUsersOwn(_ url: URL, home: URL) -> Bool {
        let kube = home.appendingPathComponent(".kube", isDirectory: true).resolvingSymlinksInPath().standardizedFileURL.path
        let path = url.resolvingSymlinksInPath().standardizedFileURL.path
        return path == kube || path.hasPrefix(kube + "/")
    }
}

/// A context, its cluster and user resolved, as the pickers and the page show it.
package struct KubeContext: Identifiable, Equatable, Sendable {
    package let name: String
    package let cluster: String
    /// The cluster's server; nil when the kubeconfig has no such cluster.
    package let server: String?
    package let namespace: String?
    package let user: String
    /// Nil when the kubeconfig has no such user.
    package let auth: KubeAuth?
    /// The file that named it first.
    package let file: URL?
    package let contextClass: KubeContextClass
    package let settings: KubeContextSettings
    /// The files its cluster and its user are of, which needn't be its own.
    package let clusterFile: URL?
    package let userFile: URL?

    package init(
        name: String, cluster: String, server: String?, namespace: String?, user: String, auth: KubeAuth?, file: URL?, contextClass: KubeContextClass, settings: KubeContextSettings,
        clusterFile: URL? = nil, userFile: URL? = nil
    ) {
        self.clusterFile = clusterFile
        self.userFile = userFile
        self.name = name
        self.cluster = cluster
        self.server = server
        self.namespace = namespace
        self.user = user
        self.auth = auth
        self.file = file
        self.contextClass = contextClass
        self.settings = settings
    }

    package var id: String { name }
    /// Where all that a kubectl takes for it stands: with one of these gone,
    /// another file's cluster or user of the same name takes its place.
    package var origin: [URL?] { [file, clusterFile, userFile].map { $0?.standardizedFileURL } }
    package var displayName: String { settings.displayName ?? name }
    package var isProduction: Bool { contextClass == .production }
    /// Whether Overterm may change objects here: its `writable` flag, yes
    /// unless it says no, whatever the class. Nothing else decides it.
    package var isWritable: Bool { KubeClassifier.isWritable(contextClass, flag: settings.writable) }
}

/// Every context of the kubeconfig files, merged in kubectl's order.
package struct KubeContextList: Equatable, Sendable {
    package var contexts: [KubeContext] = []
    /// kubectl's current context; Overterm never changes it.
    package var current: String?
    /// The files that were read.
    package var files: [URL] = []
    /// What couldn't be read, by file — never a value from one.
    package var problems: [String] = []
    /// The files `problems` are about, by path: which file is broken is
    /// matched on this, never on the words (`/work/config` isn't
    /// `/work/config backup.yaml`).
    package var problemFiles: [String] = []

    package init(contexts: [KubeContext] = [], current: String? = nil, files: [URL] = [], problems: [String] = []) {
        self.contexts = contexts
        self.current = current
        self.files = files
        self.problems = problems
    }

    package func context(named name: String) -> KubeContext? { contexts.first { $0.name == name } }

    /// The contexts of `configs` (already read, first file first), each
    /// with its class and settings.
    package static func resolve(_ configs: [Kubeconfig], settings: [String: KubeContextSettings]) -> KubeContextList {
        let merged = Kubeconfig.merged(configs)
        let clusters = Dictionary(merged.clusters.map { ($0.name, $0) }, uniquingKeysWith: { first, _ in first })
        let users = Dictionary(merged.users.map { ($0.name, $0) }, uniquingKeysWith: { first, _ in first })
        var list = KubeContextList(current: merged.currentContext)
        for context in merged.contexts {
            let own = settings[context.name] ?? KubeContextSettings()
            list.contexts.append(
                KubeContext(
                    name: context.name, cluster: context.cluster, server: clusters[context.cluster]?.server,
                    namespace: context.namespace, user: context.user, auth: users[context.user]?.auth, file: context.file,
                    contextClass: KubeClassifier.classify(context: context.name, set: own.contextClass),
                    settings: own, clusterFile: clusters[context.cluster]?.file, userFile: users[context.user]?.file))
        }
        return list
    }

    /// Reads `files` (missing ones passed over, as kubectl does). Blocking:
    /// off the main thread. `guarded` refuses any file under `~/.kube` a
    /// second time, whoever built the list.
    package static func load(
        files: [URL], settings: [String: KubeContextSettings], guarded: Bool,
        home: URL = FileManager.default.homeDirectoryForCurrentUser
    ) -> KubeContextList {
        var configs: [Kubeconfig] = []
        var read: [URL] = []
        var problems: [String] = []
        var problemFiles: [String] = []
        for file in files {
            if guarded, KubeconfigSources.isUsersOwn(file, home: home) {
                problems.append("\(file.path) is the user's own kubeconfig; an isolated run never reads it.")
                problemFiles.append(file.path)
                continue
            }
            switch Self.read(file) {
            case .missing: continue
            case .unreadable:
                problems.append("\(file.path) couldn't be read.")
                problemFiles.append(file.path)
            case .another:
                problems.append("\(file.path) isn't a kubeconfig Overterm can read.")
                problemFiles.append(file.path)
            case .kubeconfig(let config):
                configs.append(config)
                read.append(file)
            }
        }
        var list = resolve(configs, settings: settings)
        list.files = read
        list.problems = problems
        list.problemFiles = problemFiles
        return list
    }

    private enum Read {
        case missing, unreadable, another
        case kubeconfig(Kubeconfig)
    }

    private static func read(_ file: URL) -> Read {
        guard FileManager.default.fileExists(atPath: file.path) else { return .missing }
        guard let size = (try? file.resourceValues(forKeys: [.fileSizeKey]))?.fileSize, size <= maxFileSize,
            let data = try? Data(contentsOf: file)
        else { return .unreadable }
        return Kubeconfig.parse(String(decoding: data, as: UTF8.self), file: file).map(Read.kubeconfig) ?? .another
    }

    /// Those of `files` that kubectl is given: with one in its `KUBECONFIG`
    /// that is broken, or no kubeconfig at all, it reads none of them. A
    /// missing one it passes over. Guarded, one under `~/.kube` isn't
    /// opened: it is left for the check that refuses it. Blocking.
    package static func forKubectl(
        _ files: [URL], guarded: Bool, home: URL = FileManager.default.homeDirectoryForCurrentUser
    ) -> [URL] {
        files.filter { file in
            if guarded, KubeconfigSources.isUsersOwn(file, home: home) { return true }
            return switch read(file) {
            case .missing, .kubeconfig: true
            case .unreadable, .another: false
            }
        }
    }

    /// Why a kubectl given `files` isn't started for `context`, or nil: with
    /// a file of its own out of them — broken since it was picked — the next
    /// file's cluster or user of that name is another, with other rights.
    /// Blocking.
    package static func moved(
        _ context: KubeContext, in files: [URL], guarded: Bool, home: URL = FileManager.default.homeDirectoryForCurrentUser
    ) -> String? {
        guard context.origin.contains(where: { $0 != nil }) else { return nil }
        let now = load(files: files, settings: [:], guarded: guarded, home: home).context(named: context.name)
        // What wasn't known when it was picked can't have moved.
        let isSame = zip(context.origin, now?.origin ?? [nil, nil, nil]).allSatisfy { $0 == nil || $0 == $1 }
        return isSame ? nil : movedWords(context.name)
    }

    package static func movedWords(_ name: String) -> String {
        "The kubeconfig files changed: \(name) isn't the cluster and user you picked any more, or one of its files can't be read. Look at it on the Kubernetes page, then pick it again."
    }

    /// The contexts this run may see: `AppEnvironment.kubeconfigs`' files,
    /// with the setting's extras. Blocking: off the main thread.
    package static func fromEnvironment(extra: [String], settings: [String: KubeContextSettings]) -> KubeContextList {
        load(files: AppEnvironment.kubeconfigs(extra: extra), settings: settings, guarded: AppEnvironment.guardsKubeconfig)
    }

    /// Larger than any kubeconfig: a file past it isn't one.
    package static let maxFileSize = 16 << 20
}
