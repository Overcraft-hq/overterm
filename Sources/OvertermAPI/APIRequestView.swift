import AppKit
import SwiftUI

/// A request, as the editor shows a `.bru` file: method, URL and Send on
/// top, Bruno's tabs under them, and the response below — the same parts
/// as Bruno's, laid out for a pane half a window wide.
package struct APIRequestView: View {
    @ObservedObject package var model: APIRequestModel
    @ObservedObject package var theme: ChromeTheme

    package var body: some View {
        if model.kind != .request {
            settingsForm
        } else if model.file.isGRPC, let workspace = model.workspace {
            GRPCRequestView(model: model, workspace: workspace, stream: workspace.grpcStream(for: model.url), theme: theme)
        } else if model.file.isWebSocket, let workspace = model.workspace {
            WebSocketRequestView(model: model, workspace: workspace, session: workspace.webSocket(for: model.url), theme: theme)
        } else {
            http
        }
    }

    /// A folder's or the collection's settings (API-U10): the request's own
    /// tabs where they apply — headers, auth, vars, scripts, tests, docs —
    /// with nothing to send.
    private var settingsForm: some View {
        VStack(spacing: 0) {
            VStack(alignment: .leading, spacing: 3) {
                Text(verbatim: settingsTitle).font(.system(size: ChromeMetrics.text(13), weight: .semibold)).foregroundStyle(theme.text)
                    .lineLimit(1)
                Text(
                    model.kind == .folder
                        ? "What every request in this folder gets, unless the request says otherwise."
                        : "What every request in the collection gets, unless a folder or the request says otherwise."
                )
                .font(.system(size: ChromeMetrics.text(11)))
                .foregroundStyle(theme.text3)
                .fixedSize(horizontal: false, vertical: true)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            Rectangle().fill(theme.border).frame(height: 1)
            requestPane
        }
        .frame(minWidth: 0, maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .clipped()
        .background(theme.term)
    }

    private var settingsTitle: String {
        if model.kind == .folder {
            let name = model.file.value("name", in: "meta") ?? model.url.deletingLastPathComponent().lastPathComponent
            return "Folder Settings — \(name)"
        }
        let name = model.workspace?.collection(containing: model.url)?.name ?? model.url.deletingLastPathComponent().lastPathComponent
        return "Collection Settings — \(name)"
    }

    private var http: some View {
        VStack(spacing: 0) {
            addressBar
            notices
            Rectangle().fill(theme.border).frame(height: 1)
            VSplitView {
                requestPane
                    .frame(minWidth: 0, maxWidth: .infinity, minHeight: 140, idealHeight: 260)
                APIResponseView(model: model, theme: theme)
                    .frame(minWidth: 0, maxWidth: .infinity, minHeight: 160)
            }
        }
        // Never wider than the pane: a line that wanted more (the response's
        // status, size, tests and buttons) widened the whole view, and the
        // pane centred it — Params, the status and Body cut off on the left.
        // Now what doesn't fit is cut on the right.
        .frame(minWidth: 0, maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .clipped()
        .background(theme.term)
    }

    // MARK: Method, URL, Send

    private var addressBar: some View {
        HStack(spacing: 8) {
            Menu {
                ForEach(BruFile.methods, id: \.self) { method in
                    Button(method.uppercased()) { model.update { $0.method = method } }
                }
            } label: {
                Text(verbatim: model.file.method)
                    .font(.system(size: ChromeMetrics.text(12), weight: .bold, design: .monospaced))
                    .foregroundStyle(APIMethodStyle.color(model.file.method))
            }
            .menuStyle(.borderlessButton)
            .fixedSize()
            .accessibilityIdentifier("apiMethod")
            TextField("{{baseUrl}}/path", text: Binding(get: { model.file.url }, set: { model.setURL($0) }))
                .textFieldStyle(.plain)
                .font(.system(size: ChromeMetrics.text(12), design: .monospaced))
                .foregroundStyle(theme.text)
                .onSubmit { model.send() }
                .accessibilityIdentifier("apiURL")
            if model.certificateUnchecked {
                // Relaxed: said where the address is, every time.
                Image(systemName: "lock.slash")
                    .font(.system(size: ChromeMetrics.text(11)))
                    .foregroundStyle(APIResponseView.statusColor(400))
                    .help(
                        model.hostExcepted
                            ? "\(model.secureHost ?? "This host")'s certificate isn't checked — this collection's exception, on this Mac (Settings tab)"
                            : "TLS certificates aren't checked — Settings ▸ API Client"
                    )
                    .accessibilityLabel(Text("Certificate not checked"))
                    .accessibilityIdentifier("apiTLSUnchecked")
            }
            environmentChip
            Button {
                model.send()
            } label: {
                HStack(spacing: 4) {
                    if model.isSending { ProgressView().controlSize(.small).scaleEffect(0.7) }
                    Text(model.isSending ? "Cancel" : "Send")
                        .font(.system(size: ChromeMetrics.text(12), weight: .semibold))
                }
                .padding(.horizontal, 10)
                .frame(height: ChromeMetrics.row(24))
                .background(RoundedRectangle(cornerRadius: 6).fill(model.isSending ? theme.rowHover : theme.accentText.opacity(0.22)))
            }
            .buttonStyle(.plain)
            .keyboardShortcut(.return, modifiers: .command)
            .help("Send the request — ⌘↩")
            .accessibilityIdentifier("apiSend")
            Menu {
                Button("Copy as cURL") { model.copyCurl() }
                Button("Save Body As…") { model.saveBody() }.disabled(model.result?.response == nil)
                Button("Reveal in Finder") { NSWorkspace.shared.activateFileViewerSelecting([model.url]) }
                if let workspace = model.workspace {
                    Divider()
                    Button("Clear Runtime Variables") { workspace.clearRuntimeVariables() }
                    // The collection's cookies this session (API-G6): by
                    // name and domain, never their values; one at a time or all.
                    let root = model.collection?.root
                    let cookies = workspace.cookies(for: root)
                    Menu("Cookies") {
                        if cookies.isEmpty {
                            Text("No cookies kept for this collection")
                        }
                        ForEach(cookies, id: \.self) { cookie in
                            Button("Delete \(cookie.name) — \(cookie.domain)" as String) { workspace.deleteCookie(cookie, for: root) }
                        }
                    }
                    Button("Clear Cookies") { workspace.clearCookies(for: root) }.disabled(cookies.isEmpty)
                }
            } label: {
                Image(systemName: "ellipsis").font(.system(size: ChromeMetrics.text(12)))
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize()
        }
        .padding(.horizontal, 10)
        .frame(height: ChromeMetrics.row(40))
    }

    /// The environment ⌘↩ sends with, and the panel's own menu to change
    /// it. Production is said in it, in production's red
    /// (docs/vocabulary.md, 8 — API-G1).
    @ViewBuilder private var environmentChip: some View {
        if let workspace = model.workspace, let collection = model.collection {
            let name = workspace.pickedEnvironment(for: collection)
            let production = name.map { workspace.isProduction($0, in: collection) } ?? false
            Menu {
                APIEnvironmentMenuItems(workspace: workspace, collection: collection, actions: workspace.actions)
            } label: {
                // Production said in the chip itself, in production's red.
                Label(production ? "PRODUCTION · \(name ?? "")" : name ?? "No Environment", systemImage: production ? "exclamationmark.shield.fill" : "globe")
                    .font(.system(size: ChromeMetrics.text(11), weight: production ? .semibold : .regular))
                    .lineLimit(1)
                    .foregroundStyle(production ? Color(nsColor: WriteConfirmation.productionRed) : name == nil ? theme.text3 : theme.text2)
            }
            .menuStyle(.borderlessButton)
            .padding(.horizontal, 8)
            .frame(height: ChromeMetrics.row(22))
            .background(
                Capsule().fill(production ? Color(nsColor: WriteConfirmation.productionRed).opacity(0.16) : theme.rowHover.opacity(0.7))
            )
            // A long name is cut, never let to squeeze the URL.
            .frame(maxWidth: 170)
            .fixedSize(horizontal: false, vertical: true)
            .help(
                production
                    ? "A production environment: a request that may change something is asked first, its name typed"
                    : "The environment Send uses — the API panel's pick for this collection"
            )
            .accessibilityLabel(Text(verbatim: "Environment: \(production ? "PRODUCTION · " : "")\(name ?? "None")"))
            .accessibilityIdentifier("apiRequestEnvironment")
        }
    }

    // MARK: Under the address bar

    /// What is wrong before anything is sent, a line each.
    @ViewBuilder private var notices: some View {
        if !model.undefinedVariables.isEmpty {
            APINoticeLine(
                text: undefinedText, symbol: "questionmark.circle", color: APIResponseView.statusColor(400), theme: theme
            )
            .accessibilityIdentifier("apiUndefinedVariables")
        }
        if let problem = model.curlProblem {
            APINoticeLine(
                text: "Copy as cURL: " + problem, symbol: "exclamationmark.triangle.fill", color: APIResponseView.statusColor(500), theme: theme,
                dismiss: { model.curlProblem = nil }
            )
            .accessibilityIdentifier("apiCurlProblem")
        }
    }

    /// "Not defined in “Local”: {{token}}" — where to define them is the
    /// environment picked, or none is.
    private var undefinedText: String {
        let names = model.undefinedVariables.map { "{{\($0)}}" }.joined(separator: ", ")
        if model.collection == nil { return "Not defined: " + names }
        guard let environment = model.environmentName else { return "Not defined — no environment picked: " + names }
        return "Not defined in “\(environment)”: " + names
    }

    // MARK: The request's tabs

    private var requestPane: some View {
        VStack(spacing: 0) {
            APITabBar(
                tabs: model.tabs.map { ($0.id, $0.title, model.count($0)) },
                selection: Binding(get: { model.requestTab.id }, set: { model.requestTab = APIRequestModel.RequestTab(rawValue: $0) ?? .params }),
                theme: theme)
            Group {
                switch model.requestTab {
                case .params: params
                case .body: APIBodyEditor(model: model, theme: theme)
                case .schema:
                    if let workspace = model.workspace {
                        GraphQLSchemaView(model: model, workspace: workspace, theme: theme)
                    }
                case .headers:
                    APIPairsEditor(
                        pairs: binding(\.headers), keyPlaceholder: "Header", valuePlaceholder: "Value", addTitle: "Add Header", theme: theme)
                case .auth: APIAuthEditor(model: model, theme: theme)
                case .vars: vars
                case .script: scripts
                case .assert:
                    APIPairsEditor(
                        pairs: binding(\.assertions), keyPlaceholder: "res.status", valuePlaceholder: "eq 200", addTitle: "Add Assertion",
                        theme: theme, monospacedValues: true)
                case .tests:
                    APICodeView(
                        text: textBinding(\.tests), language: "javascript",
                        placeholder: "test(\"status\", () => expect(res.status).to.equal(200));", accessibilityIdentifier: "apiTests")
                case .docs:
                    APIDocsView(text: textBinding(\.docs), theme: theme)
                case .settings: settings
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
    }

    private var params: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                APISection(title: "Query", theme: theme) {
                    APIPairsEditor(
                        pairs: Binding(get: { model.file.queryParams }, set: { model.setQueryParams($0) }), keyPlaceholder: "Name",
                        valuePlaceholder: "Value", addTitle: "Add Param", theme: theme, scrolls: false)
                }
                if !model.file.pathParams.isEmpty {
                    APISection(title: "Path", theme: theme) {
                        APIPairsEditor(
                            pairs: binding(\.pathParams), keyPlaceholder: "Name", valuePlaceholder: "Value", addTitle: nil, theme: theme,
                            scrolls: false, fixedKeys: true)
                    }
                }
            }
            .padding(.vertical, 8)
        }
    }

    private var vars: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                APISection(title: "Pre Request", theme: theme) {
                    APIPairsEditor(
                        pairs: binding(\.preRequestVars), keyPlaceholder: "Name", valuePlaceholder: "Value", addTitle: "Add Variable",
                        theme: theme, scrolls: false)
                }
                APISection(title: "Post Response", theme: theme) {
                    APIPairsEditor(
                        pairs: binding(\.postResponseVars), keyPlaceholder: "Name", valuePlaceholder: "res.body.token",
                        addTitle: "Add Variable", theme: theme, scrolls: false, monospacedValues: true)
                }
            }
            .padding(.vertical, 8)
        }
    }

    private var scripts: some View {
        VSplitView {
            VStack(alignment: .leading, spacing: 0) {
                APISectionTitle(title: "Pre Request", theme: theme)
                APICodeView(text: textBinding(\.preRequestScript), language: "javascript", accessibilityIdentifier: "apiPreScript")
            }
            .frame(minHeight: 80)
            VStack(alignment: .leading, spacing: 0) {
                APISectionTitle(title: "Post Response", theme: theme)
                APICodeView(text: textBinding(\.postResponseScript), language: "javascript")
            }
            .frame(minHeight: 80)
        }
    }

    private var settings: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 10) {
                Toggle("Encode the URL", isOn: Binding(get: { model.file.encodesURL }, set: { value in model.update { $0.encodesURL = value } }))
                    .toggleStyle(.checkbox)
                    .font(.system(size: ChromeMetrics.text(12)))
                    .foregroundStyle(theme.text)
                settingNote("Spaces and characters a URL can't hold are percent-encoded before it is sent.")
                // Bruno's own keys in the file's settings block: `timeout`
                // (ms) and `followRedirects`; empty or "App's", none written.
                HStack(spacing: 8) {
                    Text("Timeout").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text).frame(width: 110, alignment: .leading)
                    TextField(
                        String("App's — \(Settings.shared.apiTimeout) s"),
                        text: Binding(
                            get: { model.file.requestTimeout.map { String($0) } ?? "" },
                            set: { text in
                                let digits = text.filter(\.isNumber)
                                model.update { $0.requestTimeout = Int(digits) }
                            })
                    )
                    .textFieldStyle(.roundedBorder)
                    .font(.system(size: ChromeMetrics.text(12), design: .monospaced))
                    .frame(width: 140)
                    .accessibilityIdentifier("apiTimeout")
                    Text("ms").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                }
                HStack(spacing: 8) {
                    Text("Redirects").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text).frame(width: 110, alignment: .leading)
                    Picker(
                        "",
                        selection: Binding(
                            get: { model.file.followsRedirects.map { $0 ? 1 : 0 } ?? -1 },
                            set: { pick in model.update { $0.followsRedirects = pick < 0 ? nil : pick == 1 } })
                    ) {
                        Text(Settings.shared.apiFollowRedirects ? "App's — follow" : "App's — don't follow").tag(-1)
                        Text("Follow").tag(1)
                        Text("Don't follow").tag(0)
                    }
                    .labelsHidden()
                    .fixedSize()
                    .accessibilityIdentifier("apiRedirects")
                }
                settingNote("Kept in the file's settings block, as Bruno keeps them; empty, the app's from Settings ▸ API Client.")
                Divider().padding(.vertical, 4)
                certificateSetting
            }
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    /// The host's certificate: checked, or let through for this collection
    /// — Overterm's own folder, never the collection's files.
    @ViewBuilder private var certificateSetting: some View {
        if let host = model.secureHost, model.collection != nil {
            Toggle(
                "Don't check \(host)'s TLS certificate in this collection",
                isOn: Binding(get: { model.hostExcepted }, set: { model.setHostExcepted($0) })
            )
            .toggleStyle(.checkbox)
            .font(.system(size: ChromeMetrics.text(12)))
            .foregroundStyle(theme.text)
            .accessibilityIdentifier("apiTLSException")
            settingNote(
                Settings.shared.apiVerifyTLS
                    ? "For a server with a self-signed certificate. Kept on this Mac, not in the collection; every other host is checked."
                    : "Settings ▸ API Client checks no certificate at all now.")
            if let problem = model.tlsProblem {
                APINoticeLine(text: problem, symbol: "exclamationmark.triangle.fill", color: APIResponseView.statusColor(500), theme: theme)
            }
        } else {
            settingNote("TLS certificates are checked as Settings ▸ API Client says; an HTTPS host can be let through here, for this collection.")
        }
    }

    private func settingNote(_ text: String) -> some View {
        Text(verbatim: text)
            .font(.system(size: ChromeMetrics.text(11)))
            .foregroundStyle(theme.text3)
            .fixedSize(horizontal: false, vertical: true)
    }

    private func binding(_ path: WritableKeyPath<BruFile, [BruPair]>) -> Binding<[BruPair]> {
        Binding(get: { model.file[keyPath: path] }, set: { value in model.update { $0[keyPath: path] = value } })
    }

    private func textBinding(_ path: WritableKeyPath<BruFile, String?>) -> Binding<String> {
        Binding(get: { model.file[keyPath: path] ?? "" }, set: { value in model.update { $0[keyPath: path] = value.isEmpty ? nil : value } })
    }
}

