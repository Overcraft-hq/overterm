import Foundation

// MARK: A CronJob's runs (K8S-N12)

extension KubernetesPageModel {
    /// A CronJob's detail on its Runs tab.
    @discardableResult
    package func openRuns(_ ref: KubeObjectRef) -> Bool {
        guard ref.isCronJob else { return false }
        detailTab = .runs
        open(ref, from: .list)
        detail?.showRuns()
        updateLogsReading()
        return true
    }

    /// A run's Job, on its Logs tab: its pods' logs, merged. Back (`[`)
    /// returns to the CronJob's Runs.
    package func openRun(_ run: KubeCronJobRun) {
        guard let cronJob = detail?.ref, cronJob.isCronJob else { return }
        let kind = model.knownDiscovery(of: cronJob.context)?.kind(apiVersion: "batch/v1", kind: "Job") ?? .jobs
        runOpenedFrom = cronJob
        detailTab = .logs
        open(KubeObjectRef(context: cronJob.context, kind: kind, namespace: run.namespace.isEmpty ? cronJob.namespace : run.namespace, name: run.name), from: .link)
        updateLogsReading()
    }

    /// The runs the Runs tab shows, while it shows them.
    private var shownRuns: [KubeCronJobRun]? {
        guard detailTab == .runs, let runs = detail?.runs, runs.state == .loaded else { return nil }
        return runs.runs
    }

    /// A key while a CronJob's Runs tab shows: Tab (⇧Tab) takes the
    /// keyboard into its runs and back out, ↑ ↓ move along them, ↩ opens
    /// the run's logs, Esc gives the list the keyboard again. Nil: the page's.
    package func runsPress(_ characters: String) -> Bool? {
        guard !cheatSheet, let runs = shownRuns else {
            if runFocus != nil { runFocus = nil }
            return nil
        }
        switch characters {
        case "\t", "\u{19}":
            if runFocus != nil {
                runFocus = nil
                return true
            }
            guard let first = runs.first else { return nil }
            runFocus = first.id
            return true
        case "\u{F700}", "\u{F701}":
            guard let focus = runFocus else { return nil }
            guard let index = runs.firstIndex(where: { $0.id == focus }) else {
                runFocus = runs.first?.id
                return true
            }
            let next = min(max(0, index + (characters == "\u{F701}" ? 1 : -1)), runs.count - 1)
            runFocus = runs[next].id
            return true
        case "\r":
            guard let focus = runFocus else { return nil }
            // Gone since (read again): nothing opens, the keyboard stays.
            guard let run = runs.first(where: { $0.id == focus }) else { return true }
            openRun(run)
            return true
        case "\u{1B}":
            guard runFocus != nil else { return nil }
            runFocus = nil
            return true
        default:
            return nil
        }
    }
}
