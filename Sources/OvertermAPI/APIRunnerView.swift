import AppKit
import SwiftUI

/// The right-hand pane's Runner: a collection or folder run, request by
/// request — status, time, tests — the failures' messages under them.
package struct APIRunnerView: View {
    @ObservedObject package var runner: APIRunner
    @ObservedObject package var workspace: APIWorkspace
    @ObservedObject package var theme: ChromeTheme
    /// Opens a request in the editor.
    package let open: (URL) -> Void
    /// Runs the same under bru, in a terminal tab.
    package let runWithBru: () -> Void

    package init(runner: APIRunner, workspace: APIWorkspace, theme: ChromeTheme, open: @escaping (URL) -> Void, runWithBru: @escaping () -> Void) {
        self._runner = ObservedObject(wrappedValue: runner)
        self._workspace = ObservedObject(wrappedValue: workspace)
        self._theme = ObservedObject(wrappedValue: theme)
        self.open = open
        self.runWithBru = runWithBru
    }

    package var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            header
            optionsRow
            Picker("", selection: $runner.filter) {
                ForEach(APIRunner.Filter.allCases) { filter in Text(filter.title).tag(filter) }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .padding(.horizontal, 12)
            .padding(.bottom, 8)
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    ForEach(runner.shown) { entry in
                        APIRunnerRow(entry: entry, theme: theme) { open(entry.url) }
                    }
                }
            }
        }
        .accessibilityIdentifier("apiRunner")
        .sheet(isPresented: Binding(get: { baselineReport != nil }, set: { if !$0 { baselineReport = nil } })) {
            VStack(alignment: .leading, spacing: 10) {
                ScrollView {
                    Text(verbatim: baselineReport ?? "")
                        .font(.system(size: ChromeMetrics.text(12), design: .monospaced))
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .frame(minWidth: 520, minHeight: 280)
                HStack {
                    Button("Copy") { copy(baselineReport ?? "") }
                    Spacer()
                    Button("Done") { baselineReport = nil }.keyboardShortcut(.defaultAction)
                }
            }
            .padding(16)
            .accessibilityIdentifier("apiRunnerBaselineReport")
        }
    }

    /// The run compared with its baselines, shown in a sheet; nil for none.
    @State private var baselineReport: String?

    /// How the next run goes (API-G8) — Run Again and the panel's Run take
    /// it; an agent's api_run doesn't — and the report of this one.
    private var optionsRow: some View {
        HStack(spacing: 12) {
            Toggle("Stop at First Failure", isOn: $runner.options.stopAtFirstFailure)
                .toggleStyle(.checkbox)
                .accessibilityIdentifier("apiRunnerStopAtFailure")
            Stepper(value: $runner.options.iterations, in: 1...APIRunner.Options.maxIterations) {
                Text(verbatim: runner.options.iterations == 1 ? "Once" : "\(runner.options.iterations) times")
            }
            .help("How many times the run goes through its requests")
            .accessibilityIdentifier("apiRunnerIterations")
            Stepper(value: $runner.options.delay, in: 0...APIRunner.Options.maxDelay, step: 100) {
                Text(verbatim: runner.options.delay == 0 ? "No delay" : "\(runner.options.delay) ms apart")
            }
            .help("A pause between one request's end and the next one's start")
            .accessibilityIdentifier("apiRunnerDelay")
            Spacer()
            Menu("Copy Report") {
                Button("Copy as Markdown") { copy(APIRunReport.markdown(runner.report, secrets: workspace.allSecretValues())) }
                Button("Copy as JUnit XML") { copy(APIRunReport.junit(runner.report, secrets: workspace.allSecretValues())) }
            }
            .menuStyle(.borderlessButton)
            .fixedSize()
            .disabled(runner.isRunning || !runner.hasRun)
            .help("This run, masked as agents are told it: each request's status, time and failing tests")
            .accessibilityIdentifier("apiRunnerReport")
            // API-N1: each request's response against its baseline.
            Menu("Baselines") {
                Button("Compare Run with Baselines") {
                    let lines = APIRunComparison.compare(runner.entries, baselines: workspace.baselines)
                    baselineReport = APIMCP.redact(APIRunComparison.text(lines, title: runner.title), workspace.allSecretValues())
                }
                Button("Keep This Run as Baselines") { workspace.keepBaselines(of: runner.entries) }
            }
            .menuStyle(.borderlessButton)
            .fixedSize()
            .disabled(runner.isRunning || !runner.hasRun)
            .help("Keep each response of this run to compare later runs with, or compare this one with those kept")
            .accessibilityIdentifier("apiRunnerBaselines")
        }
        .font(.system(size: ChromeMetrics.text(11.5)))
        .foregroundStyle(theme.text2)
        .padding(.horizontal, 12)
        .padding(.bottom, 8)
    }

    private func copy(_ text: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 8) {
                Text(verbatim: runner.title)
                    .font(.system(size: ChromeMetrics.text(13), weight: .semibold))
                    .foregroundStyle(theme.text)
                    .lineLimit(1)
                Label(runner.environment ?? "No Environment", systemImage: "globe")
                    .font(.system(size: ChromeMetrics.text(11)))
                    .foregroundStyle(theme.text3)
                    .lineLimit(1)
                    .help("The environment this run uses")
                Spacer()
                if runner.isRunning {
                    Button("Stop") { runner.cancel() }
                        .buttonStyle(.plain)
                        .font(.system(size: ChromeMetrics.text(12)))
                        .foregroundStyle(theme.accentText)
                } else {
                    Button("Run Again") { runner.runAgain(workspace: workspace) }
                        .buttonStyle(.plain)
                        .font(.system(size: ChromeMetrics.text(12)))
                        .foregroundStyle(theme.accentText)
                }
                if APIRunner.bruExecutable() != nil {
                    Button("Run with bru") { runWithBru() }
                        .buttonStyle(.plain)
                        .font(.system(size: ChromeMetrics.text(12)))
                        .foregroundStyle(theme.text2)
                        .help("The same requests under Bruno's CLI, in a terminal tab — for scripts that need npm packages")
                }
            }
            HStack(spacing: 10) {
                if runner.isRunning {
                    ProgressView(value: Double(runner.done), total: Double(max(runner.entries.count, 1)))
                        .frame(width: 80)
                }
                Text(verbatim: "\(runner.done)/\(runner.entries.count)")
                    .help("Requests run")
                    .foregroundStyle(theme.text2)
                if runner.passedCount > 0 {
                    Text(verbatim: "\(runner.passedCount) passed").foregroundStyle(APIResponseView.statusColor(200))
                }
                if runner.failedCount > 0 {
                    Text(verbatim: "\(runner.failedCount) failed").foregroundStyle(APIResponseView.statusColor(500))
                }
                if runner.testsTotal > 0 {
                    Text(verbatim: "tests \(runner.testsPassed)/\(runner.testsTotal)").foregroundStyle(theme.text2)
                }
                if let note = runner.endNote {
                    Text(verbatim: note).foregroundStyle(APIResponseView.statusColor(400)).accessibilityIdentifier("apiRunnerEndNote")
                }
                Spacer()
                Text(verbatim: APIResponse.formatDuration(runner.duration * 1000)).foregroundStyle(theme.text3)
            }
            .font(.system(size: ChromeMetrics.text(11.5)))
            .lineLimit(1)
            .accessibilityIdentifier("apiRunnerSummary")
        }
        .padding(12)
    }
}