/// One line under the address bar: something to know before Send, said
/// in words — never a beep alone (docs/vocabulary.md, 6).
package struct APINoticeLine: View {
    package let text: String
    package let symbol: String
    package let color: Color
    @ObservedObject package var theme: ChromeTheme
    package var dismiss: (() -> Void)?

    package var body: some View {
        HStack(spacing: 6) {
            Image(systemName: symbol).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(color)
            Text(verbatim: text)
                .font(.system(size: ChromeMetrics.text(11.5)))
                .foregroundStyle(theme.text2)
                .lineLimit(2)
                .textSelection(.enabled)
            Spacer(minLength: 0)
            if let dismiss {
                Button(action: dismiss) {
                    Image(systemName: "xmark").font(.system(size: ChromeMetrics.text(9), weight: .semibold)).foregroundStyle(theme.text3)
                }
                .buttonStyle(.plain)
                .help("Dismiss")
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 4)
        .frame(minWidth: 0, maxWidth: .infinity, alignment: .leading)
    }
}

/// Method colours, as API clients have taught everyone to read them.
package enum APIMethodStyle {
    package static func color(_ method: String) -> Color {
        switch method.uppercased() {
        case "GET": Color(red: 0.35, green: 0.78, blue: 0.45)
        case "POST": Color(red: 0.96, green: 0.70, blue: 0.25)
        case "PUT": Color(red: 0.36, green: 0.62, blue: 0.98)
        case "PATCH": Color(red: 0.70, green: 0.52, blue: 0.98)
        case "DELETE": Color(red: 0.96, green: 0.40, blue: 0.40)
        case "GRPC": Color(red: 0.25, green: 0.76, blue: 0.80)
        case "WS": Color(red: 0.93, green: 0.48, blue: 0.75)
        default: Color(red: 0.6, green: 0.6, blue: 0.65)
        }
    }

    /// GET, POST, DEL… — short enough for a row.
    package static func short(_ method: String) -> String {
        switch method.uppercased() {
        case "DELETE": "DEL"
        case "OPTIONS": "OPT"
        case "PATCH": "PATCH"
        default: method.uppercased()
        }
    }
}

/// A row of tabs with what each holds counted, Bruno's way.
package struct APITabBar: View {
    package let tabs: [(id: String, title: String, count: Int)]
    @Binding package var selection: String
    @ObservedObject package var theme: ChromeTheme

    package var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 2) {
                ForEach(tabs, id: \.id) { tab in
                    Button {
                        selection = tab.id
                    } label: {
                        HStack(spacing: 4) {
                            Text(tab.title).font(.system(size: ChromeMetrics.text(11.5), weight: selection == tab.id ? .semibold : .regular))
                            if tab.count > 0 {
                                Text(verbatim: "\(tab.count)")
                                    .font(.system(size: ChromeMetrics.text(9.5), weight: .semibold))
                                    .padding(.horizontal, 4)
                                    .background(Capsule().fill(theme.iconBg))
                            }
                        }
                        .foregroundStyle(selection == tab.id ? theme.text : theme.text2)
                        .padding(.horizontal, 8)
                        .frame(height: ChromeMetrics.row(30))
                        .overlay(alignment: .bottom) {
                            Rectangle().fill(selection == tab.id ? theme.accentText : .clear).frame(height: 2)
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("apiTab-\(tab.id)")
                }
            }
            .padding(.horizontal, 6)
        }
        .frame(height: ChromeMetrics.row(30))
        .overlay(alignment: .bottom) { Rectangle().fill(theme.border).frame(height: 1) }
    }
}

