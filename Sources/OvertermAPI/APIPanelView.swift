import AppKit
import SwiftUI
import UniformTypeIdentifiers

/// What the API panel's rows ask the window to do.
package struct APIActions {
    package var open: (URL) -> Void
    /// Asks for a name (title, initial text); nil when cancelled.
    package var prompt: (_ title: String, _ initial: String, _ done: @escaping (String) -> Void) -> Void
    /// Something failed: the window says so.
    package var report: (Error) -> Void
    /// Runs requests and folders, in order, into the right-hand pane.
    package var run: (_ items: [APIItem], _ title: String) -> Void
    /// The environment's secrets, in a sheet.
    package var editSecrets: (_ environment: String, _ collection: BrunoCollection) -> Void
    /// Renames a request or folder with the editor's tabs following it.
    package var rename: (_ item: APIItem, _ name: String) throws -> URL
    /// Moves a request or folder into another folder, rename's way; its new URL.
    package var move: (_ item: APIItem, _ folder: URL) throws -> URL
    /// Puts a request at an index among those beside it.
    package var reorder: (_ item: APIItem, _ index: Int) throws -> Void
    /// Asks, then moves it to the Trash, its tabs closing — as Files does.
    package var trash: (_ item: APIItem) -> Void
    /// A request's .bru, or a folder's folder.bru, open on its Docs.
    package var openDocs: (URL) -> Void = { _ in }
    /// An MCP server, inspected in the right-hand pane.
    package var openMCP: (MCPServerConfig) -> Void = { _ in }
    /// A question on the window (`WriteConfirmation`): what was typed once
    /// its button is pressed; Cancel calls nothing.
    package var confirm: ((WriteConfirmation, @escaping (String) -> Void) -> Void)? = nil

    package init(
        open: @escaping (URL) -> Void, prompt: @escaping (_ title: String, _ initial: String, _ done: @escaping (String) -> Void) -> Void, report: @escaping (Error) -> Void,
        run: @escaping (_ items: [APIItem], _ title: String) -> Void,
        editSecrets: @escaping (_ environment: String, _ collection: BrunoCollection) -> Void, rename: @escaping (_ item: APIItem, _ name: String) throws -> URL,
        move: @escaping (_ item: APIItem, _ folder: URL) throws -> URL = { item, _ in item.url },
        reorder: @escaping (_ item: APIItem, _ index: Int) throws -> Void = { _, _ in },
        trash: @escaping (_ item: APIItem) -> Void, openDocs: @escaping (URL) -> Void = { _ in }, openMCP: @escaping (MCPServerConfig) -> Void = { _ in },
        confirm: ((WriteConfirmation, @escaping (String) -> Void) -> Void)? = nil
    ) {
        self.confirm = confirm
        self.open = open
        self.prompt = prompt
        self.report = report
        self.run = run
        self.editSecrets = editSecrets
        self.rename = rename
        self.move = move
        self.reorder = reorder
        self.trash = trash
        self.openDocs = openDocs
        self.openMCP = openMCP
    }
}

/// The environment menu's items: the panel's picker and a request's chip
/// in its address bar open this same menu, for the collection they are of.
package struct APIEnvironmentMenuItems: View {
    @ObservedObject package var workspace: APIWorkspace
    package let collection: BrunoCollection
    /// Nil without a window: only the picks.
    package let actions: APIActions?

    package var body: some View {
        let picked = workspace.pickedEnvironment(for: collection)
        Button("No Environment") { workspace.pickEnvironment(nil, for: collection) }
        if !collection.environments.isEmpty { Divider() }
        ForEach(collection.environments) { environment in
            Button {
                workspace.pickEnvironment(environment.name, for: collection)
            } label: {
                let title = workspace.isProduction(environment.name, in: collection) ? "\(environment.name) — production" : environment.name
                if picked == environment.name { Label(title, systemImage: "checkmark") } else { Text(verbatim: title) }
            }
        }
        if let actions {
            Divider()
            if let name = picked, let ref = collection.environments.first(where: { $0.name == name }) {
                Button("Edit “\(name)”" as String) { actions.open(ref.url) }
                Button("Secrets of “\(name)”…" as String) { actions.editSecrets(name, collection) }
                productionItem(name)
            }
            Button("New Environment…") { newEnvironment(actions) }
        }
    }

    /// Production raised by hand, kept in Overterm's folder; one its name
    /// makes production stays so (a hand change only raises).
    @ViewBuilder private func productionItem(_ name: String) -> some View {
        if APIEnvironmentClass.suggestsProduction(name) {
            Button("“\(name)” Is Production by Its Name" as String) {}.disabled(true)
        } else if workspace.isMarkedProduction(name, in: collection) {
            Button("Unmark “\(name)” as Production" as String) { workspace.setProduction(false, environment: name, in: collection) }
        } else {
            Button("Mark “\(name)” as Production" as String) { workspace.setProduction(true, environment: name, in: collection) }
        }
    }

    private func newEnvironment(_ actions: APIActions) {
        actions.prompt("New Environment", "Local") { name in
            do {
                let folder = collection.root.appendingPathComponent("environments", isDirectory: true)
                try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
                let file = folder.appendingPathComponent(APIWorkspace.fileName(name) + ".bru")
                guard !FileManager.default.fileExists(atPath: file.path) else { throw APIWorkspace.FileError.exists(file.lastPathComponent) }
                var environment = BruFile()
                environment.variables = [BruPair(key: "baseUrl", value: "http://localhost:3000")]
                try environment.text.write(to: file, atomically: true, encoding: .utf8)
                workspace.reload()
                workspace.pickEnvironment(APIWorkspace.fileName(name), for: collection)
                actions.open(file)
            } catch {
                actions.report(error)
            }
        }
    }
}

