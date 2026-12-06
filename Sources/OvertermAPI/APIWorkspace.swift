import AppKit
import Combine

/// The API client of a window: the Bruno collections in the checkout the
/// selected tab shows, the one picked and its environment, what has been
/// sent and what came back. The sidebar's API panel and every request
/// open in the editor read it.
///
/// It reads the disk only while its panel is on screen or a request is
/// open (CLAUDE.md: a panel reads nothing while it is not the one on screen).
@MainActor
package final class APIWorkspace: ObservableObject {
    @Published package private(set) var root: URL?
    @Published package private(set) var collections: [BrunoCollection] = []
    @Published package var selectedRoot: URL? {
        didSet { if selectedRoot != oldValue { loadEnvironment() } }
    }
    /// The environment picked for the selected collection; nil for none.
    @Published package var environmentName: String? {
        didSet {
            guard environmentName != oldValue, let collection else { return }
            AppEnvironment.defaults.set(environmentName, forKey: Self.environmentKey(collection.root))
        }
    }
    @Published package private(set) var isLoading = false
    /// The last result of each request file, for the view that shows it.
    @Published package private(set) var results: [URL: APIExecution.Result] = [:]
    /// Each request's responses this session, newest first (API-G3):
    /// memory only, `APIHistory.perRequest` a request, bodies cut.
    package private(set) var responseHistory: [URL: [APIHistoryEntry]] = [:]
    /// Requests in flight, by file.
    @Published package private(set) var sending: Set<URL> = []
    /// GraphQL schemas, by the endpoint they were read from: kept for the
    /// session, read again on Refresh.
    @Published package private(set) var graphQLSchemas: [String: GraphQLSchemaState] = [:]
    /// gRPC: each source's services and methods, each request's last call.
    @Published package var grpcSchemas: [String: GRPCSchemaState] = [:]
    @Published package var grpcResults: [URL: GRPCResult] = [:]
    package var grpcTasks: [URL: Task<Void, Never>] = [:]
    /// The MCP servers the panel lists, and the one inspected.
    package let mcp = MCPInspector.make()
    @Published package var search = ""
    /// Specs, collections and servers to import from (APIDiscovery).
    @Published package private(set) var discovered: [APIDiscovery.Source] = []
    /// The APIs Kubernetes forwards serve (`KubeForwards.openAPI`): offered
    /// whichever checkout shows — the window keeps them.
    @Published package var forwardSources: [APIDiscovery.Source] = []
    /// What the panel offers to import: what was found here, then the forwards'.
    package var importable: [APIDiscovery.Source] {
        discovered + forwardSources.filter { source in !discovered.contains { $0.id == source.id } }
    }
    /// What the last import had to say (a cookie scheme sent as a header,
    /// no server named…): a strip in the panel until it is dismissed —
    /// an alert stopped the work to say it. Nil for none.
    @Published package var importNotice: ImportNotice?
    /// The tree's open folders, by path; a collection's first level starts
    /// open (`seedTree`). Kept here, not in the view, for the keyboard.
    @Published package var treeExpanded: Set<String> = []
    /// The collections whose first level was opened once already.
    package var treeSeeded: Set<String> = []
    /// The row picked — by a click or the keyboard (API-U1).
    @Published package var treeSelection: String?
    /// Gives the sidebar the keyboard — the window's, as Files' and Overgit's.
    package var takeKeyboard: () -> Void = {}
    /// The ports the selected tab listens on — the window answers.
    package var ports: () -> [Int] = { [] }

    package var visible = false {
        didSet { if visible && !oldValue { reload() } }
    }

    /// The last collection or folder run, for the right-hand pane.
    package let runner = APIRunner()
    package let secrets: APISecretStore
    /// Told after secrets were changed here (the Secrets sheet, a value
    /// moved to the keychain): an environment's table reads them again.
    package let secretsChanged = PassthroughSubject<Void, Never>()
    /// The hosts each collection lets through unchecked (API-U7).
    package let tls: APITLSExceptions
    package let scripts: APIScriptRuntime
    /// What runs leave behind for the next — runtime variables, setEnvVar
    /// values, cookies — shared by every workspace of the window (APISession).
    package let session: APISession
    private var tasks: [URL: Task<Void, Never>] = [:]
    private var loadGeneration = 0

    /// My Requests' folder; nil for none (tests, an agent's checkout).
    package let personalRoot: URL?

    package init(
        secrets: APISecretStore = AppEnvironment.makeSecretStore(), scripts: APIScriptRuntime = .shared,
        personalRoot: URL? = APIWorkspace.defaultPersonalRoot, session: APISession = APISession(), tls: APITLSExceptions? = nil
    ) {
        self.tls = tls ?? .shared
        self.session = session
        self.secrets = secrets
        self.scripts = scripts
        self.personalRoot = personalRoot
    }

    package var collection: BrunoCollection? {
        collections.first { $0.root.standardizedFileURL == selectedRoot?.standardizedFileURL } ?? collections.first
    }

    /// Collections of requests open from another checkout than the one
    /// shown (the tab changed under them), read when they were sent.
    private var elsewhere: [BrunoCollection] = []

    /// The collection a file is in, by path.
    package func collection(containing url: URL) -> BrunoCollection? {
        let path = Self.canonicalPath(place(of: url))
        return (collections + elsewhere).filter { path.hasPrefix(Self.canonicalPath($0.root) + "/") }
            .max { $0.root.path.count < $1.root.path.count }
    }

    /// A path to compare by. standardizedFileURL takes /private off /var
    /// only for a path that exists, so a file not written yet (an agent's
    /// one-off request) is standardized by its folder.
    package nonisolated static func canonicalPath(_ url: URL) -> String {
        if FileManager.default.fileExists(atPath: url.path) { return url.standardizedFileURL.path }
        return url.deletingLastPathComponent().standardizedFileURL.path + "/" + url.lastPathComponent
    }

    private static func environmentKey(_ root: URL) -> String { "api.environment." + root.standardizedFileURL.path }

    // MARK: Loading

    /// The checkout the window shows now.
    package func setRoot(_ url: URL?) {
        guard url?.standardizedFileURL != root?.standardizedFileURL else { return }
        root = url
        collections = []
        discovered = []
        // The notes were of an import into the checkout left behind.
        importNotice = nil
        // What was read belongs to the checkout it was read for: coming back
        // to that one, it is read again (an agent found nothing otherwise).
        loadedRoot = nil
        if visible { reload() }
        mcp.reload(checkout: url)
    }

    // MARK: My Requests

    /// Requests of your own, as Postman keeps them: a Bruno collection in
    /// Overterm's own folder, not the checkout's — there whatever the
    /// checkout has, nothing committed. Agents aren't shown it.
    package nonisolated static var defaultPersonalRoot: URL {
        AppEnvironment.supportDirectory.appendingPathComponent("api/My Requests", isDirectory: true)
    }

    /// The personal collection at `root`, made the first time it is asked for.
    package nonisolated static func personalCollection(at root: URL) -> BrunoCollection? {
        let config = root.appendingPathComponent(BrunoCollection.configName)
        if !FileManager.default.fileExists(atPath: config.path) {
            let environments = root.appendingPathComponent("environments", isDirectory: true)
            try? FileManager.default.createDirectory(at: environments, withIntermediateDirectories: true)
            let json: [String: Any] = ["version": "1", "name": "My Requests", "type": "collection", "ignore": ["node_modules", ".git"]]
            try? JSONSerialization.data(withJSONObject: json, options: [.prettyPrinted, .sortedKeys]).write(to: config)
            var local = BruFile()
            local.variables = [BruPair(key: "baseUrl", value: "http://localhost:3000")]
            try? local.text.write(to: environments.appendingPathComponent("Local.bru"), atomically: true, encoding: .utf8)
        }
        var collection = BrunoCollection.load(root)
        collection?.isPersonal = true
        return collection
    }

    /// The checkout's collections, and yours after them: My Requests, and
    /// every other collection made beside it in Overterm's folder.
    package nonisolated static func loadAll(in root: URL, personal: URL?) -> [BrunoCollection] {
        // Anything in the personal folder is yours, even when the checkout
        // holds it (a home folder opened as one).
        let personalParent = personal.map { $0.deletingLastPathComponent().standardizedFileURL.path + "/" }
        let checkout = BrunoCollection.find(in: root)
            .filter { found in personalParent.map { !(found.standardizedFileURL.path + "/").hasPrefix($0) } ?? true }
            .compactMap(BrunoCollection.load)
        let mine = [personal.flatMap(personalCollection(at:))].compactMap { $0 } + (personal.map(otherPersonalCollections(beside:)) ?? [])
        return checkout + mine
    }

    /// Personal collections other than My Requests: the folders beside it
    /// with a bruno.json, by name.
    package nonisolated static func otherPersonalCollections(beside myRequests: URL) -> [BrunoCollection] {
        let parent = myRequests.deletingLastPathComponent()
        let folders = (try? FileManager.default.contentsOfDirectory(at: parent, includingPropertiesForKeys: nil)) ?? []
        return
            folders
            .filter { $0.standardizedFileURL.path != myRequests.standardizedFileURL.path }
            .filter { FileManager.default.fileExists(atPath: $0.appendingPathComponent(BrunoCollection.configName).path) }
            .compactMap { folder -> BrunoCollection? in
                var collection = BrunoCollection.load(folder)
                collection?.isPersonal = true
                return collection
            }
            .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    /// The checkout's own: what agents, imports and the runner's bru see.
    package var checkoutCollections: [BrunoCollection] { collections.filter { !$0.isPersonal } }

    /// Picked when nothing else is: the checkout's first, else yours.
    private func defaultRoot(_ found: [BrunoCollection]) -> URL? {
        (found.first { !$0.isPersonal } ?? found.first)?.root
    }

    /// Finds the collections again and reads them — off the main thread.
    package func reload() {
        mcp.reload(checkout: root)
        guard let root else {
            collections = []
            return
        }
        loadGeneration += 1
        let generation = loadGeneration
        isLoading = true
        let personal = personalRoot
        Task.detached(priority: .userInitiated) {
            let found = Self.loadAll(in: root, personal: personal)
            await MainActor.run { [weak self] in
                guard let self, generation == self.loadGeneration else { return }
                self.loadedRoot = root
                self.collections = found
                self.isLoading = false
                if self.selectedRoot == nil || !found.contains(where: { $0.root.standardizedFileURL == self.selectedRoot?.standardizedFileURL }) {
                    self.selectedRoot = self.defaultRoot(found)
                }
                self.loadEnvironment()
                self.discover()
            }
        }
    }

    /// Reads the collections now, on this thread — for an agent's call,
    /// which needs them before it can answer. The walk is bounded.
    package func loadNow() {
        guard let root else { return }
        apply(Self.loadAll(in: root, personal: personalRoot), for: root)
    }

    /// What a load found, whichever way it was read. Any read in flight is
    /// superseded — and the panel told it is done, so it doesn't spin on.
    private func apply(_ found: [BrunoCollection], for root: URL) {
        loadGeneration += 1
        loadedRoot = root
        collections = found
        isLoading = false
        if selectedRoot == nil || !found.contains(where: { $0.root.standardizedFileURL == selectedRoot?.standardizedFileURL }) {
            selectedRoot = defaultRoot(found)
        }
        loadEnvironment()
        if visible { discover() }
    }

    /// A request opened or sent while the panel was never shown (from
    /// Files, say): its collection is read now, so its environment, auth,
    /// headers and scripts apply. Only for a file in the checkout, and
    /// only when it isn't known yet — the panel still reads nothing idle.
    package func ensureLoaded(for url: URL) {
        // A draft's collection is where it will be saved, not where it sits.
        let url = place(of: url)
        guard collection(containing: url) == nil else { return }
        // The checkout is read once; a .bru no collection holds (an example
        // in the docs) isn't a reason to walk it again on every send.
        if let root, Self.canonicalPath(url).hasPrefix(Self.canonicalPath(root) + "/"),
            loadedRoot?.standardizedFileURL != root.standardizedFileURL
        {
            loadNow()
            if collection(containing: url) != nil { return }
        }
        // Not this checkout's: the nearest bruno.json above it. Bounded, and
        // stopped at the top — never a walk up past "/" (CLAUDE.md).
        var folder = url.deletingLastPathComponent()
        for _ in 0..<32 {
            guard folder.pathComponents.count > 1 else { return }
            if FileManager.default.fileExists(atPath: folder.appendingPathComponent(BrunoCollection.configName).path) {
                if let found = BrunoCollection.load(folder) {
                    elsewhere.removeAll { $0.root.standardizedFileURL == found.root.standardizedFileURL }
                    elsewhere.append(found)
                }
                return
            }
            folder = folder.deletingLastPathComponent()
        }
    }

    /// The checkout the collections were last read for.
    package private(set) var loadedRoot: URL?

    /// Reads the collections off the main thread unless they have been
    /// read for this checkout already — an agent's call waits on it; the
    /// walk lists every folder four down, too many in a monorepo to do on
    /// the main thread each time.
    package func loadIfNeeded() async {
        guard let root, loadedRoot?.standardizedFileURL != root.standardizedFileURL else { return }
        let personal = personalRoot
        let found = await Task.detached(priority: .userInitiated) { Self.loadAll(in: root, personal: personal) }.value
        guard self.root?.standardizedFileURL == root.standardizedFileURL else { return }
        apply(found, for: root)
    }

    private func loadEnvironment() {
        guard let collection else { return }
        let saved = AppEnvironment.defaults.string(forKey: Self.environmentKey(collection.root))
        let names = collection.environments.map(\.name)
        let pick = saved.flatMap { names.contains($0) ? $0 : nil }
        if environmentName != pick { environmentName = pick }
    }

    /// Looks for what could be imported: files in the checkout, and —
    /// if Settings allows — an API the selected tab serves.
    package func discover() {
        guard let root else { return }
        let ports = Settings.shared.apiDiscoverServers ? ports() : []
        Task { [weak self] in
            let sources = await APIDiscovery.find(in: root, ports: ports, probe: !ports.isEmpty)
            guard let self, self.root == root else { return }
            self.discovered = sources
        }
    }

    // MARK: Importing

    /// An import's notes, as the panel's strip says them.
    package struct ImportNotice: Equatable {
        /// What was imported, by its own name.
        package let name: String
        /// The notes, each once (`Imported.summary`).
        package let summary: String
    }

    package struct Imported {
        /// The collection, or the folder in it, that was written.
        package let folder: URL
        /// Its first request, to open.
        package let firstRequest: URL?
        package let notes: [String]

        /// The notes as the sheet says them: each once, in the order they
        /// came, with how many requests it was said of — an OpenAPI file's
        /// cookie scheme on every operation was the same line 40 times.
        package var summary: String {
            var order: [String] = []
            var counts: [String: Int] = [:]
            for note in notes {
                if counts[note] == nil { order.append(note) }
                counts[note, default: 0] += 1
            }
            return order.map { note in
                let count = counts[note] ?? 1
                return "• " + note + (count > 1 ? " (×\(count))" : "")
            }.joined(separator: "\n")
        }
    }

    /// Where an import goes.
    package enum Destination {
        /// The collection picked in the panel — a personal one too: a file
        /// you import, into My Requests if that is where you are.
        case picked
        /// The checkout's: its own API, found in it, is the checkout's.
        case checkout
    }

    /// Writes `imported` as a folder of its destination's collection; with
    /// none, as a collection of its own in the checkout's `bruno/`.
    /// Imported with My Requests picked, a Postman export went into the
    /// checkout's collection whatever was picked.
    package func write(_ imported: APIImport, into destination: Destination = .picked) throws -> Imported {
        guard let root else { throw FileError.exists("No checkout") }
        let folder: URL
        let target =
            switch destination {
            case .picked: collection ?? checkoutCollections.first
            case .checkout: checkoutCollections.first
            }
        var notes = imported.notes
        if let collection = target {
            notes += imported.environmentConflicts(in: collection.root)
            folder = try imported.writeFolder(in: collection.root)
        } else {
            let preferred = root.appendingPathComponent("bruno", isDirectory: true)
            let target =
                FileManager.default.fileExists(atPath: preferred.path)
                ? APIImport.unique(root.appendingPathComponent("bruno-" + Self.fileName(imported.name), isDirectory: true), isFolder: true)
                : preferred
            folder = try imported.writeCollection(at: target)
            selectedRoot = folder
            if !imported.environments.isEmpty {
                AppEnvironment.defaults.set(imported.environments[0].name, forKey: Self.environmentKey(folder))
            }
        }
        reload()
        let first =
            BrunoCollection.load(target?.root ?? folder).flatMap { $0.item(at: folder)?.allRequests.first?.url }
            ?? Self.firstRequest(in: folder)
        let written = Imported(folder: folder, firstRequest: first, notes: notes)
        importNotice = notes.isEmpty ? nil : ImportNotice(name: imported.name, summary: written.summary)
        return written
    }

    private static func firstRequest(in folder: URL) -> URL? {
        let enumerator = FileManager.default.enumerator(at: folder, includingPropertiesForKeys: nil)
        while let url = enumerator?.nextObject() as? URL {
            if url.pathExtension == "bru", !["folder.bru", "collection.bru"].contains(url.lastPathComponent),
                !url.path.contains("/environments/")
            {
                return url
            }
        }
        return nil
    }

    package func importSource(_ source: APIDiscovery.Source) async throws -> Imported {
        switch source {
        // Found in the checkout or served by it: the checkout's API.
        case .file(let url, _):
            return try write(try APIImport.read(url), into: .checkout)
        case .server(let base, let spec, _):
            let (data, _) = try await URLSession.shared.data(from: spec)
            guard let document = APIImport.parseDocument(data) else { throw APIImport.Problem.unreadable(spec.absoluteString) }
            return try write(try OpenAPIImporter.make(document, baseURL: base.absoluteString), into: .checkout)
        }
    }

    /// A request from a cURL command, in the collection picked — My
    /// Requests when the checkout has none, so nothing lands in the repo
    /// unasked; its file.
    package func importCurl(_ command: String) throws -> URL {
        var file = try CurlParser.parse(command)
        if collection == nil, let personal = personalRoot.flatMap(Self.personalCollection(at:)) {
            collections.append(personal)
            selectedRoot = personal.root
        }
        guard let collection else { throw FileError.exists("No collection") }
        file.seq = (collection.tree.children?.compactMap(\.seq).max() ?? 0) + 1
        let target = APIImport.unique(collection.root.appendingPathComponent(Self.fileName(file.name) + ".bru"), isFolder: false)
        try file.text.write(to: target, atomically: true, encoding: .utf8)
        reload()
        return target
    }

    // MARK: Environments

    package func environmentFile(_ name: String?, in collection: BrunoCollection) -> BruFile? {
        guard let name, let ref = collection.environments.first(where: { $0.name == name }) else { return nil }
        return (try? String(contentsOf: ref.url, encoding: .utf8)).map(BruFile.init(parsing:))
    }

    /// The environment's variables, its secrets filled in from the store,
    /// and what scripts set on it this run.
    /// - Parameter includeSecrets: false for a request an agent wrote
    ///   itself — it names the host, so a secret could leave with it.
    package func environmentValues(_ collection: BrunoCollection, name: String?, includeSecrets: Bool = true) -> [String: String] {
        guard let name, let file = environmentFile(name, in: collection) else { return [:] }
        var values = APIVariables.map(file.variables)
        for secret in file.secretNames {
            values[secret] = includeSecrets ? secrets.value(collection: collection.root, environment: name, name: secret) ?? values[secret] ?? "" : nil
        }
        values.merge(session.environmentOverrides[collection.root.path + "|" + name] ?? [:]) { $1 }
        // After the overrides: a secret a script set with bru.setEnvVar is
        // still a secret, not to be filled into an agent's one-off request.
        if !includeSecrets { for secret in file.secretNames { values[secret] = nil } }
        return values
    }

    /// Saves an environment's secrets: the names into its file's
    /// `vars:secret` (and out of its `vars`, so no value stays committed),
    /// the values into the keychain.
    package func saveSecrets(_ names: [String], values: [String: String], environment: String, in collection: BrunoCollection) throws {
        guard let ref = collection.environments.first(where: { $0.name == environment }) else { return }
        var file = BruFile(parsing: try String(contentsOf: ref.url, encoding: .utf8))
        let before = file.secretNames
        file.secretNames = names
        // A plain variable whose item is now a secret's leaves `vars`; a
        // switched-off `~token:` line is no `token` secret, and stays.
        file.variables = file.variables.filter { !names.contains(($0.enabled ? "" : "~") + $0.key) }
        try file.text.write(to: ref.url, atomically: true, encoding: .utf8)
        for name in Set(before + names) {
            secrets.set(names.contains(name) ? values[name] : nil, collection: collection.root, environment: environment, name: name)
        }
        objectWillChange.send()
        secretsChanged.send()
    }

    /// Keeps `value` as the environment's secret `name` — the name listed
    /// under its `vars:secret`, the value in the keychain — the other
    /// secrets' values kept as they are. Returns the name used: `name`, or
    /// `name2`, `name3`… when the environment already has a variable or a
    /// secret of that name holding something else — or something that
    /// wins over the environment would: what a script set on it this run,
    /// a runtime variable, or `shadowing`.
    /// - Parameter shadowing: the request's own and its folders'
    ///   `vars:pre-request`, which win over the environment too: a name
    ///   one of them holds would send their value, not this one.
    @discardableResult
    package func addSecret(
        _ name: String, value: String, environment: String, in collection: BrunoCollection, shadowing: [String: String] = [:]
    ) throws -> String {
        guard let file = environmentFile(environment, in: collection) else { throw SecretError.noEnvironment(environment) }
        let plain = APIVariables.map(file.variables)
        // What a request would see over the environment's own value
        // (environmentValues, APIVariables.merged).
        var above = session.environmentOverrides[collection.root.path + "|" + environment] ?? [:]
        above.merge(shadowing) { $1 }
        above.merge(runtimeVariables(collection)) { $1 }
        func stored(_ name: String) -> String? { secrets.value(collection: collection.root, environment: environment, name: name) }
        func free(_ candidate: String) -> Bool {
            if let winning = above[candidate], winning != value { return false }
            if file.secretNames.contains(candidate) {
                // Declared but empty, or already this value: it is this one.
                let current = stored(candidate) ?? ""
                return current.isEmpty || current == value
            }
            return plain[candidate].map { $0 == value } ?? true
        }
        var chosen = name
        var number = 2
        while !free(chosen), number < 100 {
            chosen = name + String(number)
            number += 1
        }
        guard free(chosen) else { throw SecretError.noName(name) }
        // The keychain first, read back: a store that refused (SecItemAdd
        // says nothing to `set`) leaves the file unchanged and the literal
        // where it was, rather than a secret that resolves to nothing.
        secrets.set(value, collection: collection.root, environment: environment, name: chosen)
        guard stored(chosen) == value else { throw SecretError.notStored(chosen) }
        var values: [String: String] = [:]
        for existing in file.secretNames { values[existing] = stored(existing) }
        values[chosen] = value
        let names = file.secretNames.contains(chosen) ? file.secretNames : file.secretNames + [chosen]
        try saveSecrets(names, values: values, environment: environment, in: collection)
        guard stored(chosen) == value else { throw SecretError.notStored(chosen) }
        return chosen
    }

    package enum SecretError: LocalizedError {
        case noEnvironment(String)
        case noName(String)
        case notStored(String)
        package var errorDescription: String? {
            switch self {
            case .noEnvironment(let name): "The environment “\(name)” isn't there any more."
            case .noName(let name): "Every name from {{\(name)}} to {{\(name)99}} is taken in this environment."
            case .notStored(let name): "The keychain didn't keep {{\(name)}}'s value, so the value stays where it was."
            }
        }
    }

    /// Hands a request and what came back to an agent — the window answers.
    package var askAgent: ((String, URL?) -> Void)?

    package func runtimeVariables(_ collection: BrunoCollection) -> [String: String] { session.runtime[collection.root] ?? [:] }

    /// Every secret value the checkout's collections could fill in — each
    /// environment's, from the keychain and as scripts set them — to keep
    /// out of what agents are told, whichever environment a run used.
    package func allSecretValues() -> [String] {
        checkoutCollections.flatMap { collection in
            collection.environments.flatMap { ref -> [String] in
                guard let file = environmentFile(ref.name, in: collection) else { return [] }
                let overrides = session.environmentOverrides[collection.root.path + "|" + ref.name] ?? [:]
                return file.secretNames.flatMap { name in
                    [secrets.value(collection: collection.root, environment: ref.name, name: name), overrides[name]].compactMap { $0 }
                }
            }
        }
    }

    package func clearRuntimeVariables() {
        guard let collection else { return }
        session.runtime[collection.root] = [:]
        session.runtimeJSON[collection.root] = [:]
        objectWillChange.send()
    }

    // MARK: Cookies (API-G6)

    /// The cookies a collection's requests have been given this session,
    /// by domain then name — what its next requests send back.
    package func cookies(for root: URL?) -> [HTTPCookie] {
        client(for: root).cookies.sorted { ($0.domain, $0.name) < ($1.domain, $1.name) }
    }

    package func deleteCookie(_ cookie: HTTPCookie, for root: URL?) {
        client(for: root).deleteCookie(cookie)
        objectWillChange.send()
    }

    package func clearCookies(for root: URL?) {
        client(for: root).clearCookies()
        objectWillChange.send()
    }

    package func client(for root: URL?) -> APIClient {
        let key = root ?? URL(fileURLWithPath: "/")
        if let client = session.clients[key] { return client }
        let client = APIClient()
        session.clients[key] = client
        return client
    }

    // MARK: Sending

    /// The app's: Settings ▸ API Client.
    package var options: APIClient.Options {
        APIClient.Options(
            timeout: TimeInterval(Settings.shared.apiTimeout), followRedirects: Settings.shared.apiFollowRedirects,
            verifyTLS: Settings.shared.apiVerifyTLS)
    }

    /// A request's: its own `settings` block's timeout and redirects over
    /// the app's, and the hosts its collection lets through unchecked.
    package func requestOptions(for file: BruFile, collection root: URL?) -> APIClient.Options {
        var options = self.options
        if let timeout = file.requestTimeout { options.timeout = TimeInterval(timeout) / 1000 }
        if let follow = file.followsRedirects { options.followRedirects = follow }
        options.unverifiedHosts = tls.relaxed(in: root)
        return options
    }

    /// Which environment a run uses. Spelled out, because nil meant two
    /// things — "the panel's" and "none" — and the difference sent requests
    /// to the wrong server: an agent's or a run's choice is always fixed.
    package enum EnvironmentChoice: Equatable, Sendable {
        /// What the panel has picked for the request's collection, now.
        case panel
        case none
        case named(String)

        /// The environment named; nil for the panel's or none.
        package var name: String? {
            if case .named(let name) = self { return name }
            return nil
        }
    }

    /// The environment picked for `collection`: the panel's pick for the
    /// one it shows, else the pick it was left with last.
    package func pickedEnvironment(for collection: BrunoCollection) -> String? {
        let name =
            collection.root.standardizedFileURL == self.collection?.root.standardizedFileURL
            ? environmentName : AppEnvironment.defaults.string(forKey: Self.environmentKey(collection.root))
        return name.flatMap { name in collection.environments.contains { $0.name == name } ? name : nil }
    }

    /// Picks `name` (nil: none) for `collection` — the panel's pick when
    /// it is the collection the panel shows, else the one it will open
    /// with: a request's chip may be of another collection than the panel's.
    package func pickEnvironment(_ name: String?, for collection: BrunoCollection) {
        if collection.root.standardizedFileURL == self.collection?.root.standardizedFileURL {
            environmentName = name
        } else {
            AppEnvironment.defaults.set(name, forKey: Self.environmentKey(collection.root))
        }
        environmentPicked.send()
    }

    /// Any pick, in the panel or a request's chip, of any collection: what
    /// a request open in the editor redraws and resolves again on.
    package let environmentPicked = PassthroughSubject<Void, Never>()

    /// What the environment menu, the panel's and a request's chip, asks
    /// the window for: open a file, name a new one, its secrets. Nil
    /// without a window (tests).
    package var actions: APIActions?

    /// The choice made fixed: what `.panel` means now.
    package func fixed(_ choice: EnvironmentChoice, for collection: BrunoCollection) -> EnvironmentChoice {
        guard choice == .panel else { return choice }
        return pickedEnvironment(for: collection).map(EnvironmentChoice.named) ?? .none
    }

    /// Everything a request file needs to be run, read now.
    /// - Parameter environment: fixed for this run (an agent's, the
    ///   runner's); the panel's pick for `.panel`. Never changes the pick.
    package func setup(for url: URL?, file: BruFile, environment choice: EnvironmentChoice = .panel, includeSecrets: Bool = true)
        -> APIExecution.Setup
    {
        var setup = APIExecution.Setup(file: file)
        setup.requestName = file.name
        setup.options = requestOptions(for: file, collection: nil)
        var processEnv = ProcessInfo.processInfo.environment
        if let url { ensureLoaded(for: url) }
        if let url, let collection = collection(containing: url) {
            setup.options = requestOptions(for: file, collection: collection.root)
            setup.collectionName = collection.name
            setup.collectionRoot = collection.root
            setup.collectionFile = collection.collectionFile
            // A draft runs as if it were already where it will be saved.
            setup.folderFiles = collection.folders(containing: place(of: url)).compactMap(BrunoCollection.folderFile)
            setup.scriptFlow = collection.scriptFlow
            let environment: String? =
                switch fixed(choice, for: collection) {
                case .named(let name): collection.environments.contains { $0.name == name } ? name : nil
                default: nil
                }
            setup.environmentName = environment
            setup.environment = environmentValues(collection, name: environment, includeSecrets: includeSecrets)
            setup.runtime = runtimeVariables(collection)
            setup.runtimeJSON = session.runtimeJSON[collection.root] ?? [:]
            if !includeSecrets {
                // A secret copied into a runtime variable (bru.setVar("t",
                // bru.getEnvVar("token"))) is still a secret.
                let hidden = Set(allSecretValues().filter { !$0.isEmpty })
                for (name, value) in setup.runtime where hidden.contains(value) || hidden.contains(where: { value.contains($0) && $0.count >= 4 }) {
                    setup.runtime[name] = nil
                    setup.runtimeJSON[name] = nil
                }
            }
            processEnv.merge(collection.dotEnv) { $1 }
        }
        setup.processEnv = processEnv
        return setup
    }

    // MARK: Production (API-G1, D-3 (b))

    /// The environments raised to production by hand — the setting's; a
    /// test's own.
    package var raisedProduction: () -> [String] = { Settings.shared.apiProductionEnvironments }

    /// Asks the person a production confirmation on the window: what was
    /// typed, nil when cancelled. Nil without a window (tests): a send
    /// that needs asking then isn't made.
    package var confirm: ((WriteConfirmation) async -> String?)?

    /// Production sends and runs waiting on their confirmation, so a
    /// second ⌘↩ doesn't stack another sheet.
    private var confirming: Set<URL> = []

    /// Whether `environment` of `collection` is production: by its name,
    /// a host its values name (its secrets left out), or by hand.
    package func isProduction(_ environment: String?, in collection: BrunoCollection) -> Bool {
        guard let environment, collection.environments.contains(where: { $0.name == environment }) else { return false }
        return APIEnvironmentClass.isProduction(
            environment: environment, collection: collection.name,
            values: environmentValues(collection, name: environment, includeSecrets: false), raised: raisedProduction())
    }

    /// The method and URL a request would go out with on `choice` — its
    /// variables filled in as far as they are known now, secrets left out:
    /// for a question, never for sending.
    package func target(of file: BruFile, at url: URL?, environment choice: EnvironmentChoice) -> (method: String, url: String, host: String) {
        let setup = setup(for: url, file: file, environment: choice, includeSecrets: false)
        var variables = APIVariables()
        variables.collection = APIVariables.map(setup.collectionFile?.preRequestVars ?? [])
        variables.environment = setup.environment
        variables.folders = setup.folderFiles.map { APIVariables.map($0.preRequestVars) }
        variables.request = APIVariables.map(file.preRequestVars)
        variables.runtime = setup.runtime
        variables.processEnv = setup.processEnv
        let address = variables.interpolate(file.isGRPC ? file.grpcURL : file.url)
        let parsed = URL(string: address)
        return (file.method.uppercased(), parsed.map { APIMCP.maskedURL($0) } ?? address, parsed?.host ?? address)
    }

    /// The question a person's own send is asked on production: anything
    /// but GET, HEAD and OPTIONS — and every gRPC call, whose method says
    /// nothing of whether it writes —, the environment's name typed. Nil
    /// when none is needed.
    package func productionQuestion(for file: BruFile, at url: URL) -> WriteConfirmation? {
        guard let collection = collection(containing: url), case .named(let environment) = fixed(.panel, for: collection),
            isProduction(environment, in: collection)
        else { return nil }
        let aim = target(of: file, at: url, environment: .named(environment))
        if file.isGRPC {
            let method = file.grpcMethod.isEmpty ? "a gRPC method" : file.grpcMethod
            return WriteConfirmation(
                title: "Call \(method) on \(aim.host) on production?",
                scope: APIAgentGate.scope(environment: environment, collection: collection.name, production: true), production: true,
                detail: "\(file.name.isEmpty ? url.lastPathComponent : file.name)\ngRPC \(method) \(aim.url)\n\n"
                    + "A gRPC call may change anything: it is asked as a write. Type “\(environment)” to send it.",
                button: "Send", typedName: environment, critical: true)
        }
        guard !APIEnvironmentClass.isSafe(aim.method) else { return nil }
        return WriteConfirmation(
            title: "Send \(aim.method) to \(aim.host) on production?",
            scope: APIAgentGate.scope(environment: environment, collection: collection.name, production: true), production: true,
            detail: "\(file.name.isEmpty ? url.lastPathComponent : file.name)\n\(aim.method) \(aim.url)\n\nType “\(environment)” to send it.",
            button: "Send", typedName: environment, critical: true, destroys: aim.method == "DELETE")
    }

    /// The question a run is asked on production, the environment's name
    /// typed. Nil when the run's environment isn't production.
    package func productionRunQuestion(_ items: [APIItem], title: String, in collection: BrunoCollection) -> WriteConfirmation? {
        guard case .named(let environment) = fixed(.panel, for: collection), isProduction(environment, in: collection) else { return nil }
        let requests = items.flatMap(\.allRequests)
        let writes = requests.filter { !APIEnvironmentClass.isSafe($0.method ?? "GET") }
        let listed = writes.prefix(8).map { "\(($0.method ?? "GET").uppercased()) \($0.name)" }
        return WriteConfirmation(
            title: "Run “\(title)” on production?",
            scope: APIAgentGate.scope(environment: environment, collection: collection.name, production: true), production: true,
            detail: "\(requests.count) request\(requests.count == 1 ? "" : "s"), \(writes.count) of them not GET."
                + (listed.isEmpty ? "" : "\n" + listed.joined(separator: "\n")) + (writes.count > listed.count ? "\n…" : "")
                + "\n\nType “\(environment)” to run it.",
            button: "Run", typedName: environment, critical: true, destroys: !writes.isEmpty)
    }

    /// Whether `typed` answers `question` — its name, trimmed.
    private static func accepted(_ typed: String?, _ question: WriteConfirmation) -> Bool {
        guard let typed else { return false }
        guard let name = question.typedName else { return true }
        return typed.trimmingCharacters(in: .whitespacesAndNewlines) == name
    }

    /// A run of the panel's, asked first on production (the Runner's Run
    /// Again and the panel's Run both come here).
    package func startRun(_ items: [APIItem], title: String, in collection: BrunoCollection, then: @escaping () -> Void = {}) {
        guard let question = productionRunQuestion(items, title: title, in: collection) else {
            runner.run(items, title: title, in: collection, workspace: self)
            return then()
        }
        let key = collection.root.appendingPathComponent(".run")
        guard !confirming.contains(key) else { return }
        confirming.insert(key)
        let confirm = confirm
        Task { [weak self] in
            let typed = await confirm?(question)
            guard let self else { return }
            self.confirming.remove(key)
            guard Self.accepted(typed, question) else { return }
            self.runner.run(items, title: title, in: collection, workspace: self)
            then()
        }
    }

    /// Sends the request in `file` (its text as the editor holds it, saved
    /// or not) — on production, anything but a read once it is confirmed.
    package func send(_ file: BruFile, at url: URL) {
        let url = Self.key(url)
        guard let question = productionQuestion(for: file, at: url) else { return dispatch(file, at: url) }
        guard !confirming.contains(url) else { return }
        confirming.insert(url)
        let confirm = confirm
        Task { [weak self] in
            let typed = await confirm?(question)
            guard let self else { return }
            self.confirming.remove(url)
            guard Self.accepted(typed, question) else { return }
            self.dispatch(file, at: url)
        }
    }

    /// Sends the gRPC call in `file` — on production only once it is
    /// confirmed, every call asked as a write.
    package func sendGRPC(_ file: BruFile, at url: URL) {
        let key = Self.key(url)
        guard let question = productionQuestion(for: file, at: key) else { return dispatchGRPC(file, at: key) }
        guard !confirming.contains(key) else { return }
        confirming.insert(key)
        let confirm = confirm
        Task { [weak self] in
            let typed = await confirm?(question)
            guard let self else { return }
            self.confirming.remove(key)
            guard Self.accepted(typed, question) else { return }
            self.dispatchGRPC(file, at: key)
        }
    }

    private func dispatch(_ file: BruFile, at url: URL) {
        tasks[url]?.cancel()
        sending.insert(url)
        streaming[url] = nil
        let setup = setup(for: url, file: file)
        let client = client(for: setup.collectionRoot)
        let scripts = scripts
        let token = UUID()
        sendTokens[url] = token
        // An event stream's events, shown as they come; only this send's.
        let onEvent: @Sendable (APIStreamEvent) -> Void = { [weak self] event in
            guard let self else { return }
            Task { @MainActor in self.liveEvent(event, for: url, token: token) }
        }
        tasks[url] = Task { [weak self] in
            let result = await APIExecution.run(setup, client: client, scripts: scripts, onEvent: onEvent)
            // Still this send's: a stream stopped keeps what came (`cancel`);
            // a send replaced or cancelled before its answer is dropped.
            guard let self, self.sendTokens[url] == token else { return }
            self.sendTokens[url] = nil
            self.streaming[url] = nil
            self.record(result, for: url, setup: APIRunSnapshot(setup))
            self.sending.remove(url)
            self.tasks[url] = nil
        }
    }

    /// An event stream's events while it runs (API-G11), by request: from
    /// its first event to its end, when the result has them all.
    @Published package private(set) var streaming: [URL: [APIStreamEvent]] = [:]
    /// Which send of a request is the one going on.
    private var sendTokens: [URL: UUID] = [:]
    /// The most a live list keeps; the response has every one.
    package static let liveEventLimit = 2000

    private func liveEvent(_ event: APIStreamEvent, for url: URL, token: UUID) {
        guard sendTokens[url] == token else { return }
        var list = streaming[url] ?? []
        list.append(event)
        // Each hop to the main actor is its own task: put back in order.
        if list.count > 1, list[list.count - 2].id > event.id { list.sort { $0.id < $1.id } }
        if list.count > Self.liveEventLimit { list.removeFirst(list.count - Self.liveEventLimit) }
        streaming[url] = list
    }

    /// The events of `url`'s stream going on; nil when none is.
    package func liveEvents(for url: URL) -> [APIStreamEvent]? { streaming[Self.key(url)] }

    /// Runs a request and waits for it — the runner's and agents' way in.
    package func run(_ file: BruFile, at url: URL?, environment: EnvironmentChoice = .panel) async -> APIExecution.Result {
        let setup = setup(for: url, file: file, environment: environment)
        let result = await APIExecution.run(setup, client: client(for: setup.collectionRoot), scripts: scripts)
        // A run replaced meanwhile: its result would put back the runtime
        // variables it started with, over what the new run has set.
        guard !Task.isCancelled else { return result }
        if let url { record(result, for: url, setup: APIRunSnapshot(setup)) }
        return result
    }

    package func cancel(_ url: URL) {
        let url = Self.key(url)
        tasks[url]?.cancel()
        // An event stream that has begun ends with what came: its send
        // finishes and is recorded, "Stopped" (API-G11).
        guard streaming[url] == nil else { return }
        sendTokens[url] = nil
        tasks[url] = nil
        sending.remove(url)
    }

    /// Keeps a run's result, and what it changed for the runs after it —
    /// only what it changed: two requests out at once each started from the
    /// same variables, and the one ending last wrote all of its copy back,
    /// over a token the other had just set.
    private func record(_ result: APIExecution.Result, for url: URL, setup: APIRunSnapshot) {
        // Before the result: its publish redraws the menu that lists them.
        responseHistory[Self.key(url)] = APIHistory.adding(APIHistoryEntry(result), to: responseHistory[Self.key(url)] ?? [])
        results[Self.key(url)] = result
        guard let root = setup.collectionRoot else { return }
        for name in Set(setup.runtime.keys).union(result.runtime.keys) where setup.runtime[name] != result.runtime[name] {
            session.runtime[root, default: [:]][name] = result.runtime[name]
        }
        for name in Set(setup.runtimeJSON.keys).union(result.runtimeJSON.keys) where setup.runtimeJSON[name] != result.runtimeJSON[name] {
            session.runtimeJSON[root, default: [:]][name] = result.runtimeJSON[name]
        }
        if let environment = setup.environmentName, !result.environment.isEmpty {
            session.environmentOverrides[root.path + "|" + environment, default: [:]].merge(result.environment) { $1 }
        }
    }


    // MARK: Files

    package enum FileError: LocalizedError {
        case exists(String)
        /// A folder moved into itself, or into a folder of its own.
        case intoItself(String)
        package var errorDescription: String? {
            switch self {
            case .exists(let name): "“\(name)” is already there."
            case .intoItself(let name): "“\(name)” can't go into itself."
            }
        }
    }

    /// A new request in `folder`, after the ones there; its URL.
    // MARK: Drafts

    /// Requests not saved yet, as Postman's new tabs: a file of Overterm's,
    /// outside every collection — nothing lands in the checkout or in My
    /// Requests until it is saved — but sent as if it were in the folder it
    /// was started from, with that collection's environment and settings.
    package nonisolated static var draftsDirectory: URL {
        draftsOverride ?? AppEnvironment.supportDirectory.appendingPathComponent("api-drafts", isDirectory: true)
    }
    /// Unit tests' own: they aren't an isolated run, and must not write
    /// into the user's support folder.
    package nonisolated(unsafe) static var draftsOverride: URL?

    /// Each draft, by its path, and the folder it belongs in.
    package private(set) var drafts: [String: URL] = [:]

    package func isDraft(_ url: URL) -> Bool { drafts[Self.canonicalPath(url)] != nil }

    /// Where a request is sent from: a draft's folder, else its own place.
    package func place(of url: URL) -> URL {
        drafts[Self.canonicalPath(url)].map { $0.appendingPathComponent(url.lastPathComponent) } ?? url
    }

    /// A new request, unnamed and unsaved, ready to send.
    package func newDraft(in folder: URL, url: String = "", kind: BruFile.RequestKind = .http) throws -> URL {
        try FileManager.default.createDirectory(at: Self.draftsDirectory, withIntermediateDirectories: true)
        let name = kind == .http ? "New Request" : "New \(kind.title) Request"
        let file = APIImport.unique(Self.draftsDirectory.appendingPathComponent("\(name).bru"), isFolder: false)
        let made =
            switch kind {
            case .http: BruFile.newRequest(name: name, url: url, seq: 1)
            case .graphql: BruFile.newGraphQLRequest(name: name, url: url, seq: 1)
            case .grpc: BruFile.newGRPCRequest(name: name, url: url, seq: 1)
            }
        try made.text.write(to: file, atomically: true, encoding: .utf8)
        drafts[Self.canonicalPath(file)] = folder
        return file
    }

    /// Saves a draft as `name` in the folder it was started from; the
    /// request's file there.
    package func saveDraft(_ draft: URL, named name: String) throws -> URL {
        guard let folder = drafts[Self.canonicalPath(draft)] else { throw FileError.exists("Not a draft") }
        var file = BruFile(parsing: try String(contentsOf: draft, encoding: .utf8))
        file.name = name
        file.seq = (collection(containing: folder.appendingPathComponent("x"))?.item(at: folder)?.children?.compactMap(\.seq).max() ?? 0) + 1
        let target = APIImport.unique(folder.appendingPathComponent(Self.fileName(name) + ".bru"), isFolder: false)
        try file.text.write(to: target, atomically: true, encoding: .utf8)
        drafts[Self.canonicalPath(draft)] = nil
        try? FileManager.default.removeItem(at: draft)
        reload()
        return target
    }

    /// A draft closed without saving: gone.
    package func discardDraft(_ draft: URL) {
        guard drafts.removeValue(forKey: Self.canonicalPath(draft)) != nil else { return }
        try? FileManager.default.removeItem(at: draft)
    }

    @discardableResult
    package func newRequest(named name: String, in folder: URL, method: String = "get", url: String = "") throws -> URL {
        let file = folder.appendingPathComponent(Self.fileName(name) + ".bru")
        guard !FileManager.default.fileExists(atPath: file.path) else { throw FileError.exists(file.lastPathComponent) }
        let seq = (collection(containing: file)?.item(at: folder)?.children?.compactMap(\.seq).max() ?? 0) + 1
        try BruFile.newRequest(name: name, method: method, url: url, seq: seq).text.write(to: file, atomically: true, encoding: .utf8)
        reload()
        return file
    }

    @discardableResult
    package func newFolder(named name: String, in parent: URL) throws -> URL {
        let folder = parent.appendingPathComponent(Self.fileName(name), isDirectory: true)
        guard !FileManager.default.fileExists(atPath: folder.path) else { throw FileError.exists(folder.lastPathComponent) }
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: false)
        var meta = BruFile()
        meta.setPairs("meta", [BruPair(key: "name", value: name)])
        try meta.text.write(to: folder.appendingPathComponent("folder.bru"), atomically: true, encoding: .utf8)
        reload()
        return folder
    }

    /// A new collection in the checkout, shared with whoever clones it: in
    /// `bruno/`, or beside it when that is taken — a second one had nowhere
    /// to go.
    @discardableResult
    package func newCheckoutCollection(named name: String) throws -> URL {
        guard let root else { throw FileError.exists("No checkout") }
        let preferred = root.appendingPathComponent("bruno", isDirectory: true)
        let folder =
            FileManager.default.fileExists(atPath: preferred.path)
            ? APIImport.unique(root.appendingPathComponent("bruno-" + Self.fileName(name), isDirectory: true), isFolder: true)
            : preferred
        return try newCollection(named: name, at: folder)
    }

    /// A new collection of your own, beside My Requests in Overterm's
    /// folder: nothing of it lands in the checkout.
    @discardableResult
    package func newPersonalCollection(named name: String) throws -> URL {
        guard let personalRoot else { throw FileError.exists("No place for personal collections") }
        let parent = personalRoot.deletingLastPathComponent()
        let folder = APIImport.unique(parent.appendingPathComponent(Self.fileName(name), isDirectory: true), isFolder: true)
        return try newCollection(named: name, at: folder)
    }

    /// A new collection in `folder` (made if missing): bruno.json, a Local
    /// environment, a first request.
    @discardableResult
    package func newCollection(named name: String, at folder: URL, baseURL: String = "http://localhost:3000") throws -> URL {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let config = folder.appendingPathComponent(BrunoCollection.configName)
        guard !FileManager.default.fileExists(atPath: config.path) else { throw FileError.exists(BrunoCollection.configName) }
        let json: [String: Any] = ["version": "1", "name": name, "type": "collection", "ignore": ["node_modules", ".git"]]
        try JSONSerialization.data(withJSONObject: json, options: [.prettyPrinted, .sortedKeys]).write(to: config)
        let environments = folder.appendingPathComponent("environments", isDirectory: true)
        try FileManager.default.createDirectory(at: environments, withIntermediateDirectories: true)
        var local = BruFile()
        local.variables = [BruPair(key: "baseUrl", value: baseURL)]
        try local.text.write(to: environments.appendingPathComponent("Local.bru"), atomically: true, encoding: .utf8)
        selectedRoot = folder
        AppEnvironment.defaults.set("Local", forKey: Self.environmentKey(folder))
        reload()
        return folder
    }

    /// Renames a request (its meta name and its file) or a folder.
    package func rename(_ item: APIItem, to name: String) throws -> URL {
        let parent = item.url.deletingLastPathComponent()
        if item.isFolder {
            let target = parent.appendingPathComponent(Self.fileName(name), isDirectory: true)
            if target.standardizedFileURL != item.url.standardizedFileURL {
                guard !FileManager.default.fileExists(atPath: target.path) else { throw FileError.exists(target.lastPathComponent) }
                try FileManager.default.moveItem(at: item.url, to: target)
            }
            let meta = target.appendingPathComponent("folder.bru")
            var file = (try? String(contentsOf: meta, encoding: .utf8)).map(BruFile.init(parsing:)) ?? BruFile()
            file.name = name
            try file.text.write(to: meta, atomically: true, encoding: .utf8)
            reload()
            return target
        }
        let target = parent.appendingPathComponent(Self.fileName(name) + ".bru")
        var file = BruFile(parsing: try String(contentsOf: item.url, encoding: .utf8))
        file.name = name
        if target.standardizedFileURL != item.url.standardizedFileURL {
            guard !FileManager.default.fileExists(atPath: target.path) else { throw FileError.exists(target.lastPathComponent) }
            try FileManager.default.moveItem(at: item.url, to: target)
        }
        try file.text.write(to: target, atomically: true, encoding: .utf8)

        reload()
        return target
    }

    /// The one spelling results are kept under: links resolved — the
    /// panel's tree lists /private/var where the editor opened /var.
    package nonisolated static func key(_ url: URL) -> URL {
        FileManager.default.fileExists(atPath: url.path)
            ? url.resolvingSymlinksInPath()
            : url.deletingLastPathComponent().resolvingSymlinksInPath().appendingPathComponent(url.lastPathComponent)
    }

    /// Whether the request at `url` is out, however it is spelled.
    package func isSending(_ url: URL) -> Bool { sending.contains(Self.key(url)) }

    /// The last result of the request at `url`, however it is spelled.
    package func result(for url: URL) -> APIExecution.Result? { results[Self.key(url)] }

    /// Results of what was at `old` (a request, or the requests of a folder)
    /// are now those of what is at `new` — matched with links resolved, as
    /// the editor and the tree spell the same path differently.
    package func moveResults(from old: URL, resolved oldResolved: String, to new: URL) {
        for (url, result) in results {
            let resolved = url.resolvingSymlinksInPath().path
            // Gone from disk: resolved by its folder, which is still there.
            let path = FileManager.default.fileExists(atPath: url.path) ? resolved : url.deletingLastPathComponent().resolvingSymlinksInPath().path + "/" + url.lastPathComponent
            guard path == oldResolved || path.hasPrefix(oldResolved + "/") else { continue }
            results[url] = nil
            let moved = Self.key(URL(fileURLWithPath: new.path + path.dropFirst(oldResolved.count)))
            results[moved] = result
            // Its responses this session follow it too.
            if let kept = responseHistory.removeValue(forKey: url) { responseHistory[moved] = kept }
        }
    }

    /// A request's responses this session, newest first.
    package func history(for url: URL) -> [APIHistoryEntry] { responseHistory[Self.key(url)] ?? [] }

    /// A copy beside it, named "<name> copy".
    package func duplicate(_ item: APIItem) throws -> URL {
        guard !item.isFolder else { return item.url }
        var file = BruFile(parsing: try String(contentsOf: item.url, encoding: .utf8))
        var name = item.name + " copy"
        var target = item.url.deletingLastPathComponent().appendingPathComponent(Self.fileName(name) + ".bru")
        var n = 2
        while FileManager.default.fileExists(atPath: target.path) {
            name = item.name + " copy \(n)"
            target = item.url.deletingLastPathComponent().appendingPathComponent(Self.fileName(name) + ".bru")
            n += 1
        }
        file.name = name
        file.seq = (file.seq ?? 0) + 1
        try file.text.write(to: target, atomically: true, encoding: .utf8)
        reload()
        return target
    }

    /// A name as a file may be called: no slashes or colons.
    package nonisolated static func fileName(_ name: String) -> String {
        let cleaned = name.trimmingCharacters(in: .whitespacesAndNewlines).replacingOccurrences(of: "/", with: "-")
            .replacingOccurrences(of: ":", with: "-")
        return cleaned.isEmpty ? "Untitled" : cleaned
    }
}

