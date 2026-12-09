import AppKit
import SwiftUI

/// The inspector's From Server tab (API-G14): the roots the server is
/// offered, then a timeline of what it asked and told — requests with their
/// params and answers, log messages, progress — and the one picked,
/// answered by hand: a sampling reply written, an elicitation's form.
struct MCPServerRequestsView: View {
    @ObservedObject var inspector: MCPInspector
    @ObservedObject var theme: ChromeTheme
    @State private var typedRoot = ""

    private enum Row: Identifiable {
        case request(MCPInspector.ServerRequest)
        case notice(MCPInspector.ServerNotice)
        var id: UUID {
            switch self {
            case .request(let request): request.id
            case .notice(let notice): notice.id
            }
        }
        var date: Date {
            switch self {
            case .request(let request): request.date
            case .notice(let notice): notice.date
            }
        }
    }

    private var rows: [Row] {
        (inspector.serverRequests.map(Row.request) + inspector.serverNotices.map(Row.notice)).sorted { $0.date > $1.date }
    }

    var body: some View {
        VSplitView {
            VStack(alignment: .leading, spacing: 0) {
                roots
                Divider().opacity(0.3)
                timeline
            }
            .frame(minHeight: 120, idealHeight: 220, maxHeight: 320)
            if let request = inspector.request {
                ScrollView { detail(request).padding(10) }
                    .frame(minHeight: 200, maxHeight: .infinity)
            }
        }
    }

    // MARK: Roots