package struct APISectionTitle: View {
    package let title: String
    @ObservedObject package var theme: ChromeTheme

    package var body: some View {
        Text(title.uppercased())
            .font(.system(size: ChromeMetrics.text(10), weight: .semibold))
            .foregroundStyle(theme.text3)
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
    }
}

package struct APISection<Content: View>: View {
    package let title: String
    @ObservedObject package var theme: ChromeTheme
    @ViewBuilder package var content: Content

    package var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            APISectionTitle(title: title, theme: theme)
            content
        }
    }
}

/// Key–value rows — params, headers, vars, form fields, assertions: a box
/// to switch one off (Bruno's `~`), its name, its value, ✕.
package struct APIPairsEditor: View {
    @Binding package var pairs: [BruPair]
    package let keyPlaceholder: String
    package let valuePlaceholder: String
    /// nil: rows come from elsewhere (path params come from the URL).
    package let addTitle: String?
    @ObservedObject package var theme: ChromeTheme
    package var scrolls = true
    package var fixedKeys = false
    /// Values are code (an expression, an assertion), else as typed.
    package var monospacedValues = true
    /// A trailing control per row (multipart's file picker).
    package var accessory: ((Int) -> AnyView)?
    /// A row's identity, which moves with it: rows named by their index were
    /// rebound to the next pair when one above them went, and a field still
    /// being edited then wrote its text into that other pair.
    @State private var ids: [UUID] = []

    private var rowIDs: [UUID] {
        ids.count == pairs.count ? ids : Array((ids + (0..<max(0, pairs.count - ids.count)).map { _ in UUID() }).prefix(pairs.count))
    }

    package var body: some View {
        Group {
            if scrolls {
                ScrollView { rows.padding(.vertical, 6) }
            } else {
                rows
            }
        }
        // Rows that came from elsewhere (the URL, the file reloaded) get theirs.
        .onAppear { ids = rowIDs }
        .onChange(of: pairs.count) { _, _ in if ids.count != pairs.count { ids = rowIDs } }
    }

    private var rows: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(zip(pairs.indices, rowIDs)), id: \.1) { index, _ in
                row(index)
            }
            if let addTitle {
                Button {
                    ids = rowIDs + [UUID()]
                    pairs.append(BruPair(key: "", value: ""))
                } label: {
                    Label(addTitle, systemImage: "plus")
                        .font(.system(size: ChromeMetrics.text(11.5)))
                        .foregroundStyle(theme.accentText)
                }
                .buttonStyle(.plain)
                .padding(.horizontal, 12)
                .padding(.top, 6)
                .accessibilityIdentifier("apiAdd-\(addTitle)")
            }
        }
    }

    private func row(_ index: Int) -> some View {
        HStack(spacing: 8) {
            Toggle(
                "",
                isOn: Binding(
                    get: { pairs.indices.contains(index) ? pairs[index].enabled : false },
                    set: { value in if pairs.indices.contains(index) { pairs[index].enabled = value } })
            )
            .toggleStyle(.checkbox)
            .labelsHidden()
            field(
                keyPlaceholder,
                Binding(
                    get: { pairs.indices.contains(index) ? pairs[index].key : "" },
                    set: { value in if pairs.indices.contains(index) { pairs[index].key = value } }), monospaced: true
            )
            .disabled(fixedKeys)
            .frame(maxWidth: 220)
            field(
                valuePlaceholder,
                Binding(
                    get: { pairs.indices.contains(index) ? pairs[index].value : "" },
                    set: { value in if pairs.indices.contains(index) { pairs[index].value = value } }), monospaced: monospacedValues)
            if let accessory { accessory(index) }
            if !fixedKeys {
                Button {
                    guard pairs.indices.contains(index) else { return }
                    var kept = rowIDs
                    kept.remove(at: index)
                    ids = kept
                    pairs.remove(at: index)
                } label: {
                    Image(systemName: "xmark").font(.system(size: ChromeMetrics.text(9), weight: .semibold)).foregroundStyle(theme.text3)
                }
                .buttonStyle(.plain)
                .help("Remove")
            }
        }
        .opacity(pairs.indices.contains(index) && pairs[index].enabled ? 1 : 0.55)
        .padding(.horizontal, 12)
        .frame(height: ChromeMetrics.row(28))
    }

    private func field(_ placeholder: String, _ text: Binding<String>, monospaced: Bool) -> some View {
        TextField(placeholder, text: text)
            .textFieldStyle(.plain)
            .font(.system(size: ChromeMetrics.text(12), design: monospaced ? .monospaced : .default))
            .foregroundStyle(theme.text)
            .padding(.horizontal, 6)
            .frame(height: ChromeMetrics.row(22))
            .background(RoundedRectangle(cornerRadius: 4).fill(theme.rowHover.opacity(0.6)))
    }
}

