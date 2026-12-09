import AppKit
import PDFKit
import SwiftUI

/// The lower half of a request: what came back — status, time, size —
/// and the body, the headers, the timeline (what went out, where the time
/// went) and the tests.
package struct APIResponseView: View {
    @ObservedObject package var model: APIRequestModel
    @ObservedObject package var theme: ChromeTheme

    package var body: some View {
        VStack(spacing: 0) {
            Rectangle().fill(theme.border).frame(height: 1)
            if let live = model.liveEvents {
                // An event stream going on: its events as they come (API-G11).
                liveStream(live)
            } else if let result = model.result {
                summary(result)
                APITabBar(
                    tabs: APIRequestModel.ResponseTab.allCases.filter { $0 != .events || result.response?.events != nil }.map { tab in
                        (
                            tab.id, tab.title,
                            tab == .tests
                                ? result.tests.count
                                : tab == .headers ? result.response?.headers.count ?? 0 : tab == .events ? result.response?.events?.count ?? 0 : 0
                        )
                    },
                    selection: Binding(
                        get: { model.responseTab.id }, set: { model.responseTab = APIRequestModel.ResponseTab(rawValue: $0) ?? .body }),
                    theme: theme)
                content(result)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            } else {
                placeholder
            }
        }
        .sheet(item: $model.comparing) { comparison in
            APIHistoryDiffView(comparison: comparison, theme: theme) { model.comparing = nil }
        }
    }

    private var placeholder: some View {
        VStack(spacing: 6) {
            if model.isSending {
                ProgressView().controlSize(.small)
                Text("Sending…").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3)
            } else {
                Text("⌘↩ sends the request").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3)
                // The environment ⌘↩ will use: this request's collection's pick.
                if let workspace = model.workspace, let collection = workspace.collection(containing: model.url),
                    let name = workspace.pickedEnvironment(for: collection)
                {
                    Text(verbatim: "Environment: \(name)").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    // MARK: The line under the divider

    private func summary(_ result: APIExecution.Result) -> some View {
        HStack(spacing: 10) {
            if let response = result.response {
                Text(verbatim: "\(response.status) \(response.statusText)")
                    .font(.system(size: ChromeMetrics.text(12), weight: .semibold, design: .monospaced))
                    .fixedSize()
                    .foregroundStyle(Self.statusColor(response.status))
                    .accessibilityIdentifier("apiStatus")
                Text(verbatim: APIResponse.formatDuration(response.duration)).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2)
                    .fixedSize()
                Text(verbatim: APIResponse.formatSize(response.size)).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2).fixedSize()
                if let events = response.events {
                    Text(verbatim: Self.streamSummary(events.count, first: response.firstEvent, end: response.streamEnd))
                        .font(.system(size: ChromeMetrics.text(11.5)))
                        .foregroundStyle(theme.text2)
                        .fixedSize()
                        .onTapGesture { model.responseTab = .events }
                        .accessibilityIdentifier("apiStreamSummary")
                }
            } else if let error = result.error {
                Label(error, systemImage: "exclamationmark.triangle.fill")
                    .font(.system(size: ChromeMetrics.text(12)))
                    .foregroundStyle(Color(red: 0.96, green: 0.45, blue: 0.40))
                    .lineLimit(2)
                    .accessibilityIdentifier("apiError")
            }
            // Where it went: the environment picked when Send was pressed,
            // whatever has been picked since.
            if let name = result.environmentName {
                Label(name, systemImage: "globe")
                    .font(.system(size: ChromeMetrics.text(11)))
                    .foregroundStyle(theme.text2)
                    .help("Sent with the environment “\(name)”" as String)
                    .accessibilityLabel(Text(verbatim: "Sent with environment \(name)"))
                    .accessibilityIdentifier("apiSentEnvironment")
            } else if model.collection?.environments.isEmpty == false {
                Label("No Environment", systemImage: "globe")
                    .font(.system(size: ChromeMetrics.text(11)))
                    .foregroundStyle(theme.text3)
                    .help("Sent with no environment")
                    .accessibilityIdentifier("apiSentEnvironment")
            }
            if !result.tests.isEmpty {
                Text(verbatim: "\(result.passed)/\(result.tests.count) passed")
                    .font(.system(size: ChromeMetrics.text(11.5), weight: .medium))
                    .fixedSize()
                    .foregroundStyle(result.failed == 0 ? Self.statusColor(200) : Self.statusColor(500))
                    .onTapGesture { model.responseTab = .tests }
                    .accessibilityIdentifier("apiTestsSummary")
            }
            if let response = result.response, let trace = APITraceIDs.find(response.headers).first {
                traceChip(trace)
            }
            if model.isSending { ProgressView().controlSize(.small).scaleEffect(0.7) }
            Spacer()
            // The responses before this one, this session (API-G3), and the
            // baseline kept to compare with (API-N1).
            let earlier = Array(model.history.dropFirst())
            if !model.history.isEmpty {
                Menu {
                    if let baseline = model.baseline {
                        Section("Baseline — kept at \(APIHistory.time(baseline.entry.sent))" as String) {
                            Button("Compare the Latest with the Baseline") { model.compareWithBaseline() }
                            Button(baseline.ignored.isEmpty ? "Ignore Fields…" : "Ignored: \(baseline.ignored.joined(separator: ", "))…" as String) {
                                model.editBaselineIgnored()
                            }
                            Button("Keep the Latest as the Baseline") { model.keepLatestAsBaseline() }
                            Button("Forget the Baseline") { model.clearBaseline() }
                        }
                    } else {
                        Button("Keep the Latest as the Baseline") { model.keepLatestAsBaseline() }
                    }
                    if !earlier.isEmpty {
                        Section("Compare the Latest With") {
                            ForEach(earlier) { entry in
                                Button(entry.title) { model.compare(with: entry) }
                            }
                        }
                    }
                } label: {
                    Image(systemName: "clock.arrow.circlepath").font(.system(size: ChromeMetrics.text(11)))
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
                .fixedSize()
                .foregroundStyle(theme.text2)
                .help("Earlier responses this session — compare one with the latest")
                .accessibilityLabel(Text("Earlier Responses"))
                .accessibilityIdentifier("apiHistory")
            }
            if model.workspace?.askAgent != nil {
                Menu {
                    Button("Ask About This Response…") { model.askAgent() }
                    Button("Write Tests for This Request…") { model.askAgentForTests() }
                } label: {
                    Image(systemName: "sparkle").font(.system(size: ChromeMetrics.text(11)))
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
                .fixedSize()
                .foregroundStyle(theme.text2)
                .help("Ask an agent about this request and its response, or to write its tests")
                .accessibilityLabel(Text("Ask an Agent"))
                .accessibilityIdentifier("apiAskAgent")
            }
            if result.response != nil, !model.file.isGRPC {
                // API-N6: N sends, so many at once, and their times.
                Button {
                    model.repeating = APIRepeatModel(request: model)
                } label: {
                    Image(systemName: "repeat").font(.system(size: ChromeMetrics.text(11)))
                }
                .buttonStyle(.plain)
                .foregroundStyle(theme.text2)
                .help("Repeat… — send it many times and see p50, p95 and max")
                .accessibilityIdentifier("apiRepeat")
                .sheet(item: $model.repeating) { repeating in
                    APIRepeatView(model: repeating, theme: theme) {
                        repeating.stop()
                        model.repeating = nil
                    }
                }
            }
            if model.canSaveExample, model.workspace?.actions?.confirm != nil {
                // Bruno's example block, added to the request's file (asked).
                Button {
                    model.saveResponseAsExample()
                } label: {
                    Image(systemName: "bookmark").font(.system(size: ChromeMetrics.text(11)))
                }
                .buttonStyle(.plain)
                .foregroundStyle(theme.text2)
                .help("Save as Example… — kept in the request's .bru as Bruno keeps one; a mock server answers with it")
                .accessibilityLabel(Text("Save as Example"))
                .accessibilityIdentifier("apiSaveExample")
            }
            if result.response != nil {
                Button {
                    model.saveBody()
                } label: {
                    Image(systemName: "square.and.arrow.down").font(.system(size: ChromeMetrics.text(11)))
                }
                .buttonStyle(.plain)
                .foregroundStyle(theme.text2)
                .help("Save Body As… — the bytes as they came")
                .accessibilityIdentifier("apiSaveBody")
            }
            if let response = result.response, response.bodyKind == .text {
                Button {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(model.rawBody ? response.text : response.prettyText, forType: .string)
                } label: {
                    Image(systemName: "doc.on.doc").font(.system(size: ChromeMetrics.text(11)))
                }
                .buttonStyle(.plain)
                .foregroundStyle(theme.text2)
                .help("Copy the body")
            }
        }
        .lineLimit(1)
        .fixedSize(horizontal: false, vertical: true)
        .padding(.horizontal, 12)
        .frame(height: ChromeMetrics.row(32))
        // Leading, and cut on the right in a narrow pane: the status first.
        .frame(minWidth: 0, maxWidth: .infinity, alignment: .leading)
        .clipped()
    }

    /// The trace or request id the response carries (API-N7): copied, its
    /// trace opened in Tempo, its lines searched for in Loki.
    private func traceChip(_ trace: APITraceIDs.Found) -> some View {
        let actions = model.workspace?.traceActions
        return Menu {
            Button("Copy \(trace.header) ID" as String) {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(trace.id, forType: .string)
            }
            if let actions {
                Divider()
                if let traceID = trace.traceID {
                    Button(actions.hasTempo() ? "Open Trace in Tempo" : "Open Trace in Tempo — add a Tempo connection first") { actions.openTrace(traceID) }
                        .disabled(!actions.hasTempo())
                }
                Button(actions.hasLoki() ? "Search Loki for It" : "Search Loki for It — add a Loki connection first") { actions.searchLogs(trace.id) }
                    .disabled(!actions.hasLoki())
            }
        } label: {
            Label(APITraceIDs.short(trace.id), systemImage: trace.traceID == nil ? "number" : "point.3.connected.trianglepath.dotted")
                .font(.system(size: ChromeMetrics.text(11), design: .monospaced))
        }
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        .fixedSize()
        .foregroundStyle(theme.text2)
        .help("\(trace.header): \(trace.id) — open its trace or search the logs for it" as String)
        .accessibilityIdentifier("apiTrace")
    }

    package static func statusColor(_ status: Int) -> Color {
        switch status {
        case 200..<300: Color(red: 0.35, green: 0.78, blue: 0.45)
        case 300..<400: Color(red: 0.36, green: 0.62, blue: 0.98)
        case 400..<500: Color(red: 0.96, green: 0.70, blue: 0.25)
        default: Color(red: 0.96, green: 0.40, blue: 0.40)
        }
    }

    /// Under the headers: why they aren't in the server's order (API-G7).
    package nonisolated static let headersNote =
        "As Foundation reports them, sorted by name: the server's order, the case it wrote a name in and a name sent twice aren't kept."

    // MARK: Event streams (API-G11)

    /// "12 events · first after 140 ms", and how it ended when the server
    /// didn't end it.
    package nonisolated static func streamSummary(_ count: Int, first: Double?, end: String?) -> String {
        var parts = ["\(count) event\(count == 1 ? "" : "s")"]
        if let first { parts.append("first after " + APIResponse.formatDuration(first)) }
        if let end { parts.append(end) }
        return parts.joined(separator: " · ")
    }

    /// The stream going on: its events, newest at the bottom, and Stop.
    private func liveStream(_ events: [APIStreamEvent]) -> some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                ProgressView().controlSize(.small).scaleEffect(0.7)
                Text(verbatim: "Streaming — " + Self.streamSummary(events.count, first: events.first?.at, end: nil))
                    .font(.system(size: ChromeMetrics.text(12), weight: .medium))
                    .foregroundStyle(theme.text)
                    .accessibilityIdentifier("apiStreamLive")
                Spacer()
                Button("Stop") { model.send() }
                    .controlSize(.small)
                    .help("End the stream here, keeping the events that came")
                    .accessibilityIdentifier("apiStreamStop")
            }
            .padding(.horizontal, 12)
            .frame(height: ChromeMetrics.row(32))
            eventList(events, followsEnd: true)
        }
    }

    /// Events, one a row: when it came, its name, its data.
    private func eventList(_ events: [APIStreamEvent], followsEnd: Bool = false) -> some View {
        APITimedList(
            rows: events.map { APITimedList.Row(id: $0.id, at: $0.at, label: $0.name, text: $0.data) }, followsEnd: followsEnd, empty: "No events came.",
            theme: theme
        )
        .accessibilityIdentifier("apiEvents")
    }

    // MARK: Tabs

    @ViewBuilder private func content(_ result: APIExecution.Result) -> some View {
        switch model.responseTab {
        case .body:
            if let response = result.response {
                let kind = response.bodyKind
                VStack(spacing: 0) {
                    switch kind {
                    case .text:
                        APICodeView(
                            text: .constant(model.rawBody ? response.rawDisplay : response.display),
                            language: response.isJSON ? "json" : language(response),
                            editable: false, wraps: model.rawBody, accessibilityIdentifier: "apiResponseBody", findable: true)
                    case .image:
                        if let image = NSImage(data: response.body) {
                            ScrollView([.vertical, .horizontal]) {
                                Image(nsImage: image).resizable().interpolation(.high).aspectRatio(contentMode: .fit)
                                    .frame(maxWidth: max(image.size.width, 1), maxHeight: max(image.size.height, 1))
                                    .padding(12)
                            }
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                            .accessibilityIdentifier("apiResponseImage")
                        } else {
                            binaryNote(response)
                        }
                    case .pdf:
                        APIPDFPreview(data: response.body).accessibilityIdentifier("apiResponsePDF")
                    case .binary:
                        binaryNote(response)
                    }
                    HStack {
                        if kind == .text {
                            Toggle("Raw", isOn: $model.rawBody).toggleStyle(.checkbox).font(.system(size: ChromeMetrics.text(11)))
                        }
                        Spacer()
                        Text(verbatim: response.contentType).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                    }
                    .padding(.horizontal, 12)
                    .frame(height: ChromeMetrics.row(24))
                }
            } else {
                Text(result.error ?? "").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2).padding(12)
            }
        case .headers:
            ScrollView {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(result.response?.headers ?? [], id: \.self) { header in
                        HStack(alignment: .top, spacing: 10) {
                            Text(verbatim: header.name).font(.system(size: ChromeMetrics.text(12), weight: .medium, design: .monospaced)).foregroundStyle(theme.text)
                                .frame(width: 200, alignment: .leading)
                            Text(verbatim: header.value).font(.system(size: ChromeMetrics.text(12), design: .monospaced)).foregroundStyle(theme.text2)
                                .textSelection(.enabled)
                        }
                    }
                    // API-G7: Foundation hands headers over as a dictionary.
                    Text(Self.headersNote)
                        .font(.system(size: ChromeMetrics.text(11)))
                        .foregroundStyle(theme.text3)
                        .padding(.top, 6)
                        .accessibilityIdentifier("apiHeadersNote")
                }
                .padding(12)
            }
        case .events:
            eventList(result.response?.events ?? [])
        case .timeline:
            timeline(result)
        case .tests:
            tests(result)
        }
    }

    /// A body that is neither text nor something to look at: its size and
    /// type, never its bytes decoded as text.
    private func binaryNote(_ response: APIResponse) -> some View {
        VStack(spacing: 8) {
            Image(systemName: "doc.zipper").font(.system(size: ChromeMetrics.text(22))).foregroundStyle(theme.text3)
            Text(verbatim: "\(APIResponse.formatSize(response.size)) of \(response.bodyKindTitle)")
                .font(.system(size: ChromeMetrics.text(12), weight: .medium))
                .foregroundStyle(theme.text2)
                .accessibilityIdentifier("apiResponseBinary")
            Text("A binary body isn't shown as text. Save it to open it in another app.")
                .font(.system(size: ChromeMetrics.text(11)))
                .foregroundStyle(theme.text3)
                .multilineTextAlignment(.center)
            Button("Save Body As…") { model.saveBody() }.controlSize(.small)
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func language(_ response: APIResponse) -> String? {
        let type = response.contentType
        if type.contains("html") || type.contains("xml") { return "html" }
        if type.contains("yaml") { return "yaml" }
        if type.contains("javascript") { return "javascript" }
        return nil
    }

    private func timeline(_ result: APIExecution.Result) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 10) {
                if let plan = result.plan {
                    Text(verbatim: "\(plan.method) \(plan.url.absoluteString)")
                        .font(.system(size: ChromeMetrics.text(12), weight: .semibold, design: .monospaced))
                        .foregroundStyle(theme.text)
                        .textSelection(.enabled)
                    VStack(alignment: .leading, spacing: 2) {
                        ForEach(Array(plan.headers.enumerated()), id: \.offset) { _, header in
                            Text(verbatim: "\(header.name): \(header.value)")
                                .font(.system(size: ChromeMetrics.text(11.5), design: .monospaced))
                                .foregroundStyle(theme.text2)
                                .textSelection(.enabled)
                        }
                        // Added by the session from the collection's cookies (API-G6).
                        if let cookie = result.response?.sentCookie {
                            Text(verbatim: "Cookie: \(cookie)")
                                .font(.system(size: ChromeMetrics.text(11.5), design: .monospaced))
                                .foregroundStyle(theme.text2)
                                .textSelection(.enabled)
                                .help("Sent from the cookies this collection was given — the request's … menu clears them")
                                .accessibilityIdentifier("apiSentCookie")
                        }
                    }
                    if let body = plan.body, !body.isEmpty {
                        Text(verbatim: String(data: body.prefix(4096), encoding: .utf8) ?? "<\(body.count) bytes>")
                            .font(.system(size: ChromeMetrics.text(11.5), design: .monospaced))
                            .foregroundStyle(theme.text2)
                            .textSelection(.enabled)
                    }
                    if !plan.unresolved.isEmpty {
                        Label("Not defined: " + plan.unresolved.map { "{{\($0)}}" }.joined(separator: ", "), systemImage: "questionmark.circle")
                            .font(.system(size: ChromeMetrics.text(11.5)))
                            .foregroundStyle(Self.statusColor(400))
                    }
                }
                if let timeline = result.response?.timeline {
                    Divider()
                    phase("DNS", timeline.dns)
                    phase("Connect", timeline.connect)
                    phase("TLS", timeline.tls)
                    phase("Waiting (TTFB)", timeline.firstByte)
                    phase("Download", timeline.download)
                    if timeline.redirects > 0 { row("Redirects", "\(timeline.redirects)") }
                    if let name = timeline.protocolName { row("Protocol", name) }
                    if let address = timeline.remoteAddress { row("Remote", address) }
                }
                if !result.logs.isEmpty {
                    Divider()
                    ForEach(Array(result.logs.enumerated()), id: \.offset) { _, line in
                        Text(verbatim: line.text)
                            .font(.system(size: ChromeMetrics.text(11.5), design: .monospaced))
                            .foregroundStyle(line.level == .error ? Self.statusColor(500) : line.level == .warn ? Self.statusColor(400) : theme.text2)
                            .textSelection(.enabled)
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(12)
        }
    }

    private func phase(_ name: String, _ milliseconds: Double?) -> some View {
        row(name, milliseconds.map(APIResponse.formatDuration) ?? "—")
    }

    private func row(_ name: String, _ value: String) -> some View {
        HStack {
            Text(name).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text2).frame(width: 120, alignment: .leading)
            Text(verbatim: value).font(.system(size: ChromeMetrics.text(11.5), design: .monospaced)).foregroundStyle(theme.text)
        }
    }

    private func tests(_ result: APIExecution.Result) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 6) {
                if result.tests.isEmpty {
                    Text("No tests or assertions ran. Add some in the Tests and Assert tabs.")
                        .font(.system(size: ChromeMetrics.text(12)))
                        .foregroundStyle(theme.text3)
                }
                // By position: two scripts' tests may share a name.
                ForEach(Array(result.tests.enumerated()), id: \.offset) { _, test in
                    HStack(alignment: .top, spacing: 8) {
                        Image(systemName: test.passed ? "checkmark.circle.fill" : "xmark.circle.fill")
                            .foregroundStyle(test.passed ? Self.statusColor(200) : Self.statusColor(500))
                            .font(.system(size: ChromeMetrics.text(12)))
                        VStack(alignment: .leading, spacing: 2) {
                            Text(verbatim: test.name).font(.system(size: ChromeMetrics.text(12), design: test.isAssertion ? .monospaced : .default))
                                .foregroundStyle(theme.text)
                            if let error = test.error {
                                Text(verbatim: error).font(.system(size: ChromeMetrics.text(11.5), design: .monospaced)).foregroundStyle(theme.text2)
                                    .textSelection(.enabled)
                            }
                        }
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(12)
        }
        .accessibilityIdentifier("apiTestResults")
    }
}