/// What runs leave behind for the runs after them, per collection: the
/// runtime variables, bru.setEnvVar's values, a cookie jar. One per window,
/// shared by its workspaces — the panel's and an agent's on another
/// checkout — so a login an agent ran is still there after a tab switch.
@MainActor
package final class APISession {
    package var runtime: [URL: [String: String]] = [:]
    /// The same values as JavaScript had them, JSON-encoded.
    package var runtimeJSON: [URL: [String: String]] = [:]
    /// Per collection path and environment name.
    package var environmentOverrides: [String: [String: String]] = [:]
    package var clients: [URL: APIClient] = [:]
}

/// What a run started from, to tell what it changed.
package struct APIRunSnapshot {
    package let collectionRoot: URL?
    package let environmentName: String?
    package let runtime: [String: String]
    package let runtimeJSON: [String: String]

    package init(_ setup: APIExecution.Setup) {
        collectionRoot = setup.collectionRoot
        environmentName = setup.environmentName
        runtime = setup.runtime
        runtimeJSON = setup.runtimeJSON
    }
}

// MARK: GraphQL

package enum GraphQLSchemaState: Equatable {
    case loading
    case loaded(GraphQLSchema)
    case failed(String)
}

extension APIWorkspace {
    /// Where a GraphQL request's schema is read from: its URL, variables filled.
    package func graphQLEndpoint(_ file: BruFile, at url: URL) -> String? {
        try? graphQLPlan(file, at: url).url.absoluteString
    }