/// The Body tab: the kind of body, and the editor for that kind.
package struct APIBodyEditor: View {
    @ObservedObject package var model: APIRequestModel
    @ObservedObject package var theme: ChromeTheme

    package var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Picker("", selection: Binding(get: { model.file.bodyMode }, set: { mode in model.update { $0.bodyMode = mode } })) {
                    ForEach(BruFile.BodyMode.allCases, id: \.self) { mode in Text(mode.title).tag(mode) }
                }
                .labelsHidden()
                .fixedSize()
                .accessibilityIdentifier("apiBodyMode")
                Spacer()
                if model.file.bodyMode == .json || model.file.bodyMode == .graphql {
                    if let problem = model.prettifyProblem {
                        // Beside the button, in JSONSerialization's words.
                        Label {
                            Text(verbatim: problem).lineLimit(1).truncationMode(.middle).help(problem)
                        } icon: {
                            Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(APIResponseView.statusColor(500))
                        }
                        .font(.system(size: ChromeMetrics.text(11)))
                        .foregroundStyle(theme.text2)
                        .accessibilityIdentifier("apiPrettifyProblem")
                    }
                    Button("Prettify") { model.prettifyBody() }
                        .buttonStyle(.plain)
                        .font(.system(size: ChromeMetrics.text(11.5)))
                        .foregroundStyle(theme.accentText)
                        .accessibilityIdentifier("apiPrettify")
                }
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 6)
            content
        }
    }

    @ViewBuilder private var content: some View {
        switch model.file.bodyMode {
        case .none:
            Text("This request sends no body.")
                .font(.system(size: ChromeMetrics.text(12)))
                .foregroundStyle(theme.text3)
                .padding(12)
        case .json, .text, .xml, .sparql:
            APICodeView(text: bodyText(model.file.bodyMode), language: language, accessibilityIdentifier: "apiBody")
        case .graphql:
            VSplitView {
                APICodeView(
                    text: bodyText(.graphql), language: nil, accessibilityIdentifier: "apiGraphQL",
                    complete: { [weak model] before in model?.graphQLCompletions(before: before) ?? [] }
                )
                .frame(minHeight: 80)
                .onAppear { model.workspace?.loadGraphQLSchema(model.file, at: model.url) }
                VStack(alignment: .leading, spacing: 0) {
                    APISectionTitle(title: "Variables", theme: theme)
                    APICodeView(
                        text: Binding(
                            get: { model.file.graphQLVariables ?? "" },
                            set: { value in model.update { $0.graphQLVariables = value.isEmpty ? nil : value } }), language: "json")
                }
                .frame(minHeight: 60)
            }
        case .formUrlEncoded:
            APIPairsEditor(
                pairs: Binding(get: { model.file.formFields }, set: { value in model.update { $0.formFields = value } }), keyPlaceholder: "Name",
                valuePlaceholder: "Value", addTitle: "Add Field", theme: theme)
        case .multipartForm:
            APIPairsEditor(
                pairs: Binding(get: { model.file.multipartFields }, set: { value in model.update { $0.multipartFields = value } }),
                keyPlaceholder: "Name", valuePlaceholder: "Value or @file(path)", addTitle: "Add Field", theme: theme,
                accessory: { index in AnyView(pickFileButton(index)) })
        case .file:
            APIPairsEditor(
                pairs: Binding(get: { model.file.pairs("body:file") }, set: { value in model.update { $0.setPairs("body:file", value) } }),
                keyPlaceholder: "file", valuePlaceholder: "@file(path) @contentType(type)", addTitle: "Add File", theme: theme)
        }
    }

    private var language: String? {
        switch model.file.bodyMode {
        case .json: "json"
        case .xml: "html"
        default: nil
        }
    }

    private func bodyText(_ mode: BruFile.BodyMode) -> Binding<String> {
        Binding(get: { model.file.body(mode) ?? "" }, set: { value in model.update { $0.setBody(mode, value) } })
    }

    /// Picks a file for a multipart field: `@file(path)`, relative to the
    /// collection when it is inside it.
    private func pickFileButton(_ index: Int) -> some View {
        Button {
            let panel = NSOpenPanel()
            panel.canChooseDirectories = false
            panel.allowsMultipleSelection = false
            guard panel.runModal() == .OK, let picked = panel.url else { return }
            let root = model.workspace?.collection(containing: model.url)?.root.standardizedFileURL.path
            let path = root.flatMap { picked.path.hasPrefix($0 + "/") ? String(picked.path.dropFirst($0.count + 1)) : nil } ?? picked.path
            model.update { file in
                var fields = file.multipartFields
                guard fields.indices.contains(index) else { return }
                fields[index].value = "@file(\(path))"
                file.multipartFields = fields
            }
        } label: {
            Image(systemName: "paperclip").font(.system(size: ChromeMetrics.text(11)))
        }
        .buttonStyle(.plain)
        .help("Choose a file")
    }
}