/// A PDF body, laid out by PDFKit.
private struct APIPDFPreview: NSViewRepresentable {
    let data: Data

    /// The bytes the view shows: compared on an update, never the
    /// document's own `dataRepresentation()`, which writes the whole PDF
    /// out again (and differs from what came) on every SwiftUI update.
    final class Coordinator {
        var shown: Data?
    }

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeNSView(context: Context) -> PDFView {
        let view = PDFView()
        view.autoScales = true
        view.backgroundColor = .clear
        view.document = PDFDocument(data: data)
        context.coordinator.shown = data
        return view
    }

    func updateNSView(_ view: PDFView, context: Context) {
        guard context.coordinator.shown != data else { return }
        context.coordinator.shown = data
        view.document = PDFDocument(data: data)
    }
}

/// Timed rows, one a line — when it came, a label, its text: an event
/// stream's events and a WebSocket's transcript.
package struct APITimedList: View {
    package struct Row: Identifiable, Equatable {
        package var id: Int
        /// Milliseconds after the request left, or the socket was asked for.
        package var at: Double
        package var label: String?
        package var labelColor: Color?
        package var text: String
        package var textColor: Color?

        package init(id: Int, at: Double, label: String? = nil, labelColor: Color? = nil, text: String, textColor: Color? = nil) {
            self.id = id
            self.at = at
            self.label = label
            self.labelColor = labelColor
            self.text = text
            self.textColor = textColor
        }
    }

    package let rows: [Row]
    /// Kept scrolled to the newest as rows come.
    package var followsEnd = false
    package var empty: String
    @ObservedObject package var theme: ChromeTheme

    package init(rows: [Row], followsEnd: Bool = false, empty: String, theme: ChromeTheme) {
        self.rows = rows
        self.followsEnd = followsEnd
        self.empty = empty
        self.theme = theme
    }

    package var body: some View {
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 6) {
                    if rows.isEmpty {
                        Text(verbatim: empty).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3)
                    }
                    ForEach(rows) { row in
                        HStack(alignment: .firstTextBaseline, spacing: 10) {
                            Text(verbatim: "+" + APIResponse.formatDuration(row.at))
                                .font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                                .foregroundStyle(theme.text3)
                                .frame(width: 80, alignment: .trailing)
                            if let label = row.label {
                                Text(verbatim: label)
                                    .font(.system(size: ChromeMetrics.text(11.5), weight: .semibold, design: .monospaced))
                                    .foregroundStyle(row.labelColor ?? theme.accentText)
                            }
                            Text(verbatim: row.text)
                                .font(.system(size: ChromeMetrics.text(11.5), design: .monospaced))
                                .foregroundStyle(row.textColor ?? theme.text)
                                .textSelection(.enabled)
                                .frame(maxWidth: .infinity, alignment: .leading)
                        }
                        .id(row.id)
                    }
                }
                .padding(12)
            }
            .onChange(of: rows.last?.id) { _, last in
                guard followsEnd, let last else { return }
                proxy.scrollTo(last, anchor: .bottom)
            }
        }
    }
}
