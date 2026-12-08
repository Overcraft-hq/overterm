import AppKit
import SwiftUI

/// A Bruno gRPC request in the editor: its server and method on top (the
/// methods as reflection or the collection's .proto files say), its
/// messages as JSON, its metadata, auth and docs — and what came back: the
/// status, every message (a stream's as they arrive), headers and trailers.
/// A stream is held open (API-G13): its replies listed as they come, a
/// client or bidi stream's messages sent one at a time with each message's
/// Send, then Finish Sending — or Cancel.
package struct GRPCRequestView: View {
    @ObservedObject package var model: APIRequestModel
    @ObservedObject package var workspace: APIWorkspace
    @ObservedObject package var stream: GRPCStreamSession
    @ObservedObject package var theme: ChromeTheme
    @State private var tab = "messages"
    @State private var responseTab = "messages"

    private var schema: GRPCSchemaState? { workspace.grpcSchema(model.file, at: model.url) }
    private var registry: Protobuf.Registry? { if case .loaded(let registry)? = schema { registry } else { nil } }
    private var result: GRPCResult? { workspace.grpcResult(for: model.url) }
    private var method: Protobuf.Method? { registry?.method(path: model.file.grpcMethod)?.1 }
    private var streamsIn: Bool { method?.clientStreaming ?? (model.file.grpcMethodType == "client-streaming" || model.file.grpcMethodType == "bidi-streaming") }
    private var kind: String { method?.kind ?? model.file.grpcMethodType }
    /// Shown as an open stream: a streaming method's call going on or
    /// ended here, or none called yet.
    private var showsStream: Bool { APIWorkspace.isStreaming(kind) && (stream.state != .idle || result == nil) }
    private var busy: Bool { result?.running == true || stream.isActive }

    package var body: some View {
        VStack(spacing: 0) {
            addressBar
            Rectangle().fill(theme.border).frame(height: 1)
            VSplitView {
                requestPane.frame(minWidth: 0, maxWidth: .infinity, minHeight: 140, idealHeight: 260)
                responsePane.frame(minWidth: 0, maxWidth: .infinity, minHeight: 160)
            }
        }
        .frame(minWidth: 0, maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .clipped()
        .background(theme.term)
        .onAppear { workspace.loadGRPCSchema(model.file, at: model.url) }
    }

    // MARK: Address, method, Invoke

    private var addressBar: some View {
        HStack(spacing: 8) {
            Text("gRPC").font(.system(size: ChromeMetrics.text(11), weight: .bold, design: .monospaced)).foregroundStyle(APIMethodStyle.color("GRPC"))
            TextField(
                "grpc://localhost:50051", text: Binding(get: { model.file.grpcURL }, set: { value in model.update { $0.grpcURL = value } })
            )
            .textFieldStyle(.plain)
            .font(.system(size: ChromeMetrics.text(12), design: .monospaced))
            .foregroundStyle(theme.text)
            .onSubmit { workspace.loadGRPCSchema(model.file, at: model.url, force: true) }
            .accessibilityIdentifier("grpcURL")
            methodMenu
            Button {
                if busy { workspace.cancelGRPC(model.url) } else { workspace.sendGRPC(model.file, at: model.url) }
            } label: {
                HStack(spacing: 4) {
                    if result?.running == true || stream.state == .connecting { ProgressView().controlSize(.small).scaleEffect(0.7) }
                    Text(busy ? "Cancel" : "Invoke").font(.system(size: ChromeMetrics.text(12), weight: .semibold))
                }
                .padding(.horizontal, 10)
                .frame(height: ChromeMetrics.row(24))
                .background(RoundedRectangle(cornerRadius: 6).fill(busy ? theme.rowHover : theme.accentText.opacity(0.22)))
            }
            .buttonStyle(.plain)
            .keyboardShortcut(.return, modifiers: .command)
            .help(busy ? "End the call — ⌘↩" : APIWorkspace.isStreaming(kind) ? "Open the stream — ⌘↩" : "Call the method — ⌘↩")
            .accessibilityIdentifier("grpcInvoke")
            Menu {
                Button("Read the Methods Again") { workspace.loadGRPCSchema(model.file, at: model.url, force: true) }
                Button("Reveal in Finder") { NSWorkspace.shared.activateFileViewerSelecting([model.url]) }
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

    private var methodMenu: some View {
        Menu {
            switch schema {
            case .loaded(let registry):
                ForEach(registry.services, id: \.fullName) { service in
                    Section(service.fullName) {
                        ForEach(service.methods, id: \.name) { method in
                            Button("\(method.name)  ·  \(method.kind)" as String) { pick("/\(service.fullName)/\(method.name)", method, registry) }
                        }
                    }
                }
                if registry.services.isEmpty { Text("No services") }
            case .loading: Text("Reading the methods…")
            case .failed(let message): Text(verbatim: message)
            case nil: Text("Type the server's address first")
            }
            Divider()
            Button("Read the Methods Again") { workspace.loadGRPCSchema(model.file, at: model.url, force: true) }
        } label: {
            HStack(spacing: 4) {
                if case .loading = schema { ProgressView().controlSize(.mini) }
                if case .failed = schema { Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(DiffColors.removed) }
                Text(verbatim: model.file.grpcMethod.isEmpty ? "Method" : String(model.file.grpcMethod.split(separator: "/").last ?? ""))
                    .font(.system(size: ChromeMetrics.text(12), weight: .medium, design: .monospaced)).lineLimit(1)
                Text(verbatim: model.file.grpcMethodType).font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
            }
        }
        .menuStyle(.borderlessButton)
        .fixedSize()
        .help(model.file.grpcMethod.isEmpty ? "The methods, from the server's reflection or the collection's .proto files" : model.file.grpcMethod)
        .accessibilityIdentifier("grpcMethod")
    }

    /// The method picked: its kind written, and an empty message a start.
    private func pick(_ path: String, _ method: Protobuf.Method, _ registry: Protobuf.Registry) {
        model.update { file in
            file.grpcMethod = path
            file.grpcMethodType = method.kind
            let empty = file.grpcMessages.allSatisfy { $0.content.trimmingCharacters(in: .whitespacesAndNewlines) == "{}" || $0.content.isEmpty }
            if empty {
                file.grpcMessages = [.init(name: "message 1", content: Protobuf.skeleton(method.input, registry: registry).pretty)]
            }
        }
    }

    // MARK: The request's tabs

    private var requestPane: some View {
        VStack(spacing: 0) {
            APITabBar(
                tabs: [
                    ("messages", streamsIn ? "Messages" : "Message", model.file.grpcMessages.count > 1 ? model.file.grpcMessages.count : 0),
                    ("metadata", "Metadata", model.file.metadata.filter(\.enabled).count), ("auth", "Auth", 0),
                    ("docs", "Docs", model.file.docs?.isEmpty == false ? 1 : 0),
                ],
                selection: $tab, theme: theme)
            Group {
                switch tab {
                case "metadata":
                    APIPairsEditor(
                        pairs: Binding(get: { model.file.metadata }, set: { value in model.update { $0.metadata = value } }), keyPlaceholder: "Key",
                        valuePlaceholder: "Value", addTitle: "Add Metadata", theme: theme)
                case "auth": APIAuthEditor(model: model, theme: theme)
                case "docs":
                    APIDocsView(text: Binding(get: { model.file.docs ?? "" }, set: { value in model.update { $0.docs = value } }), theme: theme)
                default: messages
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
    }

    private var messages: some View {
        let list = model.file.grpcMessages
        return VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 8) {
                if let method, let registry {
                    Text(verbatim: String(method.input.dropFirst())).font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.text3)
                    Button("Example") {
                        let skeleton = Protobuf.skeleton(method.input, registry: registry).pretty
                        model.update { $0.grpcMessages = [.init(name: list.first?.name ?? "message 1", content: skeleton)] + Array(list.dropFirst()) }
                    }
                    .controlSize(.small)
                    .help("Every field of \(method.input.dropFirst()), empty, to fill in" as String)
                }
                Spacer()
                if stream.canSend {
                    Button("Finish Sending") { workspace.finishGRPCStream(model.url) }
                        .controlSize(.small)
                        .help("Half-close: no more messages; the server answers and ends the call")
                        .accessibilityIdentifier("grpcFinish")
                }
                if streamsIn {
                    Button {
                        model.update { $0.grpcMessages = list + [.init(name: "message \(list.count + 1)", content: list.last?.content ?? "{}")] }
                    } label: {
                        Label("Add Message", systemImage: "plus")
                    }
                    .controlSize(.small)
                    .help("A client stream sends them in order, then ends")
                }
            }
            .padding(.horizontal, 10).padding(.vertical, 6)
            if streamsIn && (list.count > 1 || stream.canSend) {
                ScrollView {
                    VStack(spacing: 6) {
                        ForEach(Array(list.enumerated()), id: \.offset) { index, _ in messageEditor(index, removable: list.count > 1).frame(height: 110) }
                    }
                    .padding(.horizontal, 10)
                }
            } else {
                messageEditor(0, removable: false)
            }
        }
    }

    private func messageEditor(_ index: Int, removable: Bool) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            if removable || stream.canSend {
                HStack {
                    Text(verbatim: model.file.grpcMessages[safe: index]?.name ?? "").font(.system(size: ChromeMetrics.text(10.5), weight: .semibold))
                        .foregroundStyle(theme.text3)
                    Spacer()
                    if stream.canSend {
                        Button("Send") { workspace.sendGRPCStreamMessage(model.file, index: index, at: model.url) }
                            .controlSize(.small)
                            .help("Send this message on the open stream")
                            .accessibilityIdentifier("grpcSend\(index)")
                    }
                    if removable {
                        Button {
                            model.update { file in
                                var all = file.grpcMessages
                                if all.indices.contains(index) { all.remove(at: index) }
                                file.grpcMessages = all
                            }
                        } label: {
                            Image(systemName: "minus.circle")
                        }
                        .buttonStyle(.plain).foregroundStyle(theme.text3)
                    }
                }
            }
            APICodeView(
                text: Binding(
                    get: { model.file.grpcMessages[safe: index]?.content ?? "{}" },
                    set: { value in
                        model.update { file in
                            var all = file.grpcMessages
                            if all.isEmpty { all = [.init(name: "message 1", content: "{}")] }
                            if all.indices.contains(index) { all[index].content = value }
                            file.grpcMessages = all
                        }
                    }), language: "json", accessibilityIdentifier: "grpcMessage\(index)")
        }
    }

    // MARK: What came back

    private var responsePane: some View {
        VStack(spacing: 0) {
            Rectangle().fill(theme.border).frame(height: 1)
            if showsStream {
                streamPane
            } else if let result {
                HStack(spacing: 10) {
                    if result.running {
                        ProgressView().controlSize(.mini)
                        Text("Calling…").foregroundStyle(theme.text3)
                    } else if let error = result.error {
                        Text(verbatim: error).foregroundStyle(DiffColors.removed).lineLimit(2).textSelection(.enabled)
                    } else {
                        Text(verbatim: "\(result.statusName)").font(.system(size: ChromeMetrics.text(12), weight: .bold, design: .monospaced))
                            .foregroundStyle(result.succeeded ? TabStatusStyle.done : DiffColors.removed)
                            .accessibilityIdentifier("grpcStatus")
                        if !result.statusMessage.isEmpty { Text(verbatim: result.statusMessage).foregroundStyle(theme.text2).lineLimit(1).textSelection(.enabled) }
                    }
                    Spacer()
                    Text(verbatim: "\(result.received.count) received").foregroundStyle(theme.text3)
                    if !result.running { Text(verbatim: InfoText.duration(result.duration)).foregroundStyle(theme.text3) }
                }
                .font(.system(size: ChromeMetrics.text(11.5)))
                .padding(.horizontal, 10).frame(height: ChromeMetrics.row(30))
                APITabBar(
                    tabs: [("messages", "Response", result.received.count), ("headers", "Headers", result.headers.count + result.trailers.count), ("sent", "Sent", result.sent.count)],
                    selection: $responseTab, theme: theme)
                switch responseTab {
                case "headers":
                    APICodeView(
                        text: .constant((["# Headers"] + result.headers + ["", "# Trailers"] + result.trailers).joined(separator: "\n")), language: nil,
                        editable: false)
                case "sent":
                    APICodeView(text: .constant(result.sent.map(\.pretty).joined(separator: "\n\n")), language: "json", editable: false)
                default:
                    APICodeView(
                        text: .constant(result.received.map(\.pretty).joined(separator: "\n\n")), language: "json", editable: false,
                        accessibilityIdentifier: "grpcResponse")
                }
            } else {
                VStack(spacing: 4) {
                    Text("⌘↩ calls the method").foregroundStyle(theme.text3)
                    Text(verbatim: sourceNote).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                }
                .font(.system(size: ChromeMetrics.text(12)))
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
    }

    /// The open stream's transcript: each message sent and received as
    /// it went, newest at the bottom, the last `GRPCStreamSession.limit`.
    @ViewBuilder private var streamPane: some View {
        HStack(spacing: 10) {
            if stream.state == .connecting { ProgressView().controlSize(.mini) }
            Circle().fill(streamColor).frame(width: 7, height: 7)
            Text(verbatim: streamText)
                .font(.system(size: ChromeMetrics.text(12), weight: .medium))
                .foregroundStyle(theme.text)
                .lineLimit(2)
                .textSelection(.enabled)
                .accessibilityIdentifier("grpcStreamStatus")
            Spacer()
            Text(verbatim: "\(stream.sentCount) sent · \(stream.receivedCount) received").foregroundStyle(theme.text3)
            Button("Clear") { stream.clear() }.controlSize(.small).disabled(stream.transcript.isEmpty)
        }
        .font(.system(size: ChromeMetrics.text(11.5)))
        .padding(.horizontal, 10).frame(height: ChromeMetrics.row(30))
        if stream.dropped > 0 {
            Text(verbatim: Self.droppedNote(stream.dropped))
                .font(.system(size: ChromeMetrics.text(11)))
                .foregroundStyle(theme.text3)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 12)
                .accessibilityIdentifier("grpcDropped")
        }
        APITabBar(
            tabs: [("messages", "Messages", stream.transcript.count), ("headers", "Headers", stream.headers.count + stream.trailers.count)],
            selection: $responseTab, theme: theme)
        switch responseTab {
        case "headers":
            APICodeView(
                text: .constant((["# Headers"] + stream.headers + ["", "# Trailers"] + stream.trailers).joined(separator: "\n")), language: nil,
                editable: false)
        default:
            APITimedList(
                rows: stream.transcript.map(row), followsEnd: true,
                empty: streamsIn ? "⌘↩ opens the stream; then each message's Send sends it, and Finish Sending ends your side." : "⌘↩ calls; each reply is listed as it comes.",
                theme: theme
            )
            .accessibilityIdentifier("grpcTranscript")
        }
    }

    /// Said over the transcript when its front was let go.
    package nonisolated static func droppedNote(_ count: Int) -> String {
        "\(count) earlier line\(count == 1 ? "" : "s") let go — the stream keeps the last \(GRPCStreamSession.limit)."
    }

    private func row(_ entry: APIWebSocketEntry) -> APITimedList.Row {
        switch entry.kind {
        case .sent: APITimedList.Row(id: entry.id, at: entry.at, label: "↑", labelColor: theme.accentText, text: entry.shown)
        case .received: APITimedList.Row(id: entry.id, at: entry.at, label: "↓", labelColor: TabStatusStyle.done, text: entry.shown)
        case .event: APITimedList.Row(id: entry.id, at: entry.at, label: "•", labelColor: theme.text3, text: entry.text, textColor: theme.text3)
        case .error: APITimedList.Row(id: entry.id, at: entry.at, label: "!", labelColor: DiffColors.removed, text: entry.text, textColor: DiffColors.removed)
        }
    }

    private var streamText: String {
        switch stream.state {
        case .idle: "Not called"
        case .connecting: "Calling \(stream.method)…"
        case .open: streamsIn ? "Open — sending" : "Open"
        case .receiving: "Waiting for the server"
        case .ended(let why): why
        }
    }

    private var streamColor: Color {
        switch stream.state {
        case .open, .receiving: TabStatusStyle.done
        case .connecting: TabStatusStyle.working
        case .idle: theme.text3
        case .ended: stream.status == 0 ? TabStatusStyle.done : theme.text3
        }
    }

    /// Where the methods come from, said.
    private var sourceNote: String {
        let plan = try? workspace.grpcPlan(model.file, at: model.url)
        let protos = plan?.protoFiles ?? []
        let source = protos.isEmpty ? "Methods from the server's reflection" : "Methods from \(protos.map(\.lastPathComponent).joined(separator: ", ")), by protoc"
        guard let identity = plan?.clientCertificate else { return source }
        return source + " · client certificate \(identity.summary) (bruno.json, \(identity.domain))"
    }
}
