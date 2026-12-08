import AppKit
import Combine

/// A request file open in the editor, as the request view edits it. The
/// editor's buffer holds the file's text; every change made here is a
/// change to that text — so ⌘S saves it, undo and "unsaved changes" work
/// as for any file, and an agent rewriting the file on disk reaches this
/// view the way it reaches the editor.
@MainActor
package final class APIRequestModel: ObservableObject {
    package let url: URL
    @Published package private(set) var file: BruFile
    @Published package var requestTab: RequestTab
    @Published package var responseTab: ResponseTab = .body
    /// Body shown as sent (raw) rather than indented.
    @Published package var rawBody = false
    /// Why the last Copy as cURL copied nothing — the plan's own message
    /// (`APIRequestPlan.Problem`), said under the address bar; nil once
    /// one worked or the request changed.
    @Published package var curlProblem: String?
    /// Why Prettify left the body as it was: the JSON's error, said beside
    /// the button; nil once one worked or the request changed.
    @Published package var prettifyProblem: String?
    /// The `{{variables}}` the URL and headers use that nothing defines,
    /// for the line under the address bar. Resolving reads the environment
    /// and the keychain, so it is worked out when the text, the
    /// environment or a run's variables change — after a pause in typing —
    /// never as the view draws (`refreshUndefined`).
    @Published package private(set) var undefinedVariables: [String] = []
    /// What the last "Move to a secret" said: where the value went, or why
    /// it couldn't.
    @Published package var secretNote: String?
    /// An earlier response, or the baseline, compared with the latest
    /// (API-G3, API-N1), in a sheet.
    @Published package var comparing: APIComparison?
    /// Repeat… (API-N6), in a sheet while it is open.
    @Published package var repeating: APIRepeatModel?
    /// The editor writes the new text into its buffer.
    package var onEdit: ((String) -> Void)?
    package let workspace: APIWorkspace?
    /// A request, or a folder's or the collection's settings (`folder.bru`,
    /// `collection.bru`): the same tabs, where they apply (API-U10).
    package let kind: APIFileKind
    private var cancellables: Set<AnyCancellable> = []

    package enum RequestTab: String, CaseIterable, Identifiable {
        case params, body, schema, headers, auth, vars, script, assert, tests, docs, settings
        package var id: String { rawValue }
        package var title: String { rawValue == "vars" ? "Vars" : rawValue.capitalized }
    }

    package enum ResponseTab: String, CaseIterable, Identifiable {
        /// `events` only for an event stream's response (API-G11).
        case body, events, headers, timeline, tests
        package var id: String { rawValue }
        package var title: String { rawValue.capitalized }
    }

    package init(url: URL, text: String, workspace: APIWorkspace?, kind: APIFileKind = .request) {
        self.url = url
        self.workspace = workspace
        self.kind = kind
        let file = BruFile(parsing: text)
        self.file = file
        // Open on what the request has: a body to edit, else its params; a
        // folder or the collection on its headers.
        requestTab = kind != .request ? .headers : file.bodyMode != .none ? .body : .params
        // What is undefined, worked out again a moment after what it depends
        // on changes: the text (each keystroke), the environment picked, a
        // run's runtime variables. The first comes at once, from $file.
        var changes: [AnyPublisher<Void, Never>] = [$file.map { _ in () }.eraseToAnyPublisher()]
        if let workspace {
            changes.append(workspace.$environmentName.map { _ in () }.eraseToAnyPublisher())
            changes.append(workspace.environmentPicked.eraseToAnyPublisher())
            changes.append(workspace.$results.map { [key = APIWorkspace.key(url)] in $0[key] }.removeDuplicates().map { _ in () }.eraseToAnyPublisher())
            changes.append(workspace.$collections.map { $0.map(\.environments) }.removeDuplicates().map { _ in () }.eraseToAnyPublisher())
        }
        // This request's result and whether it is in flight drive the
        // response half — not everything else the workspace publishes (the
        // panel's filter as it is typed, other requests): a large body
        // redrawn on every keystroke there hung the window.
        if let workspace {
            workspace.$results
                .map { [key = APIWorkspace.key(url)] in $0[key] }
                .removeDuplicates()
                .dropFirst()
                .sink { [weak self] _ in self?.objectWillChange.send() }
                .store(in: &cancellables)
            // An event stream's events as they come (API-G11), at most ten
            // redraws a second however fast they come.
            workspace.$streaming
                .map { [key = APIWorkspace.key(url)] in $0[key]?.last?.id }
                .removeDuplicates()
                .dropFirst()
                .throttle(for: .milliseconds(100), scheduler: DispatchQueue.main, latest: true)
                .sink { [weak self] _ in self?.objectWillChange.send() }
                .store(in: &cancellables)
            workspace.$sending
                .map { [key = APIWorkspace.key(url)] in $0.contains(key) }
                .removeDuplicates()
                .dropFirst()
                .sink { [weak self] _ in self?.objectWillChange.send() }
                .store(in: &cancellables)
            workspace.$environmentName
                .removeDuplicates()
                .dropFirst()
                .sink { [weak self] _ in self?.objectWillChange.send() }
                .store(in: &cancellables)
            // The address bar's chip: a pick of this request's collection
            // that isn't the panel's, and the collections read (the chip
            // shows once the request's is known).
            workspace.environmentPicked
                .sink { [weak self] _ in self?.objectWillChange.send() }
                .store(in: &cancellables)
            workspace.$collections
                .map { $0.map(\.environments) }
                .removeDuplicates()
                .dropFirst()
                .sink { [weak self] _ in self?.objectWillChange.send() }
                .store(in: &cancellables)
        }
        Publishers.MergeMany(changes)
            .debounce(for: .milliseconds(250), scheduler: DispatchQueue.main)
            .sink { [weak self] _ in self?.refreshUndefined() }
            .store(in: &cancellables)
    }

    /// The buffer's text changed — typed in the source, undone, reloaded
    /// from disk. What this view already wrote comes back here as well, and
    /// is no change.
    package func textChanged(_ text: String) {
        guard text != file.text else { return }
        file = BruFile(parsing: text)
        clearProblems()
    }

    /// Applies `change` and hands the new text to the editor.
    package func update(_ change: (inout BruFile) -> Void) {
        var copy = file
        change(&copy)
        guard copy != file else { return }
        file = copy
        clearProblems()
        onEdit?(copy.text)
    }

    /// What a failed Copy as cURL or Prettify said is about the request as
    /// it was: changed, it may hold no longer.
    private func clearProblems() {
        if curlProblem != nil { curlProblem = nil }
        if prettifyProblem != nil { prettifyProblem = nil }
    }

    // MARK: The URL and its params, kept in step as Bruno keeps them

    /// The URL typed: its query becomes the enabled query params (the
    /// switched-off ones stay), and `:name` segments become path params.
    package func setURL(_ address: String) {
        update { file in
            file.url = address
            let typed = Self.queryPairs(of: address)
            let disabled = file.queryParams.filter { !$0.enabled }
            file.queryParams = typed + disabled
            let names = Self.pathParamNames(in: address)
            let existing = file.pathParams
            file.pathParams = names.map { name in existing.first { $0.key == name } ?? BruPair(key: name, value: "") }
        }
    }

    /// The params edited: the URL's query is rebuilt from the enabled ones.
    package func setQueryParams(_ pairs: [BruPair]) {
        update { file in
            file.queryParams = pairs
            file.url = Self.url(file.url, withQuery: pairs.filter(\.enabled))
        }
    }

    package nonisolated static func queryPairs(of address: String) -> [BruPair] {
        guard let question = address.firstIndex(of: "?") else { return [] }
        var query = address[address.index(after: question)...]
        if let hash = query.firstIndex(of: "#") { query = query[..<hash] }
        return query.split(separator: "&", omittingEmptySubsequences: true).map { part in
            let pieces = part.split(separator: "=", maxSplits: 1, omittingEmptySubsequences: false)
            return BruPair(key: unescapeDelimiters(String(pieces[0])), value: pieces.count > 1 ? unescapeDelimiters(String(pieces[1])) : "")
        }
    }

    package nonisolated static func url(_ address: String, withQuery pairs: [BruPair]) -> String {
        var base = address
        var fragment = ""
        if let hash = base.firstIndex(of: "#") {
            fragment = String(base[hash...])
            base = String(base[..<hash])
        }
        if let question = base.firstIndex(of: "?") { base = String(base[..<question]) }
        let query = pairs.map { "\(escapeDelimiters($0.key, inKey: true))=\(escapeDelimiters($0.value, inKey: false))" }.joined(separator: "&")
        return base + (query.isEmpty ? "" : "?" + query) + fragment
    }

    /// Only what would change the query's shape: `&` and `#` (and `=` in a
    /// name) — a value "a&b" is one param, not two. The rest stays as typed,
    /// as Bruno keeps it; the URL is encoded when it is sent.
    package nonisolated static func escapeDelimiters(_ text: String, inKey: Bool) -> String {
        var out = text.replacingOccurrences(of: "&", with: "%26").replacingOccurrences(of: "#", with: "%23")
        if inKey { out = out.replacingOccurrences(of: "=", with: "%3D") }
        return out
    }

    package nonisolated static func unescapeDelimiters(_ text: String) -> String {
        text.replacingOccurrences(of: "%26", with: "&").replacingOccurrences(of: "%23", with: "#").replacingOccurrences(of: "%3D", with: "=")
    }

    /// `:id` in `/users/:id/posts` — whole path segments only, and not a
    /// port (`localhost:3000`) nor a variable's braces.
    package nonisolated static func pathParamNames(in address: String) -> [String] {
        var path = address
        if let end = path.firstIndex(where: { $0 == "?" || $0 == "#" }) { path = String(path[..<end]) }
        if let scheme = path.range(of: "://") { path = String(path[scheme.upperBound...]) }
        var names: [String] = []
        for segment in path.split(separator: "/").dropFirst() where segment.hasPrefix(":") && segment.count > 1 {
            let name = String(segment.dropFirst())
            if !names.contains(name), name.allSatisfy({ $0.isLetter || $0.isNumber || $0 == "_" || $0 == "-" }) { names.append(name) }
        }
        return names
    }

    // MARK: The environment

    /// The collection this request is in, as the workspace has read it.
    package var collection: BrunoCollection? { workspace?.collection(containing: url) }

    /// The environment Send would use now: its collection's pick.
    package var environmentName: String? { collection.flatMap { workspace?.pickedEnvironment(for: $0) } }

    // MARK: Sending

    package var result: APIExecution.Result? { workspace?.result(for: url) }
    package var isSending: Bool { workspace?.isSending(url) == true }
    /// The events of this request's event stream going on (API-G11); nil
    /// when none is.
    package var liveEvents: [APIStreamEvent]? { workspace?.liveEvents(for: url) }
    /// This request's responses this session, newest first (API-G3).
    package var history: [APIHistoryEntry] { workspace?.history(for: url) ?? [] }

    /// The difference from `older` to the latest response; nil when there
    /// is no later one to compare with.
    package func difference(from older: APIHistoryEntry) -> (text: String, added: Int, removed: Int)? {
        guard let latest = history.first, latest.id != older.id else { return nil }
        return APIHistory.difference(from: older, to: latest)
    }

    /// `older` against the latest response, in the sheet.
    package func compare(with older: APIHistoryEntry) {
        comparing = APIComparison(
            title: "The response at \(APIHistory.time(older.sent)) against the latest", difference: difference(from: older), cut: older.cut)
    }

    // MARK: Baseline (API-N1)

    /// The response kept to compare later ones with; nil for none.
    package var baseline: APIBaseline? { workspace?.baseline(for: url) }

    /// The latest response becomes the baseline.
    package func keepLatestAsBaseline() {
        guard let latest = history.first else { return }
        workspace?.keepBaseline(latest, for: url)
        objectWillChange.send()
    }

    /// The baseline against the latest response, in the sheet: the fields
    /// it ignores left out.
    package func compareWithBaseline() {
        guard let baseline, let latest = history.first else { return }
        comparing = APIComparison(
            title: "The latest response against the baseline kept at \(APIHistory.time(baseline.entry.sent))",
            difference: latest.id == baseline.entry.id ? nil : baseline.difference(to: latest), cut: baseline.entry.cut || latest.cut,
            note: baseline.note)
    }

    /// Asks which JSON fields the comparison leaves out (ids, timestamps).
    package func editBaselineIgnored() {
        guard let workspace, let baseline else { return }
        let url = url
        workspace.actions?.prompt("Fields to Ignore — e.g. id, createdAt, items.updatedAt", baseline.ignored.joined(separator: ", ")) {
            [weak self] text in
            workspace.setBaselineIgnored(APIBaseline.fields(text), for: url)
            self?.objectWillChange.send()
        }
    }

    package func clearBaseline() {
        workspace?.clearBaseline(for: url)
        objectWillChange.send()
    }

    package func send() {
        guard let workspace, kind == .request else { return }
        if file.isGRPC {
            let streaming = workspace.grpcStreams[APIWorkspace.key(url)]?.isActive == true
            if workspace.grpcResult(for: url)?.running == true || streaming { workspace.cancelGRPC(url) } else { workspace.sendGRPC(file, at: url) }
            return
        }
        if file.isWebSocket {
            // ⌘↩: Connect, then the message shown sent while it is open.
            let session = workspace.webSocket(for: url)
            if session.isOpen {
                workspace.sendWebSocketMessage(file, index: webSocketMessageIndex, at: url)
            } else if session.state != .connecting {
                workspace.connectWebSocket(file, at: url)
            }
            return
        }
        if isSending { workspace.cancel(url) } else { workspace.send(file, at: url) }
    }

    /// The WebSocket message the composer shows: the one Bruno marks
    /// selected, else the first.
    package var webSocketMessageIndex: Int {
        file.webSocketMessages.firstIndex(where: \.selected) ?? 0
    }

    /// The request as Send would make it — for Copy as cURL and the timeline.
    package func plan() throws -> APIRequestPlan {
        try APIRequestPlan.make(file, context: planContext())
    }

    /// What Send would make the request in: its collection, folders,
    /// environment (secrets filled in), runtime variables and process env —
    /// read now, the keychain too.
    private func planContext() -> APIRequestPlan.Context {
        guard let workspace else { return APIRequestPlan.Context() }
        let setup = workspace.setup(for: url, file: file)
        var context = APIRequestPlan.Context()
        context.collectionRoot = setup.collectionRoot
        context.collectionFile = setup.collectionFile
        context.folderFiles = setup.folderFiles
        context.variables.environment = setup.environment
        context.variables.runtime = setup.runtime
        context.variables.processEnv = setup.processEnv
        return context
    }

    /// Works out `undefinedVariables` now: the plan's `unresolved`, made
    /// even when the plan itself would be refused.
    package func refreshUndefined() {
        let context = planContext()
        let names = APIRequestPlan.unresolved(file, context: context)
        if names != undefinedVariables { undefinedVariables = names }
        // Where it goes, variables filled in: whose certificate the
        // Settings tab and the address bar speak of. Only the URL: making
        // the whole plan would read every file a body attaches, here, on
        // the main thread, at every pause in typing.
        let address = APIRequestPlan.url(file, context: context)
        if address != resolvedURL { resolvedURL = address }
    }

    // MARK: TLS

    /// The URL Send would reach, as last worked out with the undefined
    /// variables (`refreshUndefined`); nil while it can't be made.
    @Published package private(set) var resolvedURL: URL?
    /// Why the last change to the host's certificate check wasn't kept.
    @Published package var tlsProblem: String?

    /// The HTTPS host Send would reach, lowercased.
    package var secureHost: String? {
        guard let url = resolvedURL, ["https", "wss"].contains(url.scheme?.lowercased() ?? ""), let host = url.host, !host.isEmpty else { return nil }
        return host.lowercased()
    }

    /// Whether that host's certificate would be taken unchecked — Settings
    /// off for every request, or this collection's exception for the host.
    /// Said beside the URL.
    package var certificateUnchecked: Bool {
        guard let host = secureHost, let workspace else { return false }
        return workspace.requestOptions(for: file, collection: collection?.root).trusts(host)
    }

    /// Whether the collection lets this host through unchecked — its own
    /// exception, not Settings'.
    package var hostExcepted: Bool {
        guard let host = secureHost, let workspace else { return false }
        return workspace.tls.isRelaxed(host, in: collection?.root)
    }

    /// Lets the host through unchecked for this collection, or checks it
    /// again — kept in Overterm's folder, never the collection's files.
    package func setHostExcepted(_ excepted: Bool) {
        guard let host = secureHost, let workspace, let collection else { return }
        do {
            try workspace.tls.set(excepted, host: host, in: collection.root)
            tlsProblem = nil
        } catch {
            tlsProblem = error.localizedDescription
        }
        objectWillChange.send()
    }

    /// The request, what came back and how the tests went, to an agent —
    /// with the .bru file's path, so it can change the request too.
    package func askAgent() {
        guard let workspace, let result else { return }
        let collection = workspace.collection(containing: url)
        // What the agent's own tools would be told: the keychain's secrets
        // and secret headers and query values out (API-G2).
        let text = "Request: \(file.name) — \(url.path)\n\n" + APIMCP.forAgent(result, secrets: workspace.allSecretValues(), limit: 8000)
        workspace.askAgent?(text, collection?.root)
    }

    /// Asks an agent to write this request's tests (API-N3): its file, and
    /// its last response as agents' tools are told it — masked.
    package func askAgentForTests() {
        guard let workspace else { return }
        let report = result.map { APIMCP.forAgent($0, secrets: workspace.allSecretValues(), limit: 8000) }
        let name = file.name.isEmpty ? url.deletingPathExtension().lastPathComponent : file.name
        workspace.askAgent?(APIAgentPrompts.writeTests(name: name, file: workspace.place(of: url), report: report), collection?.root)
    }

    package func copyCurl() {
        let text: String
        do {
            text = try plan().curl
        } catch {
            // Said, never a beep alone (docs/vocabulary.md, 6).
            curlProblem = error.localizedDescription
            return
        }
        curlProblem = nil
        PasteboardMarks.write(text, secret: workspace?.holdsSecret(text) ?? ClipboardPrivacy.looksLikeSecret(text))
    }

    // MARK: A credential in the file

    /// A plain credential in an auth field — written into the .bru file,
    /// which goes into the repository — and the environment it could be a
    /// secret of.
    package struct SecretOffer: Equatable {
        /// The auth block and its field: `auth:bearer`'s `token`.
        package let block: String
        package let field: String
        /// The name it would be kept by, before any clash is settled.
        package let name: String
        /// Nil: no environment picked, so nowhere to keep it — said so.
        package let environment: String?
    }

    /// The offer under the Token (bearer) or the API key's Value field, when
    /// what is typed there looks like a credential. Cheap — no keychain, no
    /// file read: it is asked as the view draws.
    package func secretOffer(_ mode: BruFile.AuthMode) -> SecretOffer? {
        let block = "auth:\(mode.rawValue)"
        let field: String
        let name: String
        switch mode {
        case .bearer:
            field = "token"
            name = "token"
        case .apikey:
            field = "value"
            name = Self.variableName(file.value("key", in: block) ?? "") ?? "apiKey"
        default:
            return nil
        }
        // The field says what it holds — a token, an API key — the names
        // Secrets reads as secret (Sources/OvertermCore/Secrets.swift).
        let value = file.value(field, in: block) ?? ""
        guard Self.looksLikeCredential(value, field: mode == .bearer ? "token" : "apiKey") else { return nil }
        return SecretOffer(block: block, field: field, name: name, environment: environmentName)
    }

    /// A value typed as it is, no `{{variable}}`, in a field whose name
    /// `Secrets.isSecret` calls secret, long enough to be one — or shaped
    /// like one by `Secrets.scrubCredentials` (a JWT, `ghp_…`, a blob).
    package nonisolated static func looksLikeCredential(_ value: String, field: String) -> Bool {
        let value = value.trimmingCharacters(in: .whitespaces)
        guard !value.isEmpty, !value.contains("{{"), Secrets.isSecret(field) else { return false }
        return value.count >= 8 || Secrets.scrubCredentials(value) != value
    }

    /// A header's name as a variable's: what Bruno allows in one (letters,
    /// digits, `_`, `-`, `.`); nil when nothing is left.
    package nonisolated static func variableName(_ text: String) -> String? {
        let allowed = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "_-."))
        var kept = ""
        for scalar in text.unicodeScalars where scalar.isASCII && allowed.contains(scalar) { kept.unicodeScalars.append(scalar) }
        return kept.isEmpty ? nil : kept
    }

    /// Keeps the field's value as a secret of the environment picked — the
    /// keychain — and puts `{{name}}` in its place in the file: one edit
    /// to the buffer, made only once the secret is kept.
    package func moveToSecret(_ offer: SecretOffer) {
        guard let workspace, let collection, let environment = offer.environment ?? environmentName else {
            secretNote = "Pick an environment first: its secrets are where the value would go."
            return
        }
        let value = (file.value(offer.field, in: offer.block) ?? "").trimmingCharacters(in: .whitespaces)
        // The request's and its folders' own variables win over the
        // environment's: a name one of them holds isn't the secret's.
        var shadowing: [String: String] = [:]
        for folder in workspace.setup(for: url, file: file).folderFiles { shadowing.merge(APIVariables.map(folder.preRequestVars)) { $1 } }
        shadowing.merge(APIVariables.map(file.preRequestVars)) { $1 }
        do {
            let name = try workspace.addSecret(offer.name, value: value, environment: environment, in: collection, shadowing: shadowing)
            update { $0.setValue("{{\(name)}}", for: offer.field, in: offer.block) }
            secretNote = "Moved to {{\(name)}}, a secret of “\(environment)” in the keychain — save the file to take the value out of it."
        } catch {
            secretNote = error.localizedDescription
        }
    }

    /// The JSON body indented, or why it can't be: its JSON error, beside
    /// the button.
    package func prettifyBody() {
        if file.bodyMode == .graphql { return prettifyGraphQL() }
        do {
            let pretty = try Self.prettyJSON(file.body(.json) ?? "")
            update { $0.setBody(.json, pretty) }
            prettifyProblem = nil
        } catch {
            prettifyProblem = error.localizedDescription
        }
    }

    /// A GraphQL body's query laid out (API-G12), and its variables
    /// indented when they are JSON; an empty query is said, not changed.
    private func prettifyGraphQL() {
        let query = file.body(.graphql) ?? ""
        guard !query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            prettifyProblem = "Nothing to prettify: the query is empty."
            return
        }
        let laid = GraphQLFormat.format(query)
        let variables = file.graphQLVariables.flatMap { try? Self.prettyJSON($0) }
        update { file in
            if laid != query { file.setBody(.graphql, laid) }
            if let variables, variables != file.graphQLVariables { file.graphQLVariables = variables }
        }
        prettifyProblem = nil
    }

    package struct PrettifyProblem: LocalizedError, Equatable {
        package let message: String
        package var errorDescription: String? { message }
    }

    /// `text` indented as Bruno's writer and most people write JSON; what
    /// JSONSerialization says is wrong with it, thrown.
    package nonisolated static func prettyJSON(_ text: String) throws -> String {
        guard !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            throw PrettifyProblem(message: "Not JSON: the body is empty.")
        }
        let object: Any
        do {
            object = try JSONSerialization.jsonObject(with: Data(text.utf8), options: [.fragmentsAllowed])
        } catch {
            throw PrettifyProblem(message: "Not JSON: " + jsonMessage(error))
        }
        let pretty = try JSONSerialization.data(withJSONObject: object, options: [.prettyPrinted, .withoutEscapingSlashes, .fragmentsAllowed])
        // JSONSerialization indents with two spaces and ` : `; Bruno's
        // writer and most people use `: `.
        return String(decoding: pretty, as: UTF8.self).replacingOccurrences(of: "\" : ", with: "\": ")
    }

    /// JSONSerialization's own words for where the text went wrong — its
    /// debug description ("Unexpected character … around line 1, column
    /// 9."), else the error's.
    private nonisolated static func jsonMessage(_ error: Error) -> String {
        let error = error as NSError
        if let said = error.userInfo[NSDebugDescriptionErrorKey] as? String, !said.isEmpty { return said }
        if let underlying = error.userInfo[NSUnderlyingErrorKey] as? NSError,
            let said = underlying.userInfo[NSDebugDescriptionErrorKey] as? String, !said.isEmpty
        {
            return said
        }
        return error.localizedDescription
    }

    // MARK: The response's body

    /// Save Body As…: the save panel, then the bytes as they came — never the
    /// indented text the pane shows.
    package func saveBody() {
        guard let response = result?.response else { return }
        let panel = NSSavePanel()
        panel.nameFieldStringValue = response.suggestedFileName
        panel.canCreateDirectories = true
        guard panel.runModal() == .OK, let target = panel.url else { return }
        do {
            try writeBody(to: target)
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// The last response's body, byte for byte, to `target`.
    package func writeBody(to target: URL) throws {
        guard let response = result?.response else { throw CocoaError(.fileWriteUnknown) }
        try response.writeBody(to: target)
    }

    /// A GraphQL request: its Schema tab, its query completed from it.
    package var isGraphQL: Bool { file.requestType == "graphql" || file.bodyMode == .graphql }

    /// The tabs this request has: Schema only for GraphQL. A folder's and the
    /// collection's settings have what Bruno gives them: headers, auth, vars,
    /// scripts, tests and docs.
    package var tabs: [RequestTab] {
        guard kind == .request else { return [.headers, .auth, .vars, .script, .tests, .docs] }
        return RequestTab.allCases.filter { $0 != .schema || isGraphQL }
    }

    // MARK: Auth, where the file keeps it

    /// A request's is its method block's `auth:`; a folder's and the
    /// collection's, `auth { mode: }`.
    package var authMode: BruFile.AuthMode { kind == .request ? file.authMode : file.defaultAuthMode }

    package func setAuthMode(_ mode: BruFile.AuthMode) {
        update { file in
            if kind == .request { file.authMode = mode } else { file.defaultAuthMode = mode }
        }
    }

    /// The collection has nothing above it to inherit from.
    package var authModes: [BruFile.AuthMode] { BruFile.AuthMode.allCases.filter { kind != .collection || $0 != .inherit } }

    /// What may finish the word at the caret in the GraphQL query, from the schema.
    package func graphQLCompletions(before text: String) -> [String] {
        guard let workspace, case .loaded(let schema)? = workspace.graphQLSchema(file, at: url) else { return [] }
        return schema.complete(before: text).candidates.map(\.label)
    }

    /// Counts for the tab bar: what each tab holds.
    package func count(_ tab: RequestTab) -> Int {
        switch tab {
        case .params: file.queryParams.filter(\.enabled).count + file.pathParams.count
        case .headers: file.headers.filter(\.enabled).count
        case .vars: file.preRequestVars.filter(\.enabled).count + file.postResponseVars.filter(\.enabled).count
        case .assert: file.assertions.filter(\.enabled).count
        case .script: [file.preRequestScript, file.postResponseScript].compactMap { $0 }.filter { !$0.isEmpty }.count
        case .tests: (file.tests?.isEmpty == false) ? 1 : 0
        case .docs: (file.docs?.isEmpty == false) ? 1 : 0
        case .body, .auth, .settings, .schema: 0
        }
    }
}