private struct APIRunnerRow: View {
    let entry: APIRunner.Entry
    @ObservedObject var theme: ChromeTheme
    let open: () -> Void
    @State private var hovering = false

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 6) {
                stateIcon.frame(width: 14)
                Text(verbatim: APIMethodStyle.short(entry.method))
                    .font(.system(size: ChromeMetrics.text(9), weight: .bold, design: .monospaced))
                    .foregroundStyle(APIMethodStyle.color(entry.method))
                    .frame(width: 34, alignment: .leading)
                VStack(alignment: .leading, spacing: 0) {
                    Text(verbatim: entry.name).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text).lineLimit(1)
                    if !entry.folder.isEmpty {
                        Text(verbatim: entry.folder).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3).lineLimit(1)
                    }
                }
                Spacer(minLength: 4)
                if let response = entry.result?.response {
                    Text(verbatim: "\(response.status)")
                        .font(.system(size: ChromeMetrics.text(11), weight: .semibold, design: .monospaced))
                        .foregroundStyle(APIResponseView.statusColor(response.status))
                    Text(verbatim: APIResponse.formatDuration(response.duration)).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                }
                if let result = entry.result, !result.tests.isEmpty {
                    Text(verbatim: "\(result.passed)/\(result.tests.count)")
                        .font(.system(size: ChromeMetrics.text(11)))
                        .foregroundStyle(result.failed == 0 ? APIResponseView.statusColor(200) : APIResponseView.statusColor(500))
                }
            }
            if let result = entry.result {
                if let error = result.error {
                    Text(verbatim: error).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(APIResponseView.statusColor(500)).padding(.leading, 54)
                }
                ForEach(Array(result.tests.filter { !$0.passed }.enumerated()), id: \.offset) { _, test in
                    Text(verbatim: "✕ \(test.name)\(test.error.map { " — \($0)" } ?? "")")
                        .font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                        .foregroundStyle(theme.text2)
                        .lineLimit(3)
                        .padding(.leading, 54)
                }
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 5)
        .background(hovering ? theme.rowHover : .clear)
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .onTapGesture(perform: open)
        .help("Open the request")
    }

    @ViewBuilder private var stateIcon: some View {
        switch entry.state {
        case .waiting: Image(systemName: "circle").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
        case .running: ProgressView().controlSize(.mini)
        case .skipped: Image(systemName: "forward.circle").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
        case .done:
            Image(systemName: entry.passed ? "checkmark.circle.fill" : "xmark.circle.fill")
                .font(.system(size: ChromeMetrics.text(11)))
                .foregroundStyle(entry.passed ? APIResponseView.statusColor(200) : APIResponseView.statusColor(500))
        }
    }
}