/// The sidebar's API panel: the checkout's Bruno collection — its
/// requests by folder, its environments — or, without one, a way to start.
package struct APIPanelView: View {
    @ObservedObject package var workspace: APIWorkspace
    package let group: TabGroup?
    @ObservedObject package var theme: ChromeTheme
    package let actions: APIActions
    /// A folder's (or the collection's) docs, read in a sheet.
    @State private var docs: FolderDocs?
    /// The import's notes shown whole.
    @State private var importNoticeOpen = false
    /// The row a drag is over, outlined.
    @State private var dropTarget: String?

    package init(workspace: APIWorkspace, group: TabGroup?, theme: ChromeTheme, actions: APIActions) {
        self._workspace = ObservedObject(wrappedValue: workspace)
        self.group = group
        self._theme = ObservedObject(wrappedValue: theme)
        self.actions = actions
    }

    /// What the docs sheet shows: whose, and the file they are kept in.
    package struct FolderDocs: Identifiable {
        package let title: String
        package let text: String
        package let file: URL
        package var id: String { file.path }
    }

    package var body: some View {
        VStack(spacing: 0) {
            PanelHeader(title: workspace.collection?.name ?? "API", group: group, theme: theme, help: workspace.collection?.root.path) {
                if workspace.collection != nil {
                    Menu {
                        Button("New Request…") { newRequest(in: workspace.collection?.root) }
                        Button("New GraphQL Request…") { newRequest(in: workspace.collection?.root, kind: .graphql) }
                        Button("New gRPC Request…") { newRequest(in: workspace.collection?.root, kind: .grpc) }
                        Button("New WebSocket Request…") { newRequest(in: workspace.collection?.root, kind: .websocket) }
                        Button("New Folder…") { newFolder(in: workspace.collection?.root) }
                        Divider()
                        importItems
                        Divider()
                        mockItems
                        if workspace.askAgent != nil, workspace.root != nil {
                            Divider()
                            Button("Ask an Agent to Write Requests…") { workspace.askAgentToWriteRequests() }
                                .help("Hands an agent the API's description found here and Bruno's format; it writes .bru files you review in Changes")
                        }
                    } label: {
                        Image(systemName: "plus").font(.system(size: ChromeMetrics.text(11))).frame(width: 22, height: 22)
                    }
                    .menuStyle(.borderlessButton)
                    .menuIndicator(.hidden)
                    .fixedSize()
                    .help("New request or folder")
                    .accessibilityLabel("New Request or Folder")
                    .accessibilityIdentifier("apiNew")
                }
                if let collection = workspace.collection {
                    if let text = collection.collectionFile?.docs, !text.isEmpty {
                        PanelHeaderButton(
                            symbol: "doc.text", help: "The collection's docs",
                            action: { docs = FolderDocs(title: collection.name, text: text, file: collection.root.appendingPathComponent("collection.bru")) },
                            theme: theme)
                    }
                    PanelHeaderButton(
                        symbol: "play", help: "Run the collection", action: { actions.run([collection.tree], collection.name) }, theme: theme)
                }
                PanelHeaderButton(symbol: "arrow.clockwise", help: "Reload", action: { workspace.reload() }, theme: theme)
            }
            if let collection = workspace.collection {
                pickers(collection)
                if let mock = workspace.mock(for: collection) {
                    APIMockStrip(session: mock, workspace: workspace, collection: collection, theme: theme)
                }
                if let notice = workspace.importNotice { importNoticeStrip(notice) }
                searchField
                tree(collection)
            } else if workspace.isLoading {
                Spacer()
                ProgressView().controlSize(.small)
                Spacer()
            } else {
                empty
            }
            MCPServersSection(inspector: workspace.mcp, theme: theme, open: actions.openMCP)
        }
        .frame(minWidth: 0, maxWidth: .infinity, alignment: .leading)
        .clipped()
        .sheet(item: $docs) { shown in
            APIFolderDocsSheet(
                docs: shown, theme: theme,
                edit: {
                    docs = nil
                    actions.open(shown.file)
                }, done: { docs = nil })
        }
    }

    // MARK: Collection and environment

    /// The collection (when there is more than one) and the environment,
    /// each on its own line: side by side, a long name of either squeezed
    /// the other to its icon in a sidebar of ordinary width.
    private func pickers(_ collection: BrunoCollection) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            // Always there, one collection or ten: it is also where a new one
            // is made — only the empty panel offered that before, and only
            // in the checkout.
            Menu {
                let shared = workspace.checkoutCollections
                let mine = workspace.collections.filter(\.isPersonal)
                if !shared.isEmpty {
                    Section("In this checkout") { collectionButtons(shared, current: collection) }
                }
                if !mine.isEmpty {
                    Section("Mine — on this Mac") { collectionButtons(mine, current: collection) }
                }
                Divider()
                if workspace.root != nil { Button("New Collection in This Checkout…") { newCollection() } }
                Button("New Personal Collection…") { newPersonalCollection() }
            } label: {
                Label(collection.name, systemImage: collection.isPersonal ? "person.crop.circle" : "shippingbox")
                    .font(.system(size: ChromeMetrics.text(11.5))).lineLimit(1)
            }
            .menuStyle(.borderlessButton)
            // Never fixed to its title: a long one made the row, and so
            // the whole panel, wider than the sidebar — the rail was
            // pushed out of the window.
            .frame(minWidth: 0, maxWidth: .infinity, alignment: .leading)
            .frame(height: ChromeMetrics.row(24))
            .accessibilityLabel(Text(verbatim: "Collection: \(collection.name)"))
            .accessibilityIdentifier("apiCollection")
            Menu {
                APIEnvironmentMenuItems(workspace: workspace, collection: collection, actions: actions)
            } label: {
                Label(workspace.environmentName ?? "No Environment", systemImage: "globe")
                    .font(.system(size: ChromeMetrics.text(11.5)))
                    .lineLimit(1)
                    .foregroundStyle(workspace.environmentName == nil ? theme.text3 : theme.text)
            }
            .menuStyle(.borderlessButton)
            .frame(minWidth: 0, maxWidth: .infinity, alignment: .leading)
            .frame(height: ChromeMetrics.row(24))
            .accessibilityLabel(Text(verbatim: "Environment: \(workspace.environmentName ?? "None")"))
            .accessibilityIdentifier("apiEnvironment")
        }
        .padding(.horizontal, 10)
        .padding(.bottom, 2)
    }

    @ViewBuilder private func collectionButtons(_ list: [BrunoCollection], current: BrunoCollection) -> some View {
        ForEach(list, id: \.root) { other in
            Button {
                workspace.selectedRoot = other.root
            } label: {
                if other.root == current.root { Label(other.name, systemImage: "checkmark") } else { Text(other.name) }
            }
        }
    }

    private var searchField: some View {
        HStack(spacing: 4) {
            Image(systemName: "magnifyingglass").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
            TextField("Filter requests", text: $workspace.search)
                .textFieldStyle(.plain)
                .font(.system(size: ChromeMetrics.text(12)))
        }
        .padding(.horizontal, 8)
        .frame(height: ChromeMetrics.row(24))
        .background(RoundedRectangle(cornerRadius: 6).fill(theme.rowHover.opacity(0.7)))
        .padding(.horizontal, 8)
        .padding(.bottom, 4)
    }

    // MARK: The tree

    /// The rows come from the workspace (`treeRows`), which the keyboard
    /// walks too (API-U1): ↑↓, ←→, ↩, ⌘↩ and ⌫ while the sidebar has it.
    private func tree(_ collection: BrunoCollection) -> some View {
        let rows = workspace.treeRows
        return ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    ForEach(rows) { row in
                        APIRowView(
                            row: row, isSelected: workspace.treeSelection == row.id, isDropTarget: dropTarget == row.id,
                            isSending: workspace.isSending(row.item.url),
                            result: workspace.result(for: row.item.url), theme: theme
                        ) {
                            workspace.treeClicked(row.item)
                            if row.item.isFolder {
                                workspace.toggleFolder(row.id)
                            } else {
                                actions.open(row.item.url)
                            }
                        }
                        .onDrag { NSItemProvider(object: APITreeDrag.payload(row.item) as NSString) }
                        .onDrop(of: [.plainText], isTargeted: dropTargeted(row.id)) { providers in
                            let target = row.item
                            APITreeDrag.read(providers) { text in drop(text, on: target) }
                            return true
                        }
                        .contextMenu { menu(row.item) }
                        .id(row.id)
                    }
                    if rows.isEmpty {
                        if collection.isPersonal && workspace.search.isEmpty {
                            personalIntro(collection)
                        } else {
                            Text(workspace.search.isEmpty ? "No requests yet — + makes one." : "Nothing matches.")
                                .font(.system(size: ChromeMetrics.text(12)))
                                .foregroundStyle(theme.text3)
                                .padding(12)
                        }
                    }
                    // No collection in the checkout: how to start one, under yours.
                    if workspace.checkoutCollections.isEmpty, !workspace.isLoading, workspace.search.isEmpty {
                        Divider().padding(.vertical, 8)
                        checkoutStart
                    }
                }
                .padding(.vertical, 4)
            }
            // The row the keyboard picks is brought into view.
            .onChange(of: workspace.treeSelection) { _, picked in
                guard let picked else { return }
                proxy.scrollTo(picked)
            }
        }
        .onAppear { workspace.seedTree() }
        .onChange(of: collection.root) { _, _ in workspace.seedTree() }
    }

    @ViewBuilder private func menu(_ item: APIItem) -> some View {
        let folder = item.isFolder ? item.url : item.url.deletingLastPathComponent()
        Button("New Request…") { newRequest(in: folder) }
        Button("New GraphQL Request…") { newRequest(in: folder, kind: .graphql) }
        Button("New gRPC Request…") { newRequest(in: folder, kind: .grpc) }
        Button("New WebSocket Request…") { newRequest(in: folder, kind: .websocket) }
        Button("New Folder…") { newFolder(in: folder) }
        Divider()
        if item.hasDocs {
            Button("Show Docs") { item.isFolder ? showDocs(of: item) : actions.openDocs(item.url) }
        }
        if item.isFolder {
            Button("Run Folder") { actions.run([item], item.name) }
            Button("Folder Settings") { openFolderSettings(item) }
        } else {
            Button("Open") { actions.open(item.url) }
            Button("Copy as cURL") { copyCurl(item) }
            Button("Duplicate") { run { _ = try workspace.duplicate(item) } }
        }
        Divider()
        Button("Rename…") {
            actions.prompt("Rename “\(item.name)”", item.name) { name in run { _ = try actions.rename(item, name) } }
        }
        // Order and place (API-U11): a request among those beside it; a
        // request or folder into another folder, as a drag does.
        if !item.isFolder {
            let siblings = workspace.siblingRequests(of: item)
            let at = siblings.firstIndex { $0.id == item.id }
            Button("Move Up") { if let at { run { try actions.reorder(item, at - 1) } } }
                .disabled(at == nil || at == 0)
            Button("Move Down") { if let at { run { try actions.reorder(item, at + 1) } } }
                .disabled(at.map { $0 >= siblings.count - 1 } ?? true)
        }
        let destinations = workspace.moveDestinations(for: item)
        if !destinations.isEmpty {
            Menu("Move to Folder") {
                ForEach(destinations, id: \.url) { destination in
                    Button(destination.label) { moveItem(item, into: destination.url) }
                }
            }
        }
        Button("Reveal in Finder") { NSWorkspace.shared.activateFileViewerSelecting([item.url]) }
        Button("Move to Trash…") { actions.trash(item) }
    }

    // MARK: Empty

    /// My Requests, empty: what it is, and the way in.
    private func personalIntro(_ collection: BrunoCollection) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Your own requests, kept in Overterm — not in the checkout, nothing to commit. Type a URL and send it.")
                .font(.system(size: ChromeMetrics.text(11.5)))
                .foregroundStyle(theme.text3)
                .fixedSize(horizontal: false, vertical: true)
            Button {
                newRequest(in: collection.root)
            } label: {
                Label("New Request", systemImage: "plus")
                    .font(.system(size: ChromeMetrics.text(12), weight: .medium))
                    .padding(.horizontal, 10)
                    .frame(height: ChromeMetrics.row(26))
                    .background(RoundedRectangle(cornerRadius: 6).fill(theme.accentText.opacity(0.2)))
            }
            .buttonStyle(.plain)
            .foregroundStyle(theme.text)
            .accessibilityIdentifier("apiNewPersonalRequest")
        }
        .padding(12)
    }

    private var empty: some View {
        VStack(alignment: .leading, spacing: 0) {
            checkoutStart
            Spacer()
        }
    }

    /// The checkout has no collection: one made, or imported, to share.
    private var checkoutStart: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("THIS CHECKOUT")
                .font(.system(size: ChromeMetrics.text(10), weight: .semibold))
                .foregroundStyle(theme.text3)
            Text("Has no Bruno collection. One is a folder with bruno.json: its requests are .bru files you commit with the code, and Bruno and bru run open them too.")
                .font(.system(size: ChromeMetrics.text(11.5)))
                .foregroundStyle(theme.text3)
                .fixedSize(horizontal: false, vertical: true)
            if !workspace.importable.isEmpty {
                Text("Found here, to import:")
                    .font(.system(size: ChromeMetrics.text(11.5), weight: .medium))
                    .foregroundStyle(theme.text2)
                    .padding(.top, 2)
                ForEach(workspace.importable) { source in
                    startButton(source.title, symbol: Self.symbol(source)) { importSource(source) }
                        .accessibilityIdentifier("apiImport-\(source.id)")
                }
            }
            startButton("New Collection…", symbol: "plus.rectangle.on.folder") { newCollection() }
                .accessibilityIdentifier("apiNewCollection")
            startButton("Import a File…", symbol: "square.and.arrow.down") { importFile() }
            startButton("New Request from cURL in the Clipboard", symbol: "doc.on.clipboard") { importCurl() }
                .disabled(!Self.clipboardHasCurl)
            if workspace.askAgent != nil {
                startButton("Ask an Agent to Write Requests…", symbol: "sparkle") { workspace.askAgentToWriteRequests() }
                    .accessibilityIdentifier("apiAskAgentToWrite")
            }
        }
        .padding(12)
    }

    private func startButton(_ title: String, symbol: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Label(title, systemImage: symbol).font(.system(size: ChromeMetrics.text(12))).lineLimit(2).multilineTextAlignment(.leading)
        }
        .buttonStyle(.plain)
        .foregroundStyle(theme.accentText)
    }

    private static func symbol(_ source: APIDiscovery.Source) -> String {
        switch source {
        case .server: "antenna.radiowaves.left.and.right"
        case .file(_, let kind): kind == .http ? "doc.plaintext" : "doc.text"
        }
    }

    @ViewBuilder private var importItems: some View {
        Button("Import a File…") { importFile() }
        Button("Update from OpenAPI…") { updateFromOpenAPI() }
            .disabled(workspace.collection == nil)
            .help("Adds the document's new operations to the collection; changes none of its requests, and says which differ")
        Button("New Request from cURL in the Clipboard") { importCurl() }
            .disabled(!Self.clipboardHasCurl)
        if !workspace.importable.isEmpty {
            Divider()
            ForEach(workspace.importable) { source in
                Button("Import \(source.title)" as String) { importSource(source) }
            }
        }
    }

    /// Start or stop the picked collection's mock server.
    @ViewBuilder private var mockItems: some View {
        if let collection = workspace.collection {
            if workspace.mock(for: collection) != nil {
                Button("Stop Mock Server") { workspace.stopMock(collection.root) }
            } else {
                Button("Start Mock Server") { startMock(collection, openAPI: nil) }
                    .help("Answers the collection's requests on 127.0.0.1 with their saved examples")
                Button("Start Mock Server with an OpenAPI Document…") { startMockWithOpenAPI(collection) }
                    .help("Also answers from the document's examples, or values made from its schemas, where a request has no example")
            }
        }
    }

    private func startMock(_ collection: BrunoCollection, openAPI: URL?) {
        Task {
            do {
                try await workspace.startMock(collection, openAPI: openAPI)
            } catch {
                actions.report(error)
            }
        }
    }

    private func startMockWithOpenAPI(_ collection: BrunoCollection) {
        let panel = NSOpenPanel()
        panel.message = "The OpenAPI document (JSON or YAML) to answer from where a request has no saved example"
        panel.allowsMultipleSelection = false
        panel.canChooseDirectories = false
        panel.directoryURL = workspace.root
        guard panel.runModal() == .OK, let url = panel.url else { return }
        startMock(collection, openAPI: url)
    }

    private static var clipboardHasCurl: Bool {
        NSPasteboard.general.string(forType: .string)?.trimmingCharacters(in: .whitespacesAndNewlines).hasPrefix("curl ") == true
    }

    // MARK: Importing

    /// Whether a drag is over the row `id`: set as it enters and leaves.
    private func dropTargeted(_ id: String) -> Binding<Bool> {
        Binding(
            get: { dropTarget == id },
            set: { over in
                if over {
                    dropTarget = id
                } else if dropTarget == id {
                    dropTarget = nil
                }
            })
    }

    /// A request or folder into `folder`, the folder opened to show it there.
    private func moveItem(_ item: APIItem, into folder: URL) {
        run {
            _ = try actions.move(item, folder)
            workspace.treeExpanded.insert(folder.path)
        }
    }

    /// A row dropped on `target` (API-U11), by the path the drag itself
    /// carries: onto a folder, into it; onto a request beside it, before
    /// it; onto a request elsewhere, into that request's folder.
    private func drop(_ text: String, on target: APIItem) {
        guard let path = APITreeDrag.path(from: text), let dragged = workspace.treeItem(atPath: path), dragged.id != target.id else { return }
        if target.isFolder { return moveItem(dragged, into: target.url) }
        let folder = target.url.deletingLastPathComponent()
        if !dragged.isFolder, dragged.url.deletingLastPathComponent().standardizedFileURL.path == folder.standardizedFileURL.path {
            let siblings = workspace.siblingRequests(of: dragged)
            guard let from = siblings.firstIndex(where: { $0.id == dragged.id }), let before = siblings.firstIndex(where: { $0.id == target.id }) else { return }
            run { try actions.reorder(dragged, from < before ? before - 1 : before) }
        } else {
            moveItem(dragged, into: workspace.treeItem(atPath: folder.standardizedFileURL.path)?.url ?? folder)
        }
    }

    /// The import's first request opens; its notes, if any, are the
    /// strip's (`APIWorkspace.importNotice`), set by the write itself.
    private func finish(_ imported: APIWorkspace.Imported) {
        if let first = imported.firstRequest { actions.open(first) }
    }

    /// What an import had to say, under the pickers until dismissed: the
    /// work goes on beside it — an alert stopped it to say so. Four notes
    /// shown, the rest a press away, scrolling in a box of their own.
    private func importNoticeStrip(_ notice: APIWorkspace.ImportNotice) -> some View {
        let lines = notice.summary.split(separator: "\n", omittingEmptySubsequences: false).count
        let text = Text(verbatim: notice.summary)
            .font(.system(size: ChromeMetrics.text(11)))
            .foregroundStyle(theme.text2)
            .textSelection(.enabled)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: .infinity, alignment: .leading)
        return VStack(alignment: .leading, spacing: 4) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Image(systemName: "info.circle").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.accentText)
                Text(verbatim: "Imported \(notice.name) — with notes")
                    .font(.system(size: ChromeMetrics.text(11.5), weight: .medium))
                    .foregroundStyle(theme.text)
                    .lineLimit(2)
                Spacer(minLength: 0)
                Button {
                    workspace.importNotice = nil
                    importNoticeOpen = false
                } label: {
                    Image(systemName: "xmark").font(.system(size: ChromeMetrics.text(9), weight: .semibold)).frame(width: 16, height: 16)
                }
                .buttonStyle(.plain)
                .foregroundStyle(theme.text3)
                .help("Dismiss")
                .accessibilityLabel("Dismiss the import's notes")
                .accessibilityIdentifier("apiImportNoticeDismiss")
            }
            if lines > 4 && importNoticeOpen {
                ScrollView { text }.frame(height: 160)
            } else {
                text.lineLimit(4)
            }
            if lines > 4 {
                Button {
                    importNoticeOpen.toggle()
                } label: {
                    Text(verbatim: importNoticeOpen ? "Show Less" : "Show All \(lines) Notes")
                }
                .buttonStyle(.plain)
                .font(.system(size: ChromeMetrics.text(11)))
                .foregroundStyle(theme.accentText)
            }
        }
        .padding(8)
        .background(RoundedRectangle(cornerRadius: 6).fill(theme.rowHover.opacity(0.7)))
        .padding(.horizontal, 8)
        .padding(.bottom, 4)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("apiImportNotice")
    }

    private func importSource(_ source: APIDiscovery.Source) {
        Task {
            do {
                finish(try await workspace.importSource(source))
            } catch {
                actions.report(error)
            }
        }
    }

    private func importFile() {
        let panel = NSOpenPanel()
        panel.message = "An OpenAPI document (JSON or YAML), a Postman collection, or a .http file"
        panel.allowsMultipleSelection = false
        panel.canChooseDirectories = false
        panel.directoryURL = workspace.root
        guard panel.runModal() == .OK, let url = panel.url else { return }
        run { finish(try workspace.write(try APIImport.read(url))) }
    }

    /// API-G13: the document read again against the picked collection.
    private func updateFromOpenAPI() {
        let panel = NSOpenPanel()
        panel.message = "The OpenAPI document (JSON or YAML) this collection was imported from"
        panel.allowsMultipleSelection = false
        panel.canChooseDirectories = false
        panel.directoryURL = workspace.root
        guard panel.runModal() == .OK, let url = panel.url else { return }
        run { finish(try workspace.updateFromOpenAPI(url)) }
    }

    private func importCurl() {
        guard let text = NSPasteboard.general.string(forType: .string) else { return }
        run { actions.open(try workspace.importCurl(text)) }
    }

    // MARK: Doing

    private func run(_ work: () throws -> Void) {
        do { try work() } catch { actions.report(error) }
    }

    /// A new request opens at once, unnamed and ready to send — it is named,
    /// and lands in `folder`, when it is saved (⌘S), as a Postman tab does.
    /// Asking a name first, and writing an empty request, came before using it.
    private func newRequest(in folder: URL?, kind: BruFile.RequestKind = .http) {
        guard let folder else { return }
        run {
            // Yours start blank, for a URL typed whole; a collection's
            // start from its environment's base.
            let personal = workspace.collection(containing: folder.appendingPathComponent("x"))?.isPersonal == true
            actions.open(try workspace.newDraft(in: folder, url: kind == .grpc || kind == .websocket ? "" : (personal ? "" : "{{baseUrl}}/"), kind: kind))
        }
    }

    private func newFolder(in parent: URL?) {
        guard let parent else { return }
        actions.prompt("New Folder", "New Folder") { name in
            run {
                let folder = try workspace.newFolder(named: name, in: parent)
                workspace.treeExpanded.insert(folder.path)
            }
        }
    }

    /// In the checkout: committed with the code, shared.
    private func newCollection() {
        guard let root = workspace.root else { return }
        actions.prompt("New Collection — in this checkout, shared", root.lastPathComponent + " API") { name in
            run { _ = try workspace.newCheckoutCollection(named: name) }
        }
    }

    /// Yours: in Overterm's folder, nothing of it in the checkout.
    private func newPersonalCollection() {
        actions.prompt("New Personal Collection — on this Mac only", "My API") { name in
            run { _ = try workspace.newPersonalCollection(named: name) }
        }
    }

    /// A folder's docs, from its folder.bru, in the sheet.
    private func showDocs(of item: APIItem) {
        guard let text = BrunoCollection.folderFile(item.url)?.docs, !text.isEmpty else { return }
        docs = FolderDocs(title: item.name, text: text, file: item.url.appendingPathComponent("folder.bru"))
    }

    /// folder.bru — its headers, auth, vars and scripts — made if missing.
    private func openFolderSettings(_ item: APIItem) {
        let file = item.url.appendingPathComponent("folder.bru")
        if !FileManager.default.fileExists(atPath: file.path) {
            var meta = BruFile()
            meta.setPairs("meta", [BruPair(key: "name", value: item.name)])
            run { try meta.text.write(to: file, atomically: true, encoding: .utf8) }
        }
        actions.open(file)
    }

    private func copyCurl(_ item: APIItem) {
        guard let text = try? String(contentsOf: item.url, encoding: .utf8) else { return }
        let file = BruFile(parsing: text)
        let setup = workspace.setup(for: item.url, file: file)
        var context = APIRequestPlan.Context()
        context.collectionRoot = setup.collectionRoot
        context.collectionFile = setup.collectionFile
        context.folderFiles = setup.folderFiles
        context.variables.environment = setup.environment
        context.variables.runtime = setup.runtime
        context.variables.processEnv = setup.processEnv
        run {
            let plan = try APIRequestPlan.make(file, context: context)
            PasteboardMarks.write(plan.curl, secret: workspace.holdsSecret(plan.curl))
        }
    }
}

