import Foundation

/// Sizing on a pod's or a workload's Metrics tab (docs/design/kubernetes/
/// metrics.md 2.10; stage M10): offered where the context's Prometheus is
/// on, asked on the press — seven days of usage, once, never refreshed —
/// and read only while that object's tab shows: the tab left before it
/// answers, nothing more is asked until it is pressed again. What it
/// suggests is copied as `resources:` YAML, typed into a pod's Resize in
/// Place sheet (K8S-G11) — which goes on through the write's guard path —
/// or handed to the bound checkout's agent as a manifest edit (Write to
/// Checkout, K8S-N4); never applied from here. A namespace's is a table of
/// its workloads against their requests, saved as CSV (K8S-N4).
extension KubernetesPageModel {
    /// Whose usage the detail's Sizing would size: a pod, a workload with
    /// pods, or a namespace's workloads as a table (K8S-N4).
    package func sizingSubject(of ref: KubeObjectRef) -> KubeSizingSubject? {
        if ref.metricsSubject == .namespace { return .namespace(ref.name) }
        guard let namespace = ref.namespace else { return nil }
        switch ref.metricsSubject {
        case .pod: return .pod(namespace: namespace, name: ref.name)
        case .workload(let kind): return .workload(namespace: namespace, kind: kind, name: ref.name)
        default: return nil
        }
    }

    /// Whether the tab offers Sizing: a pod or a workload, Prometheus opted in.
    package func offersSizing(_ ref: KubeObjectRef) -> Bool { sizingSubject(of: ref) != nil && prometheusOn }

    /// Why Sizing can't be pressed now; nil, it can.
    package var sizingDisabled: String? {
        switch model.prometheus.state {
        case .found: return nil
        case .unavailable(let why): return why
        default: return "Looking for Prometheus…"
        }
    }

    /// Sizing pressed: R1 asked of Prometheus for the detail's object, once.
    package func sizeUsage() {
        guard let ref = detail?.ref, let subject = sizingSubject(of: ref), prometheusOn, sizingDisabled == nil else { return }
        sizingAsked = KubeSizingRequest(context: ref.context, subject: subject, asked: Date())
        updatePrometheusWanted()
    }

    /// The card closed: its answer stays the monitor's until another press.
    package func hideSizing() {
        sizingAsked = nil
        updatePrometheusWanted()
    }

    /// The press for `ref`'s object, if the last one was its.
    package func sizingRequest(of ref: KubeObjectRef) -> KubeSizingRequest? {
        guard let asked = sizingAsked, asked.context == ref.context, asked.subject == sizingSubject(of: ref) else { return nil }
        return asked
    }

    /// Its answer as it stands: nil, not pressed (or dropped: the tab left before it came).
    package func sizingReading(of ref: KubeObjectRef) -> KubeSizingReading? {
        sizingRequest(of: ref).flatMap { model.prometheus.sizings[$0] }
    }

    /// The press read while its object's Metrics tab shows on a page on screen, until it is.
    package var sizingWant: KubeSizingRequest? {
        guard windowVisible, visible, prometheusOn, metricsTabShows, let ref = detail?.ref, let request = sizingRequest(of: ref), model.selected?.name == request.context
        else { return nil }
        return model.prometheus.sizings[request]?.done == true ? nil : request
    }

    /// The card for `session`: the answer against the pod's spec, or its
    /// workload's template, and the OOMKills its objects say (the pod's
    /// last terminations, its workload's pods' as the markers read them).
    package func sizingCard(of session: KubeDetailSession, now: Date = Date()) -> KubeSizingCard? {
        guard let reading = sizingReading(of: session.ref), reading.done, !reading.figures.isEmpty else { return nil }
        var containers: [KubePodCharts.Container] = []
        var killed: [String: Date] = [:]
        func note(_ container: String, _ termination: KubePodCharts.Termination?) {
            guard let termination, termination.reason == "OOMKilled", let at = termination.finishedAt else { return }
            killed[container] = max(killed[container] ?? at, at)
        }
        if let json = session.object?.json {
            if session.ref.isPod {
                containers = KubePodCharts.containers(of: json)
                for container in containers { note(container.name, container.lastTerminated) }
            } else {
                let template = ((json["spec"] as? [String: Any])?["template"] as? [String: Any]) ?? [:]
                containers = KubePodCharts.containers(of: ["spec": template["spec"] ?? [:]])
            }
        }
        if let states = podStates, states.ref == session.ref {
            for pod in states.log.states?.pods ?? [] {
                for container in pod.containers { note(container.name, container.last) }
            }
            for restart in states.log.restarts { note(restart.container, restart.termination) }
        }
        return KubeSizingCard.of(reading, containers: containers, oomKilled: killed, now: now)
    }

    /// The card's suggestion as values, a container each, in the spec's order.
    package func sizingSuggestions(of session: KubeDetailSession) -> [KubeContainerResources] {
        guard let reading = sizingReading(of: session.ref), reading.done else { return [] }
        return KubeSizing.suggestions(reading, order: sizingContainers(of: session).map(\.name))
    }