/// The Auth tab: the mode, and its fields.
package struct APIAuthEditor: View {
    @ObservedObject package var model: APIRequestModel
    @ObservedObject package var theme: ChromeTheme
    /// The masked fields shown in the clear, by key — until the tab is left.
    @State private var revealed: Set<String> = []

    package var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Picker("", selection: Binding(get: { model.authMode }, set: { mode in model.setAuthMode(mode) })) {
                ForEach(model.authModes, id: \.self) { mode in Text(mode.title).tag(mode) }
            }
            .labelsHidden()
            .fixedSize()
            .accessibilityIdentifier("apiAuthMode")
            switch model.authMode {
            case .none:
                note("No auth is sent.")
            case .inherit:
                note(inherited)
            case .bearer:
                field("Token", "token", mode: .bearer, secure: true, revealable: true)
                secretOffer(.bearer)
            case .basic:
                field("Username", "username", mode: .basic)
                field("Password", "password", mode: .basic, secure: true)
            case .apikey:
                field("Key", "key", mode: .apikey)
                field("Value", "value", mode: .apikey, secure: true, revealable: true)
                secretOffer(.apikey)
                Picker(
                    "Add to",
                    selection: Binding(
                        get: { model.file.value("placement", in: "auth:apikey") ?? "header" },
                        set: { value in model.update { $0.setValue(value, for: "placement", in: "auth:apikey") } })
                ) {
                    Text("Header").tag("header")
                    Text("Query Params").tag("queryparams")
                }
                .fixedSize()
            case .awsv4:
                // Signed over the request as it goes (API-G4).
                field("Access Key ID", "accessKeyId", mode: .awsv4)
                field("Secret Access Key", "secretAccessKey", mode: .awsv4, secure: true, revealable: true)
                field("Session Token", "sessionToken", mode: .awsv4, secure: true, revealable: true)
                field("Service", "service", mode: .awsv4)
                field("Region", "region", mode: .awsv4)
                field("Profile Name", "profileName", mode: .awsv4)
                note("A profile isn't read from ~/.aws: use {{variables}} from the environment's secrets for the keys. Service unset: execute-api; region unset: us-east-1.")
            default:
                note("\(model.authMode.title) is kept in the file as it is; Overterm doesn't send it yet — run this request with bru.")
            }
            Spacer()
        }
        .padding(12)
    }

    private var inherited: String {
        guard let workspace = model.workspace, let collection = workspace.collection(containing: model.url) else {
            return "Inherits the auth of its folder or collection."
        }
        // The collection's and folders' files only — not setup(for:), which
        // reads the environment and the keychain, on every draw of the tab.
        var folderURLs = collection.folders(containing: model.url)
        if model.kind == .folder {
            // A folder inherits from the folders above it, not from itself.
            if !folderURLs.isEmpty { folderURLs.removeLast() }
            let above = folderURLs.compactMap(BrunoCollection.folderFile)
            let mode =
                above.reversed().first { $0.has("auth") && $0.defaultAuthMode != .inherit }?.defaultAuthMode
                ?? (collection.collectionFile.flatMap { $0.has("auth") ? $0.defaultAuthMode : nil } ?? .none)
            return mode == .none ? "Inherits — and nothing above it sets auth." : "Inherits \(mode.title) from the folder or collection above it."
        }
        let folders = folderURLs.compactMap(BrunoCollection.folderFile)
        let (_, mode) = APIRequestPlan.effectiveAuth(
            model.file,
            context: APIRequestPlan.Context(collectionRoot: collection.root, collectionFile: collection.collectionFile, folderFiles: folders))
        return mode == .none ? "Inherits — and nothing above it sets auth." : "Inherits \(mode.title) from its folder or collection."
    }

    private func note(_ text: String) -> some View {
        Text(text).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3).fixedSize(horizontal: false, vertical: true)
    }

    private func field(_ title: String, _ key: String, mode: BruFile.AuthMode, secure: Bool = false, revealable: Bool = false) -> some View {
        let binding = Binding(
            get: { model.file.value(key, in: "auth:\(mode.rawValue)") ?? "" },
            set: { value in model.update { $0.setValue(value, for: key, in: "auth:\(mode.rawValue)") } })
        let id = "\(mode.rawValue).\(key)"
        let masked = secure && !revealed.contains(id)
        return HStack(spacing: 8) {
            Text(title).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2).frame(width: 80, alignment: .leading)
            Group {
                if masked { SecureField("", text: binding) } else { TextField("", text: binding) }
            }
            .textFieldStyle(.plain)
            .font(.system(size: ChromeMetrics.text(12), design: .monospaced))
            .padding(.horizontal, 6)
            .frame(height: ChromeMetrics.row(24))
            .background(RoundedRectangle(cornerRadius: 4).fill(theme.rowHover.opacity(0.6)))
            .accessibilityIdentifier("apiAuth-\(id)")
            if revealable {
                Button {
                    if revealed.contains(id) { revealed.remove(id) } else { revealed.insert(id) }
                } label: {
                    Image(systemName: masked ? "eye" : "eye.slash").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2)
                }
                .buttonStyle(.plain)
                .help(masked ? "Show the \(title.lowercased())" : "Hide the \(title.lowercased())")
                .accessibilityLabel(Text(masked ? "Show" : "Hide"))
                .accessibilityIdentifier("apiAuthReveal-\(id)")
            }
        }
    }

    /// Under a credential typed into the file as it is: it would be
    /// committed with it — keep it in the keychain as a secret of the
    /// environment picked instead, `{{name}}` left in its place.
    @ViewBuilder private func secretOffer(_ mode: BruFile.AuthMode) -> some View {
        if let note = model.secretNote {
            APINoticeLine(text: note, symbol: "key", color: theme.text2, theme: theme, dismiss: { model.secretNote = nil })
                .padding(.leading, 76)
                .accessibilityIdentifier("apiSecretNote")
        }
        if let offer = model.secretOffer(mode) {
            HStack(spacing: 8) {
                Image(systemName: "exclamationmark.lock").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(APIResponseView.statusColor(400))
                if let environment = offer.environment {
                    Text("Written into the .bru file as it is, and committed with it.")
                        .font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2)
                    Button("Move to a Secret of “\(environment)”" as String) { model.moveToSecret(offer) }
                        .controlSize(.small)
                        .help("Keeps the value in the keychain and puts {{\(offer.name)}} in the file" as String)
                        .accessibilityIdentifier("apiMoveToSecret")
                } else {
                    Text("Written into the .bru file as it is. Pick an environment to keep it in the keychain as a secret instead.")
                        .font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .padding(.leading, 88)
            .accessibilityIdentifier("apiSecretOffer")
        }
    }
}