    private var roots: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 6) {
                Text("Roots").font(.system(size: ChromeMetrics.text(10.5), weight: .semibold)).foregroundStyle(theme.text3)
                Text(verbatim: inspector.roots.isEmpty ? "none — the server is told of no folder" : "\(inspector.roots.count)")
                    .font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3)
                Spacer()
                if let checkout = inspector.checkoutFolder, !inspector.roots.contains(MCPClient.Root(folder: checkout)) {
                    Button("Add Checkout") { inspector.addRoot(folder: checkout) }.controlSize(.mini)
                }
                Button("Add Folder…") { pickFolder() }.controlSize(.mini).accessibilityIdentifier("mcpAddRoot")
            }
            ForEach(inspector.roots, id: \.uri) { root in
                HStack(spacing: 6) {
                    Image(systemName: "folder").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                    Text(verbatim: root.uri).font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.text2).lineLimit(1)
                        .truncationMode(.middle)
                    Spacer()
                    Button {
                        inspector.removeRoot(root)
                    } label: {
                        Image(systemName: "minus.circle").font(.system(size: ChromeMetrics.text(10.5)))
                    }
                    .buttonStyle(.plain).foregroundStyle(theme.text3).help("Remove this root")
                }
            }
            HStack(spacing: 6) {
                TextField("file:///path or a path", text: $typedRoot).textFieldStyle(.roundedBorder)
                    .font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                    .onSubmit(addTyped)
                Button("Add", action: addTyped).controlSize(.small).disabled(typedRoot.trimmingCharacters(in: .whitespaces).isEmpty)
            }
        }
        .padding(.horizontal, 12).padding(.vertical, 6)
        .accessibilityIdentifier("mcpRoots")
    }

    private func addTyped() {
        inspector.addRoot(uri: typedRoot)
        typedRoot = ""
    }

    private func pickFolder() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.allowsMultipleSelection = false
        panel.prompt = "Add Root"
        guard panel.runModal() == .OK, let url = panel.url else { return }
        inspector.addRoot(folder: url)
    }

    // MARK: Timeline

    private var timeline: some View {
        VStack(spacing: 0) {
            HStack {
                Text(verbatim: "\(inspector.serverRequests.count) requests · \(inspector.serverNotices.count) notifications")
                    .font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3)
                Spacer()
                if inspector.logsOffered {
                    Menu("Log Level") {
                        ForEach(["debug", "info", "notice", "warning", "error", "critical", "alert", "emergency"], id: \.self) { level in
                            Button(level) { inspector.setLogLevel(level) }
                        }
                    }
                    .menuStyle(.borderlessButton).fixedSize().controlSize(.small)
                    .help("Ask the server to send log messages from this level up (logging/setLevel)")
                }
                Button("Clear") { inspector.clearTimeline() }.controlSize(.small)
            }
            .padding(.horizontal, 12).padding(.vertical, 4)
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    if rows.isEmpty {
                        Text("Nothing yet. A server's sampling, elicitation and roots requests, its log messages and progress show here.")
                            .font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text3).padding(12)
                    }
                    ForEach(rows) { row in
                        switch row {
                        case .request(let request): requestRow(request)
                        case .notice(let notice): noticeRow(notice)
                        }
                    }
                }
            }
            .accessibilityIdentifier("mcpServerTimeline")
        }
    }

    private func time(_ date: Date) -> String { date.formatted(date: .omitted, time: .standard) }

    private func requestRow(_ request: MCPInspector.ServerRequest) -> some View {
        HStack(spacing: 6) {
            Text(verbatim: time(request.date)).foregroundStyle(theme.text3)
            Text(verbatim: "←").foregroundStyle(theme.accentText)
            Text(verbatim: request.method).foregroundStyle(theme.text).fontWeight(.medium)
            Text(verbatim: Self.statusWord(request.status)).font(.system(size: ChromeMetrics.text(9.5), weight: .semibold))
                .foregroundStyle(request.status == .waiting ? theme.orangeText : theme.text3)
                .padding(.horizontal, 4).background(RoundedRectangle(cornerRadius: 3).fill(theme.rowHover))
            Spacer(minLength: 0)
        }
        .font(.system(size: ChromeMetrics.text(11), design: .monospaced))
        .padding(.horizontal, 12).padding(.vertical, 3)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(inspector.pickedRequest == request.id ? theme.selected : .clear)
        .contentShape(Rectangle())
        .onTapGesture { inspector.pick(request: request) }
        .accessibilityIdentifier("mcpServerRequest-\(request.method)")
    }

    private func noticeRow(_ notice: MCPInspector.ServerNotice) -> some View {
        HStack(alignment: .top, spacing: 6) {
            Text(verbatim: time(notice.date)).foregroundStyle(theme.text3)
            Text(verbatim: "·").foregroundStyle(theme.text3)
            Text(verbatim: notice.summary).foregroundStyle(theme.text2).lineLimit(3).textSelection(.enabled)
            Spacer(minLength: 0)
        }
        .font(.system(size: ChromeMetrics.text(10.5), design: .monospaced))
        .padding(.horizontal, 12).padding(.vertical, 2)
    }

    static func statusWord(_ status: MCPInspector.ServerRequest.Status) -> String {
        switch status {
        case .waiting: "waiting for you"
        case .answered(let value): value["error"] != .null ? "refused" : value["action"].string.map { "answered: \($0)" } ?? "answered"
        case .ended(let reason): reason.hasPrefix("Timed out") ? "timed out" : "cancelled"
        }
    }

    // MARK: The request picked

    @ViewBuilder private func detail(_ request: MCPInspector.ServerRequest) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text(verbatim: request.method).font(.system(size: ChromeMetrics.text(12), weight: .semibold, design: .monospaced))
                Text(verbatim: "id \(MCPElicitationForm.display(request.requestID))").font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3)
                Spacer()
            }
            if let server = inspector.selected {
                Text(verbatim: "Asked by \(server.name)").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2)
            }
            if case .ended(let reason) = request.status {
                Text(verbatim: reason).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.orangeText)
            }
            switch request.method {
            case "sampling/createMessage": sampling(request)
            case "elicitation/create": elicitation(request)
            default: EmptyView()
            }
            DisclosureGroup("Params") {
                Text(verbatim: request.params.pretty).font(.system(size: ChromeMetrics.text(10.5), design: .monospaced)).foregroundStyle(theme.text2)
                    .textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
            }
            .font(.system(size: ChromeMetrics.text(11)))
            .accessibilityIdentifier("mcpServerRequestParams")
            if case .answered(let value) = request.status {
                DisclosureGroup("Answer sent") {
                    Text(verbatim: value.pretty).font(.system(size: ChromeMetrics.text(10.5), design: .monospaced)).foregroundStyle(theme.text2)
                        .textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
                }
                .font(.system(size: ChromeMetrics.text(11)))
            }
        }
    }

    @ViewBuilder private func sampling(_ request: MCPInspector.ServerRequest) -> some View {
        let asked = MCPSamplingRequest.make(request.params)
        VStack(alignment: .leading, spacing: 6) {
            if let system = asked.systemPrompt {
                Text(verbatim: "system: \(system)").font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.text3)
                    .textSelection(.enabled)
            }
            ForEach(Array(asked.messages.enumerated()), id: \.offset) { _, message in
                Text(verbatim: "\(message.role): \(message.text)").font(.system(size: ChromeMetrics.text(11.5), design: .monospaced))
                    .foregroundStyle(theme.text).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
            }
            Text(
                verbatim: [asked.maxTokens.map { "at most \($0) tokens" }, asked.modelHints.isEmpty ? nil : "hints: " + asked.modelHints.joined(separator: ", ")]
                    .compactMap { $0 }.joined(separator: " · ")
            )
            .font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3)
            if request.status == .waiting {
                Divider().opacity(0.3)
                Text("Your reply — written by hand; no model is called.").font(.system(size: ChromeMetrics.text(10.5), weight: .semibold))
                    .foregroundStyle(theme.text3)
                HStack {
                    TextField("Model", text: $inspector.samplingModel).textFieldStyle(.roundedBorder).accessibilityIdentifier("mcpSamplingModel")
                    Picker("Role", selection: $inspector.samplingRole) {
                        Text("assistant").tag("assistant")
                        Text("user").tag("user")
                    }
                    .fixedSize()
                }
                TextEditor(text: $inspector.samplingText).font(.system(size: ChromeMetrics.text(11.5), design: .monospaced)).frame(minHeight: 80)
                    .overlay(RoundedRectangle(cornerRadius: 4).stroke(theme.border))
                    .accessibilityIdentifier("mcpSamplingText")
                HStack {
                    Spacer()
                    Button("Decline") { inspector.declineSampling() }.accessibilityIdentifier("mcpSamplingDecline")
                    Button("Send Reply") { inspector.sendSampling() }.keyboardShortcut(.return, modifiers: .command)
                        .accessibilityIdentifier("mcpSamplingSend")
                }
            }
        }
    }

    @ViewBuilder private func elicitation(_ request: MCPInspector.ServerRequest) -> some View {
        let form = MCPElicitationForm.make(request.params)
        VStack(alignment: .leading, spacing: 8) {
            Text(verbatim: form.message).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text).textSelection(.enabled)
            if request.status == .waiting {
                ForEach(form.fields) { field in fieldRow(field) }
                if !form.unsupported.isEmpty {
                    Text(verbatim: "Not shown — not a primitive field: " + form.unsupported.joined(separator: ", "))
                        .font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.orangeText)
                }
                if !inspector.elicitationProblems.isEmpty {
                    VStack(alignment: .leading, spacing: 2) {
                        ForEach(inspector.elicitationProblems, id: \.self) { problem in
                            Label(problem, systemImage: "exclamationmark.circle").font(.system(size: ChromeMetrics.text(11)))
                        }
                    }
                    .foregroundStyle(DiffColors.removed)
                }
                HStack {
                    Spacer()
                    Button("Cancel") { inspector.answerElicitation("cancel") }.help("Dismiss it without a choice (action: cancel)")
                    Button("Decline") { inspector.answerElicitation("decline") }.help("Refuse it (action: decline)")
                    Button("Accept") { inspector.answerElicitation("accept") }.keyboardShortcut(.return, modifiers: .command)
                        .help("Send what the form says (action: accept)").accessibilityIdentifier("mcpElicitationAccept")
                }
            }
        }
        .accessibilityIdentifier("mcpElicitationForm")
    }

    private func fieldRow(_ field: MCPElicitationForm.Field) -> some View {
        let value = inspector.elicitationValues[field.name]
        return VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 8) {
                HStack(spacing: 2) {
                    Text(verbatim: field.title).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text)
                    if field.required { Text(verbatim: "*").foregroundStyle(DiffColors.removed).help("Required") }
                }
                .frame(width: 140, alignment: .leading)
                switch field.kind {
                case .boolean:
                    Toggle("", isOn: Binding(get: { value?.bool == true }, set: { inspector.elicitationValues[field.name] = .bool($0) }))
                        .toggleStyle(.switch).controlSize(.mini).labelsHidden()
                    Spacer()
                case .choice(let choices):
                    Picker("", selection: Binding(get: { value?.string ?? "" }, set: { inspector.elicitationValues[field.name] = $0.isEmpty ? nil : .string($0) })) {
                        Text("—").tag("")
                        ForEach(choices, id: \.self) { choice in Text(verbatim: choice.title).tag(choice.value) }
                    }
                    .labelsHidden().fixedSize()
                    Spacer()
                case .choices(let choices, _, _):
                    let picked = Set(value?.array?.compactMap(\.string) ?? [])
                    VStack(alignment: .leading, spacing: 2) {
                        ForEach(choices, id: \.self) { choice in
                            Toggle(
                                choice.title,
                                isOn: Binding(
                                    get: { picked.contains(choice.value) },
                                    set: { on in
                                        var now = picked
                                        if on { now.insert(choice.value) } else { now.remove(choice.value) }
                                        inspector.elicitationValues[field.name] = .array(choices.filter { now.contains($0.value) }.map { .string($0.value) })
                                    })
                            )
                            .toggleStyle(.checkbox)
                        }
                    }
                    Spacer()
                case .string, .number:
                    TextField(
                        placeholder(field),
                        text: Binding(
                            get: { MCPElicitationForm.display(value) },
                            set: { inspector.elicitationValues[field.name] = MCPElicitationForm.value($0, for: field) })
                    )
                    .textFieldStyle(.roundedBorder).font(.system(size: ChromeMetrics.text(11.5), design: .monospaced))
                    .accessibilityIdentifier("mcpElicitationField-\(field.name)")
                }
            }
            if !field.description.isEmpty {
                Text(verbatim: field.description).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3).lineLimit(2)
                    .padding(.leading, 148)
            }
        }
    }

    private func placeholder(_ field: MCPElicitationForm.Field) -> String {
        switch field.kind {
        case .string(let format, _, _, _): format ?? "text"
        case .number(let integer, _, _): integer ? "whole number" : "number"
        default: ""
        }
    }
}

