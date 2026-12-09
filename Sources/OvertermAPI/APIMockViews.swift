import AppKit
import SwiftUI

/// The API panel's strip while the picked collection's mock runs: where it
/// listens, what it answers from, Use Mock, its log, Stop.
struct APIMockStrip: View {
    @ObservedObject var session: APIMockSession
    @ObservedObject var workspace: APIWorkspace
    let collection: BrunoCollection
    @ObservedObject var theme: ChromeTheme
    @State private var logOpen = false

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 6) {
                Circle().fill(Color.green).frame(width: 7, height: 7)
                Text(verbatim: "Mock on \(APIMockServer.host):\(session.port)")
                    .font(.system(size: ChromeMetrics.text(11.5), weight: .medium))
                    .foregroundStyle(theme.text)
                    .lineLimit(1)
                    .textSelection(.enabled)
                Spacer(minLength: 0)
                Button {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(session.url, forType: .string)
                } label: {
                    Image(systemName: "doc.on.doc").font(.system(size: ChromeMetrics.text(10)))
                }
                .buttonStyle(.plain)
                .foregroundStyle(theme.text3)
                .help("Copy the mock's URL")
                Button {
                    workspace.stopMock(session.root)
                } label: {
                    Image(systemName: "stop.fill").font(.system(size: ChromeMetrics.text(10)))
                }
                .buttonStyle(.plain)
                .foregroundStyle(theme.text2)
                .help("Stop the mock server")
                .accessibilityLabel("Stop Mock Server")
                .accessibilityIdentifier("apiMockStop")
            }
            Text(verbatim: summary)
                .font(.system(size: ChromeMetrics.text(11)))
                .foregroundStyle(theme.text3)
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 10) {
                useMenu
                Button {
                    logOpen = true
                } label: {
                    Text(verbatim: "Log (\(session.log.count))")
                }
                .buttonStyle(.plain)
                .foregroundStyle(theme.accentText)
                .help("What the mock was sent, and which example it chose")
                .accessibilityIdentifier("apiMockLog")
                Spacer(minLength: 0)
            }
            .font(.system(size: ChromeMetrics.text(11)))
        }
        .padding(8)
        .background(RoundedRectangle(cornerRadius: 6).fill(theme.rowHover.opacity(0.7)))
        .padding(.horizontal, 8)
        .padding(.bottom, 4)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("apiMockStrip")
        .sheet(isPresented: $logOpen) {
            APIMockLogView(session: session, theme: theme) { logOpen = false }
        }
    }

    private var summary: String {
        let routes = session.servedRoutes
        let examples = session.exampleCount
        var text = "\(routes) of \(session.routes.count) requests answer, from \(examples) example\(examples == 1 ? "" : "s")"
        if let document = session.openAPI { text += " and \(document.lastPathComponent)" }
        if routes == 0 { text += " — send a request, then Save as Example on its response" }
        if let use = session.use {
            text += ". {{\(use.variable)}} points here in \(use.environment ?? "the runtime variables") this session"
        }
        return text
    }

    /// Use Mock: the collection's server variable pointed here, this
    /// session only, in the environment picked — or Stop Using.
    @ViewBuilder private var useMenu: some View {
        let variable = session.use?.variable ?? session.variable
        if session.use != nil {
            Button("Stop Using Mock") { workspace.stopUsingMock(session) }
                .buttonStyle(.plain)
                .foregroundStyle(theme.accentText)
                .help("Gives {{\(variable)}} its own value back" as String)
                .accessibilityIdentifier("apiMockUse")
        } else {
            Menu {
                Section("Point {{\(variable)}} here, this session only" as String) {
                    ForEach(collection.environments.map(\.name), id: \.self) { name in
                        Button(name) { workspace.useMock(session, variable: variable, environment: name) }
                    }
                    Button("As a Runtime Variable") { workspace.useMock(session, variable: variable, environment: nil) }
                }
            } label: {
                Text("Use Mock")
            }
            .menuStyle(.borderlessButton)
            .fixedSize()
            .help("Sends the collection's requests to the mock — nothing is written to the environment's file")
            .accessibilityIdentifier("apiMockUse")
        }
    }
}

/// What a mock was sent, newest first, and what it chose.
struct APIMockLogView: View {
    @ObservedObject var session: APIMockSession
    @ObservedObject var theme: ChromeTheme
    let done: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(verbatim: "\(session.name) — Mock on \(session.url)")
                .font(.system(size: ChromeMetrics.text(13), weight: .semibold))
            if session.log.isEmpty {
                Text("Nothing has been sent to it yet.")
                    .font(.system(size: ChromeMetrics.text(12)))
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                List(session.log.reversed()) { entry in
                    VStack(alignment: .leading, spacing: 2) {
                        HStack(spacing: 6) {
                            Text(verbatim: "\(entry.status)")
                                .font(.system(size: ChromeMetrics.text(11.5), weight: .semibold).monospacedDigit())
                                .foregroundStyle(entry.status < 400 ? Color.green : Color.orange)
                            Text(verbatim: "\(entry.method) \(entry.target)")
                                .font(.system(size: ChromeMetrics.text(11.5), design: .monospaced))
                                .lineLimit(1)
                                .truncationMode(.middle)
                            Spacer(minLength: 0)
                            Text(verbatim: entry.time.formatted(date: .omitted, time: .standard))
                                .font(.system(size: ChromeMetrics.text(10.5)))
                                .foregroundStyle(.secondary)
                        }
                        Text(verbatim: Self.why(entry))
                            .font(.system(size: ChromeMetrics.text(11)))
                            .foregroundStyle(.secondary)
                            .lineLimit(2)
                    }
                    .accessibilityElement(children: .combine)
                }
            }
            HStack {
                Button("Clear") { session.clearLog() }.disabled(session.log.isEmpty)
                Spacer()
                Button("Done", action: done).keyboardShortcut(.defaultAction)
            }
        }
        .padding(16)
        .frame(width: 560, height: 380)
    }

    static func why(_ entry: APIMockServer.LogEntry) -> String {
        var parts: [String] = []
        if let route = entry.route { parts.append(route) }
        if let example = entry.example { parts.append("“\(example)”") }
        parts.append(entry.reason)
        if entry.delay > 0 { parts.append("after \(entry.delay) ms") }
        return parts.joined(separator: " — ")
    }
}
