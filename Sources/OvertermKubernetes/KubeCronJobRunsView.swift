import SwiftUI

/// A CronJob's Runs tab (K8S-N12): when it runs next, then its Jobs as
/// runs, newest first — when, how long, how it ended, its pods — and,
/// when its newest runs failed, the health finding that says so. A run's
/// click, or ↩ with the keyboard on it (Tab into the runs), opens its
/// Job's logs, its pods' merged.
package struct KubeCronJobRunsView: View {
    @ObservedObject package var page: KubernetesPageModel
    @ObservedObject package var runs: KubeCronJobRunsSession
    @ObservedObject package var theme: ChromeTheme

    package var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                TimelineView(.periodic(from: .now, by: 1)) { context in
                    Text(verbatim: nextLine(context.date)).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2).lineLimit(1)
                        .accessibilityIdentifier("kubernetes.runs.next")
                }
                Spacer(minLength: 4)
                Button("Refresh") { page.detail?.showRuns(again: true) }.font(.system(size: ChromeMetrics.text(11.5))).disabled(runs.state == .loading)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            Rectangle().fill(theme.border).frame(height: 1)
            ScrollViewReader { reader in
                ScrollView {
                    VStack(alignment: .leading, spacing: 8) {
                        switch runs.state {
                        case .idle, .loading: ProgressView().controlSize(.small).frame(maxWidth: .infinity)
                        case .failed(let reason): Text(verbatim: reason).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(TabStatusStyle.failed)
                        case .loaded:
                            if let finding = runs.finding {
                                HStack(spacing: 6) {
                                    Image(systemName: "exclamationmark.octagon.fill").foregroundStyle(TabStatusStyle.failed)
                                    Text(verbatim: "\(finding.check.code) · \(finding.sentence)").foregroundStyle(TabStatusStyle.failed).textSelection(.enabled)
                                }
                                .font(.system(size: ChromeMetrics.text(11.5)))
                                .accessibilityIdentifier("kubernetes.runs.finding")
                            }
                            ForEach(runs.notes, id: \.self) { note in
                                Text(verbatim: note).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(TabStatusStyle.waiting).fixedSize(horizontal: false, vertical: true)
                            }
                            Text(verbatim: keptLine).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                            if runs.runs.isEmpty {
                                Text("No runs kept: none of the namespace's Jobs is this CronJob's.").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3)
                            }
                            ForEach(runs.runs) { run in row(run).id(run.id) }
                        }
                    }
                    .padding(14)
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .onChange(of: page.runFocus) { _, focus in if let focus { reader.scrollTo(focus, anchor: .center) } }
            }
        }
        .onAppear { page.detail?.showRuns() }
        .accessibilityIdentifier("kubernetes.runs")
    }

    private func nextLine(_ now: Date) -> String {
        switch runs.nextRun(after: now) {
        case .at(let date, let zone, let assumed)?:
            let formatter = DateFormatter()
            formatter.locale = Locale(identifier: "en_US_POSIX")
            formatter.dateFormat = "yyyy-MM-dd HH:mm"
            formatter.timeZone = TimeZone(identifier: zone)
            let said = assumed ? "UTC, assumed: no time zone is set, the controller's own counts" : zone
            return "Next run in \(KubeAge.format(date.timeIntervalSince(now))) · \(formatter.string(from: date)) (\(said))"
        case .suspended?: return "Suspended: no run is scheduled"
        case .unreadable(let text)?: return "Its schedule (\(text)) can't be read here: next run unknown"
        case .never?: return "Its schedule never comes round in the next five years"
        case nil: return "Its runs, newest first"
        }
    }

    private var keptLine: String {
        let count = runs.runs.count
        return "\(count) run\(count == 1 ? "" : "s") kept, newest first · it keeps \(runs.kept.succeeded) succeeded and \(runs.kept.failed) failed"
    }

    private func row(_ run: KubeCronJobRun) -> some View {
        let focused = page.runFocus == run.id
        return Button {
            page.openRun(run)
        } label: {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Image(systemName: symbol(run.outcome)).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(color(run.outcome)).frame(width: 14)
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text(verbatim: run.name).font(.system(size: ChromeMetrics.text(12), weight: .semibold)).foregroundStyle(theme.text).lineLimit(1)
                            .truncationMode(.middle)
                        Spacer(minLength: 0)
                        Text(verbatim: run.outcome.word).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(color(run.outcome))
                    }
                    TimelineView(.periodic(from: .now, by: 1)) { context in
                        Text(verbatim: detail(run, now: context.date)).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).lineLimit(1)
                    }
                }
            }
            .padding(6)
            .background(RoundedRectangle(cornerRadius: 6).fill(focused ? theme.selected : .clear))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help("Its logs: the pods of job/\(run.name), merged" as String)
        .accessibilityIdentifier(focused ? "kubernetes.runs.run.focused" : "kubernetes.runs.run")
    }

    /// `started 5m ago · ran 42s · 1 failed`.
    private func detail(_ run: KubeCronJobRun, now: Date) -> String {
        var parts: [String] = []
        if let time = run.started ?? run.time { parts.append("\(run.started == nil ? "made" : "started") \(KubeAge.format(now.timeIntervalSince(time))) ago") }
        if let duration = run.duration(now: now) { parts.append((run.isFinished ? "ran " : "running ") + KubeAge.format(duration)) }
        if !run.pods.isEmpty { parts.append("pods: \(run.pods)") }
        return parts.isEmpty ? "not started" : parts.joined(separator: " · ")
    }

    private func symbol(_ outcome: KubeCronJobRun.Outcome) -> String {
        switch outcome {
        case .succeeded: "checkmark.circle.fill"
        case .failed: "xmark.octagon.fill"
        case .running: "play.circle"
        case .suspended: "pause.circle"
        }
    }

    private func color(_ outcome: KubeCronJobRun.Outcome) -> Color {
        switch outcome {
        case .succeeded: TabStatusStyle.done
        case .failed: TabStatusStyle.failed
        case .running: TabStatusStyle.waiting
        case .suspended: theme.text3
        }
    }
}