/// A server that answered 401: sign in with OAuth (MCP authorization), its
/// browser step in the system's sign-in sheet — or, where the authorization
/// server registers no clients, a client ID typed first.
struct MCPSignInView: View {
    @ObservedObject var inspector: MCPInspector
    @ObservedObject var theme: ChromeTheme
    let server: MCPServerConfig
    let message: String
    let issuer: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(verbatim: message).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2).textSelection(.enabled)
            if issuer != nil {
                TextField("Client ID", text: $inspector.typedClientID).textFieldStyle(.roundedBorder).frame(maxWidth: 360)
                    .accessibilityIdentifier("mcpClientID")
            }
            HStack {
                Button(inspector.signingIn ? "Signing In…" : "Sign In…") { inspector.signIn(server) }
                    .disabled(inspector.signingIn || (issuer != nil && inspector.typedClientID.trimmingCharacters(in: .whitespaces).isEmpty))
                    .keyboardShortcut(.defaultAction)
                    .accessibilityIdentifier("mcpSignIn")
                Button("Try Again") { inspector.connect(server) }.disabled(inspector.signingIn)
            }
            Text("The sign-in opens in the system's sign-in sheet; the tokens go to your keychain, never to a file or the log.")
                .font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3)
            Spacer()
        }
        .padding(16)
    }
}