    /// The pod's containers, or its workload template's, as the spec says them.
    private func sizingContainers(of session: KubeDetailSession) -> [KubePodCharts.Container] {
        guard let json = session.object?.json else { return [] }
        if session.ref.isPod { return KubePodCharts.containers(of: json) }
        let template = ((json["spec"] as? [String: Any])?["template"] as? [String: Any]) ?? [:]
        return KubePodCharts.containers(of: ["spec": template["spec"] ?? [:]])
    }

    /// Copy as YAML: the suggestion as each container's `resources:`.
    package func sizingYAML(of session: KubeDetailSession) -> String? {
        guard let reading = sizingReading(of: session.ref), reading.done else { return nil }
        let suggestions = sizingSuggestions(of: session)
        guard !suggestions.isEmpty else { return nil }
        return KubeSizing.resourcesYAML(suggestions, containers: sizingContainers(of: session), window: reading.window ?? KubeSizing.span)
    }

    package func copySizingYAML(of session: KubeDetailSession) {
        guard let yaml = sizingYAML(of: session) else { return }
        copyChartText(yaml)
    }

    /// Why the card's Resize… can't be pressed: a workload's card (in
    /// place is a pod's), nothing suggested, or the write check's refusal
    /// (a read-only context, a server without in-place resize); nil, it can.
    package func sizingResizeUnavailable(of session: KubeDetailSession) -> String? {
        guard session.ref.isPod else {
            return "In place resizes one pod: open one of its pods' Metrics tab to resize it, and copy the YAML into the template for the rest."
        }
        guard !sizingSuggestions(of: session).isEmpty else { return "Nothing suggested to resize to." }
        guard let context = model.contexts.context(named: session.ref.context) else { return "Its context isn't known." }
        return KubeWriteCheck.rule(.resize, for: context, kind: session.ref.kind).refused
    }

    /// Resize…: the pod's Resize in Place sheet, Sizing's values typed over
    /// its own — then the sheet's checks and the write's own confirmation.
    package func resizeFromSizing(_ session: KubeDetailSession) {
        guard session.ref.isPod else { return }
        let suggestions = sizingSuggestions(of: session)
        guard !suggestions.isEmpty else { return }
        openResizeSheet(session.ref, suggested: suggestions)
    }

    // MARK: Write to Checkout (K8S-N4)

    /// The workload's object as a finding's subject: what the checkout's manifests are searched for.
    private func sizingSubjectObject(_ ref: KubeObjectRef) -> KubeHealth.Subject {
        KubeHealth.Subject(apiVersion: ref.kind.groupVersion, kind: ref.kind.kind, namespace: ref.namespace, name: ref.name)
    }

    /// The checkout bound where a workload's card's object lives: the
    /// selected tab's, else another's; nil for a pod or a namespace, or
    /// nothing suggested.
    package func sizingCheckoutBinding(_ session: KubeDetailSession) -> KubeBinding? {
        guard case .workload(let namespace, _, _) = sizingSubject(of: session.ref), sizingYAML(of: session) != nil else { return nil }
        return KubeBindingStore.shared.binding(on: session.ref.context, namespace: namespace, preferring: actions?.selectedBinding())
    }

    /// Write to Checkout…: the suggestion handed to the bound checkout's
    /// agent with the committed files that name the workload and the
    /// object masked — the Ask Agent sheet shows it whole first; the edit
    /// is a diff in the changes pane, never a write to the cluster.
    package func writeSizingToCheckout(_ session: KubeDetailSession) {
        guard let binding = sizingCheckoutBinding(session), let yaml = sizingYAML(of: session) else { return }
        let subject = sizingSubjectObject(session.ref)
        let name = URL(fileURLWithPath: binding.checkout).lastPathComponent
        handToCheckout(subject, context: session.ref.context, binding: binding, busy: "sizing:\(subject.said)") { context, files, more, shown, scrub in
            KubeSizing.checkoutBrief(
                subject, yaml: yaml, context: context, checkout: binding.checkout, checkoutName: name, files: files, moreFiles: more, object: shown, scrub: scrub)
        }
    }

    // MARK: A namespace's table (K8S-N4)

    /// Save as CSV…: the table, every row, in the order shown.
    package func saveSizingTable(_ reading: KubeSizingReading, order: KubeSizingTable.Order) {
        guard case .namespace(let namespace) = reading.request.subject, !reading.table.isEmpty else { return }
        actions?.save("sizing-\(namespace).csv", KubeSizingTable.csv(reading.table, order: order))
    }

    /// A row's workload: its detail, as a link is followed.
    package func openSizingRow(_ row: KubeSizingTableRow, namespace: String) {
        guard !row.kind.isEmpty else { return }
        _ = follow(KubeLink(apiVersion: row.kind == "Job" ? "batch/v1" : "apps/v1", kind: row.kind, namespace: namespace, name: row.workload))
    }
}
