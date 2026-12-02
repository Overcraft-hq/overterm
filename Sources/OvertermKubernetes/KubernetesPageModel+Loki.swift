import Foundation

// MARK: Older in Loki, a line's trace in Tempo (K8S-N7)

extension KubernetesPageModel {
    /// The Loki connection the context's settings name, among the saved
    /// ones; nil, none named (the button isn't offered) or not found.
    package func lokiConnection(context: String) -> DatabaseConnection? {
        KubeLokiLogs.connection(named: model.contexts.context(named: context)?.settings.loki, kind: .loki, in: DatabaseModel.shared.store.connections)
    }

    /// The Tempo connection the context names; else the only Tempo one saved.
    package func tempoConnection(context: String) -> DatabaseConnection? {
        let connections = DatabaseModel.shared.store.connections
        if let named = KubeLokiLogs.connection(named: model.contexts.context(named: context)?.settings.tempo, kind: .tempo, in: connections) {
            return named
        }
        let tempo = connections.filter { $0.kind == .tempo }
        return tempo.count == 1 ? tempo.first : nil
    }

    /// Why Older in Loki can't run for the detail's logs now; nil when it can.
    package var lokiUnavailable: String? {
        guard let detail else { return "No detail open." }
        let setting = model.contexts.context(named: detail.ref.context)?.settings.loki
        guard let setting, !setting.isEmpty else { return "No Loki connection is chosen for \(detail.ref.context) (Context Settings ▸ Loki)." }
        guard lokiConnection(context: detail.ref.context) != nil else { return "No saved Loki connection is named “\(setting)” (Database ▸ +)." }
        if lokiReading { return "Reading Loki…" }
        return nil
    }

    /// The plan for the detail's Logs tab: a pod's container, or a
    /// workload's pods; the lines before the oldest shown.
    package func lokiPlan(now: Date = Date()) -> KubeLokiLogs.Plan? {
        guard let detail, let namespace = detail.ref.namespace, let connection = lokiConnection(context: detail.ref.context) else { return nil }
        if let logs = detail.logs {
            let oldest = logs.feed.lines.lazy.compactMap(KubeLokiLogs.time(of:)).first
            return KubeLokiLogs.plan(
                connection: connection.name, namespace: namespace, pods: [logs.pod], container: logs.container, oldest: oldest, now: now)
        }
        if let merged = detail.merged {
            let oldest = merged.feed.lines.lazy.compactMap(KubeLokiLogs.time(of:)).first
            return KubeLokiLogs.plan(connection: connection.name, namespace: namespace, pods: merged.pods, container: nil, oldest: oldest, now: now)
        }
        return nil
    }

    /// Older in Loki…: the LogQL shown first, run only on the press; its
    /// lines put in front of the tab's, marked `loki`.
    package func olderInLoki() {
        lokiProblem = nil
        if let why = lokiUnavailable {
            lokiProblem = why
            return
        }
        guard let plan = lokiPlan() else {
            lokiProblem = "Nothing to ask Loki about: no pod read yet."
            return
        }
        actions?.confirm("Read Older Lines from Loki?", plan.said(), "Run") { [weak self] in self?.runLoki(plan) }
    }

    /// The plan run, as shown.
    package func runLoki(_ plan: KubeLokiLogs.Plan) {
        guard let detail, let connection = lokiConnection(context: detail.ref.context), !lokiReading else { return }
        let feed = detail.logs?.feed ?? detail.merged?.feed
        let merged = detail.logs == nil
        let ref = detail.ref
        lokiReading = true
        Task { [weak self] in
            let session = DatabaseModel.shared.session(connection)
            await session.open()
            var problem: String?
            var lines: [LogLine] = []
            if let driver = session.observability {
                do {
                    let found = try await driver.logs(plan.query, start: plan.start, end: plan.end, limit: plan.limit)
                    lines = KubeLokiLogs.lines(found, before: plan.end, merged: merged)
                } catch {
                    problem = "Loki: \(error.localizedDescription)"
                }
            } else if case .failed(let why) = session.state {
                problem = "Loki “\(connection.name)”: \(why)"
            } else {
                problem = "“\(connection.name)” isn't a Loki connection."
            }
            guard let self else { return }
            self.lokiReading = false
            guard self.detail?.ref == ref else { return }
            if let problem {
                self.lokiProblem = problem
                return
            }
            feed?.prepend(lines)
            self.lokiProblem = lines.isEmpty ? "Loki had no lines for it in those hours." : nil
            self.lokiCount += lines.count
        }
    }

    /// A log's lines picked: the trace each carries, to open in Tempo.
    package func traceActions(_ text: String) -> [LogLineAction] {
        guard let detail else { return [] }
        let context = detail.ref.context
        return KubeLokiLogs.traceIDs(in: text).prefix(3).map { id in
            LogLineAction(title: "Open Trace \(id.prefix(8))… in Tempo") { [weak self] in self?.openTrace(id, context: context) }
        }
    }

    /// A trace id's waterfall, in the Tempo connection's console.
    package func openTrace(_ id: String, context: String) {
        guard let tempo = tempoConnection(context: context) else {
            commandProblem = "Trace \(id): choose a Tempo connection for \(context) in Context Settings, or add one (Database ▸ + ▸ Tempo)."
            return
        }
        actions?.openTrace(tempo, id)
    }
}
