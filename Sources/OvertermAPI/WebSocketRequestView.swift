import AppKit
import SwiftUI

/// A Bruno WebSocket request in the editor: its address and Connect on top,
/// the message composer (Bruno's `body:ws` messages — JSON, text or XML),
/// its headers, auth and docs; under them the transcript of what went over
/// the socket, each line with its time, newest at the bottom.
package struct WebSocketRequestView: View {
    @ObservedObject package var model: APIRequestModel
    @ObservedObject package var workspace: APIWorkspace
    @ObservedObject package var session: APIWebSocketSession
    @ObservedObject package var theme: ChromeTheme
    @State private var tab = "message"
    @State private var responseTab = "messages"
    @State private var prettifyProblem: String?

    private var messages: [BruFile.WebSocketMessage] { model.file.webSocketMessages }
    private var index: Int { model.webSocketMessageIndex }
    private var message: BruFile.WebSocketMessage? { messages[safe: index] }

    package var body: some View {
        VStack(spacing: 0) {
            addressBar
            if !model.undefinedVariables.isEmpty {
                Text(verbatim: "Not defined: " + model.undefinedVariables.map { "{{\($0)}}" }.joined(separator: ", "))
                    .font(.system(size: ChromeMetrics.text(11)))
                    .foregroundStyle(DiffColors.removed)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 12)
                    .padding(.bottom, 4)
            }
            Rectangle().fill(theme.border).frame(height: 1)
            VSplitView {
                requestPane.frame(minWidth: 0, maxWidth: .infinity, minHeight: 140, idealHeight: 260)
                transcriptPane.frame(minWidth: 0, maxWidth: .infinity, minHeight: 160)
            }
        }
        .frame(minWidth: 0, maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .clipped()
        .background(theme.term)
    }

    // MARK: Address and Connect

    private var addressBar: some View {
        HStack(spacing: 8) {
            Text("WS").font(.system(size: ChromeMetrics.text(11), weight: .bold, design: .monospaced)).foregroundStyle(APIMethodStyle.color("WS"))
            TextField("ws://localhost:8080/socket", text: Binding(get: { model.file.url }, set: { value in model.setURL(value) }))
                .textFieldStyle(.plain)
                .font(.system(size: ChromeMetrics.text(12), design: .monospaced))
                .foregroundStyle(theme.text)
                .onSubmit { if !session.isActive { workspace.connectWebSocket(model.file, at: model.url) } }
                .accessibilityIdentifier("wsURL")
            Button {
                if session.isActive { workspace.disconnectWebSocket(model.url) } else { workspace.connectWebSocket(model.file, at: model.url) }
            } label: {
                HStack(spacing: 4) {
                    if session.state == .connecting { ProgressView().controlSize(.small).scaleEffect(0.7) }
                    Text(session.isActive ? "Disconnect" : "Connect").font(.system(size: ChromeMetrics.text(12), weight: .semibold))
                }
                .padding(.horizontal, 10)
                .frame(height: ChromeMetrics.row(24))
                .background(RoundedRectangle(cornerRadius: 6).fill(session.isActive ? theme.rowHover : theme.accentText.opacity(0.22)))
            }
            .buttonStyle(.plain)
            .help(session.isActive ? "Close the socket" : "Open the socket — ⌘↩")
            .accessibilityIdentifier("wsConnect")
            Menu {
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

    // MARK: The request's tabs

    private var requestPane: some View {
        VStack(spacing: 0) {
            APITabBar(
                tabs: [
                    ("message", "Message", messages.count > 1 ? messages.count : 0), ("headers", "Headers", model.count(.headers)),
                    ("auth", "Auth", 0), ("docs", "Docs", model.file.docs?.isEmpty == false ? 1 : 0),
                ],
                selection: $tab, theme: theme)
            Group {
                switch tab {
                case "headers":
                    APIPairsEditor(
                        pairs: Binding(get: { model.file.headers }, set: { value in model.update { $0.headers = value } }), keyPlaceholder: "Header",
                        valuePlaceholder: "Value", addTitle: "Add Header", theme: theme)
                case "auth": APIAuthEditor(model: model, theme: theme)
                case "docs":
                    APIDocsView(text: Binding(get: { model.file.docs ?? "" }, set: { value in model.update { $0.docs = value } }), theme: theme)
                default: composer
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
    }

    private var composer: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 8) {
                if messages.count > 1 {
                    Menu {
                        ForEach(Array(messages.enumerated()), id: \.offset) { offset, message in
                            Button(message.name.isEmpty ? "message \(offset + 1)" : message.name) { select(offset) }
                        }
                    } label: {
                        Text(verbatim: message?.name ?? "").font(.system(size: ChromeMetrics.text(11.5), weight: .medium))
                    }
                    .menuStyle(.borderlessButton)
                    .fixedSize()
                    .help("The messages this request keeps; the one shown is sent")
                }
                Picker("", selection: Binding(get: { message?.type.isEmpty == false ? message!.type : "text" }, set: { value in edit { $0.type = value } })) {
                    Text("JSON").tag("json")
                    Text("Text").tag("text")
                    Text("XML").tag("xml")
                }
                .labelsHidden()
                .pickerStyle(.segmented)
                .fixedSize()
                .accessibilityIdentifier("wsMessageType")
                if message?.type == "json" {
                    Button("Prettify") { prettify() }.controlSize(.small).help("Indent the JSON")
                }
                if let prettifyProblem {
                    Text(verbatim: prettifyProblem).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(DiffColors.removed).lineLimit(1)
                }
                Spacer()
                Button {
                    model.update { file in
                        var all = file.webSocketMessages
                        for offset in all.indices { all[offset].selected = false }
                        all.append(.init(name: "message \(all.count + 1)", type: message?.type ?? "json", content: message?.content ?? "{}", selected: true))
                        file.webSocketMessages = all
                    }
                } label: {
                    Label("Add Message", systemImage: "plus")
                }
                .controlSize(.small)
                .help("Another message kept in the request, to send when you pick it")
                if messages.count > 1 {
                    Button {
                        model.update { file in
                            var all = file.webSocketMessages
                            guard all.indices.contains(index) else { return }
                            all.remove(at: index)
                            if !all.isEmpty { all[min(index, all.count - 1)].selected = true }
                            file.webSocketMessages = all
                        }
                    } label: {
                        Image(systemName: "minus.circle")
                    }
                    .buttonStyle(.plain).foregroundStyle(theme.text3)
                    .help("Remove this message from the request")
                }
                Button("Send") { workspace.sendWebSocketMessage(model.file, index: index, at: model.url) }
                    .controlSize(.small)
                    .keyboardShortcut(.return, modifiers: .command)
                    .disabled(!session.isOpen)
                    .help(session.isOpen ? "Send this message — ⌘↩" : "Connect first")
                    .accessibilityIdentifier("wsSend")
            }
            .padding(.horizontal, 10).padding(.vertical, 6)
            APICodeView(
                text: Binding(get: { message?.content ?? "" }, set: { value in edit { $0.content = value } }),
                language: message?.type == "json" ? "json" : message?.type == "xml" ? "xml" : nil, accessibilityIdentifier: "wsMessage")
        }
    }

    /// The message shown changed: an edit to its `body:ws` block.
    private func edit(_ change: (inout BruFile.WebSocketMessage) -> Void) {
        prettifyProblem = nil
        let at = index
        model.update { file in
            var all = file.webSocketMessages
            if all.isEmpty { all = [.init(name: "message 1", type: "json", content: "", selected: true)] }
            guard all.indices.contains(at) else { return }
            change(&all[at])
            file.webSocketMessages = all
        }
    }

    /// The message picked is the one shown, as Bruno marks it: `selected: true`.
    private func select(_ offset: Int) {
        model.update { file in
            var all = file.webSocketMessages
            for index in all.indices { all[index].selected = index == offset }
            file.webSocketMessages = all
        }
    }

    private func prettify() {
        do {
            let pretty = try APIRequestModel.prettyJSON(message?.content ?? "")
            edit { $0.content = pretty }
        } catch {
            prettifyProblem = error.localizedDescription
        }
    }

    // MARK: What went over the socket

    private var transcriptPane: some View {
        VStack(spacing: 0) {
            Rectangle().fill(theme.border).frame(height: 1)
            HStack(spacing: 10) {
                if session.state == .connecting { ProgressView().controlSize(.mini) }
                Circle().fill(statusColor).frame(width: 7, height: 7)
                Text(verbatim: statusText)
                    .font(.system(size: ChromeMetrics.text(12), weight: .medium))
                    .foregroundStyle(theme.text)
                    .lineLimit(2)
                    .textSelection(.enabled)
                    .accessibilityIdentifier("wsStatus")
                Spacer()
                Text(verbatim: "\(session.sentCount) sent · \(session.receivedCount) received").foregroundStyle(theme.text3)
                Button("Clear") { session.clear() }.controlSize(.small).disabled(session.transcript.isEmpty)
            }
            .font(.system(size: ChromeMetrics.text(11.5)))
            .padding(.horizontal, 10).frame(height: ChromeMetrics.row(30))
            if session.dropped > 0 {
                Text(verbatim: Self.droppedNote(session.dropped))
                    .font(.system(size: ChromeMetrics.text(11)))
                    .foregroundStyle(theme.text3)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 12)
                    .accessibilityIdentifier("wsDropped")
            }
            APITabBar(tabs: [("messages", "Messages", session.transcript.count), ("handshake", "Handshake", session.handshake.count)], selection: $responseTab, theme: theme)
            switch responseTab {
            case "handshake":
                APICodeView(text: .constant(session.handshake.joined(separator: "\n")), language: nil, editable: false)
            default:
                APITimedList(rows: session.transcript.map(row), followsEnd: true, empty: "⌘↩ connects; then each message sent and received is here.", theme: theme)
                    .accessibilityIdentifier("wsTranscript")
            }
        }
    }

    /// Said over the transcript when its front was let go.
    package nonisolated static func droppedNote(_ count: Int) -> String {
        "\(count) earlier line\(count == 1 ? "" : "s") let go — the transcript keeps the last \(APIWebSocketSession.limit)."
    }

    private func row(_ entry: APIWebSocketEntry) -> APITimedList.Row {
        switch entry.kind {
        case .sent: APITimedList.Row(id: entry.id, at: entry.at, label: "↑", labelColor: theme.accentText, text: entry.shown)
        case .received: APITimedList.Row(id: entry.id, at: entry.at, label: "↓", labelColor: TabStatusStyle.done, text: entry.shown)
        case .event: APITimedList.Row(id: entry.id, at: entry.at, label: "•", labelColor: theme.text3, text: entry.text, textColor: theme.text3)
        case .error: APITimedList.Row(id: entry.id, at: entry.at, label: "!", labelColor: DiffColors.removed, text: entry.text, textColor: DiffColors.removed)
        }
    }

    private var statusText: String {
        switch session.state {
        case .idle: "Not connected"
        case .connecting: "Connecting to \(session.address ?? "")…"
        case .open: "Connected to \(session.address ?? "")" + (session.subprotocol.map { " · \($0)" } ?? "")
        case .closed(let why): why
        }
    }

    private var statusColor: Color {
        switch session.state {
        case .open: TabStatusStyle.done
        case .connecting: TabStatusStyle.working
        case .idle: theme.text3
        case .closed: theme.text3
        }
    }
}