/// A request's (or folder's, or collection's) `docs`, as Bruno keeps them:
/// Markdown, read as it renders — the editor's preview (MarkdownRenderer),
/// no web view — and the text behind it a click away.
package struct APIDocsView: View {
    @Binding package var text: String
    @ObservedObject package var theme: ChromeTheme
    /// Shown only (a folder's, in the panel's sheet): edited in its file.
    package var readOnly = false
    @State private var editing = false

    package var body: some View {
        VStack(spacing: 0) {
            if !readOnly {
                header
            }
            content
        }
    }

    private var header: some View {
        HStack {
            Text(editing ? "Markdown" : "Docs").font(.system(size: ChromeMetrics.text(11), weight: .semibold)).foregroundStyle(theme.text3)
            Spacer()
            Button(editing ? "Done" : (text.isEmpty ? "Write Docs" : "Edit")) { editing.toggle() }
                .controlSize(.small)
                .accessibilityIdentifier("apiDocsEdit")
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
    }

    @ViewBuilder private var content: some View {
        if editing {
            APICodeView(text: $text, language: "markdown", wraps: true)
        } else if text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            VStack(spacing: 6) {
                Text("No docs").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2)
                Text("What this is for, what it needs, what it gives back — kept in the .bru file, as Bruno does.")
                    .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).multilineTextAlignment(.center)
            }
            .padding(24)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            MarkdownDocs(markdown: text).frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }
}

/// The editor's Markdown preview, for a few lines of docs.
private struct MarkdownDocs: NSViewRepresentable {
    let markdown: String

    func makeNSView(context: Context) -> MarkdownPreviewView {
        let view = MarkdownPreviewView(theme: EditorViewController.makeTheme())
        view.show(markdown)
        return view
    }

    func updateNSView(_ view: MarkdownPreviewView, context: Context) {
        view.theme = EditorViewController.makeTheme()
        view.show(markdown)
    }
}