    /// The request as Send would make it — its URL, headers and auth — with
    /// the introspection query for its body.
    private func graphQLPlan(_ file: BruFile, at url: URL) throws -> APIRequestPlan {
        let setup = setup(for: url, file: file)
        var context = APIRequestPlan.Context()
        context.collectionRoot = setup.collectionRoot
        context.collectionFile = setup.collectionFile
        context.folderFiles = setup.folderFiles
        context.variables.environment = setup.environment
        context.variables.runtime = setup.runtime
        context.variables.processEnv = setup.processEnv
        var plan = try APIRequestPlan.make(file, context: context)
        plan.method = "POST"
        plan.body = try JSONSerialization.data(withJSONObject: ["query": GraphQLSchema.introspectionQuery, "operationName": "IntrospectionQuery"])
        plan.multipart = []
        plan.headers.removeAll { $0.name.lowercased() == "content-type" }
        plan.headers.append((name: "Content-Type", value: "application/json"))
        return plan
    }

    package func graphQLSchema(_ file: BruFile, at url: URL) -> GraphQLSchemaState? {
        graphQLEndpoint(file, at: url).flatMap { graphQLSchemas[$0] }
    }

    /// Reads the schema, unless it was read already (or `force`).
    package func loadGraphQLSchema(_ file: BruFile, at url: URL, force: Bool = false) {
        let plan: APIRequestPlan
        do {
            plan = try graphQLPlan(file, at: url)
        } catch {
            return
        }
        let key = plan.url.absoluteString
        // Read, or being read: once is enough until Refresh. A failure is tried again.
        if !force, let state = graphQLSchemas[key] {
            if case .failed = state {} else { return }
        }
        graphQLSchemas[key] = .loading
        let client = client(for: collection(containing: url)?.root)
        let options = options
        Task { [weak self] in
            let state: GraphQLSchemaState
            do {
                let response = try await client.send(plan, options: options)
                if response.status >= 400 {
                    let text = String(decoding: response.body.prefix(300), as: UTF8.self)
                    state = .failed("The server answered \(response.status): \(text)")
                } else {
                    state = .loaded(try GraphQLSchema.parse(response.body))
                }
            } catch {
                state = .failed(error.localizedDescription)
            }
            self?.graphQLSchemas[key] = state
        }
    }
}

// MARK: ⌘K

/// A request as ⌘K lists it: its method, its name, the folders it is in.
package struct APIPaletteRequest: Equatable, Sendable {
    package let url: URL
    package let method: String
    package let name: String
    /// "Users / Admin"; empty at the collection's top.
    package let folder: String
}

extension APIWorkspace {
    /// The picked collection's requests, in the tree's order — only from
    /// what has been read already: ⌘K never reads the disk for them, the
    /// panel hidden or not (CLAUDE.md: a panel reads nothing off screen).
    package var paletteRequests: [APIPaletteRequest] {
        guard let collection else { return [] }
        var found: [APIPaletteRequest] = []
        func walk(_ items: [APIItem], _ folders: [String]) {
            for item in items {
                if let children = item.children {
                    walk(children, folders + [item.name])
                } else {
                    found.append(
                        APIPaletteRequest(url: item.url, method: item.method ?? "GET", name: item.name, folder: folders.joined(separator: " / ")))
                }
            }
        }
        walk(collection.tree.children ?? [], [])
        return found
    }

    /// The picked collection's environments, by name, as read already.
    package var paletteEnvironments: [String] { collection?.environments.map(\.name) ?? [] }
}