/// One row: a folder with its chevron, or a request with its method —
/// and how it went the last time it was sent.
private struct APIRowView: View {
    let row: APITreeRow
    let isSelected: Bool
    /// A dragged row would land here: into a folder, before a request.
    var isDropTarget = false
    let isSending: Bool
    let result: APIExecution.Result?
    @ObservedObject var theme: ChromeTheme
    let tap: () -> Void
    @State private var hovering = false

    private var item: APIItem { row.item }
    private var depth: Int { row.depth }
    private var isExpanded: Bool { row.isExpanded }

    var body: some View {
        HStack(spacing: 5) {
            if item.isFolder {
                Image(systemName: isExpanded ? "chevron.down" : "chevron.right")
                    .font(.system(size: ChromeMetrics.text(8), weight: .semibold))
                    .frame(width: 10)
                Image(systemName: "folder").font(.system(size: ChromeMetrics.text(11))).frame(width: 14)
            } else {
                Text(verbatim: APIMethodStyle.short(item.method ?? "GET"))
                    .font(.system(size: ChromeMetrics.text(9), weight: .bold, design: .monospaced))
                    .foregroundStyle(APIMethodStyle.color(item.method ?? "GET"))
                    .frame(width: 34, alignment: .trailing)
            }
            Text(verbatim: item.name)
                .font(.system(size: ChromeMetrics.text(12)))
                .lineLimit(1)
                .truncationMode(.middle)
            if item.hasDocs {
                Image(systemName: "doc.text")
                    .font(.system(size: ChromeMetrics.text(9)))
                    .foregroundStyle(theme.text3)
                    .help("Has docs — right-click ▸ Show Docs")
            }
            Spacer(minLength: 0)
            if isSending {
                ProgressView().controlSize(.mini)
            } else if let result, !item.isFolder {
                // The tests' mark apart from the status's colour: a 404 its
                // tests expect is an amber dot with a green tick.
                if !result.tests.isEmpty {
                    Image(systemName: result.failed == 0 ? "checkmark" : "xmark")
                        .font(.system(size: ChromeMetrics.text(8), weight: .bold))
                        .foregroundStyle(result.failed == 0 ? APIResponseView.statusColor(200) : APIResponseView.statusColor(500))
                        .accessibilityIdentifier("apiRowTests-\(item.name)")
                }
                Circle()
                    .fill(APIResponseView.statusColor(result.response?.status ?? 0))
                    .frame(width: 6, height: 6)
                    .help(result.response.map { "\($0.status) — \(result.passed)/\(result.tests.count) tests passed" } ?? (result.error ?? ""))
            }
        }
        .foregroundStyle(isSelected ? theme.text : theme.text2)
        .padding(.leading, 8 + CGFloat(depth) * 14)
        .padding(.trailing, 8)
        .frame(height: ChromeMetrics.row(26))
        .background(
            RoundedRectangle(cornerRadius: 6)
                .fill(isSelected ? theme.rowSel : (hovering ? theme.rowHover : .clear))
                .padding(.horizontal, 4)
        )
        .overlay(alignment: item.isFolder ? .center : .top) {
            if isDropTarget {
                if item.isFolder {
                    RoundedRectangle(cornerRadius: 6).stroke(theme.accentText, lineWidth: 1.5).padding(.horizontal, 4)
                } else {
                    Rectangle().fill(theme.accentText).frame(height: 2).padding(.leading, 8 + CGFloat(depth) * 14)
                }
            }
        }
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .onTapGesture(perform: tap)
        .help(item.url.path)
        // One element a row, said whole (API-U1); its action a click's.
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: row.accessibilityLabel(result: result, sending: isSending)))
        .accessibilityAddTraits(isSelected ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction { tap() }
        .accessibilityIdentifier("apiRow-\(item.name)")
    }
}

/// A folder's or the collection's docs, rendered, with the file a click away.
private struct APIFolderDocsSheet: View {
    let docs: APIPanelView.FolderDocs
    @ObservedObject var theme: ChromeTheme
    let edit: () -> Void
    let done: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Image(systemName: "doc.text").foregroundStyle(theme.text3)
                Text(verbatim: docs.title).font(.headline)
                Spacer()
                Button("Edit \(docs.file.lastPathComponent)" as String, action: edit)
                Button("Done", action: done).keyboardShortcut(.defaultAction)
            }
            .padding(14)
            Divider()
            APIDocsView(text: .constant(docs.text), theme: theme, readOnly: true)
        }
        .frame(width: 560, height: 460)
    }
}
