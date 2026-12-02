import Foundation

// A namespace's Sizing (K8S-N4): its workloads' containers ranked by what
// they request against the week's usage — "where are requests wasted" —
// within Sizing's own bounds. Its pods and their workloads are listed
// first, over the window, from what is cheap (the mixin's workload rule,
// or kube-state-metrics' owners; never the week's cAdvisor samples); that
// list is the count the bounds read: raw cAdvisor only for at most
// `KubeQueryCost.maxSubqueryPods` pods (a subquery each measure), with the
// rules at most `maxPods`. Then two measures — CPU's p95 and memory's max,
// what a suggestion is made from — and the requests kube-state-metrics says
// each pod had, a series a pod and container, folded here into a row a
// workload and container: the highest pod's figure, as a workload's card
// says it. Advice only; CSV what is shown. Pure.

/// One workload's container in the table.
package struct KubeSizingTableRow: Equatable, Identifiable, Sendable {
    /// `Deployment`, or empty for a pod of nothing kube-state-metrics knows.
    package var kind: String
    package var workload: String
    package var container: String
    /// Its pods seen over the window.
    package var pods: Int
    package var cpuRequest: Double?
    package var cpu95: Double?
    package var memoryRequest: Double?
    package var memoryMax: Double?

    package var id: String { "\(kind)/\(workload)/\(container)" }

    /// `deployment/api`, or the pod's own name for one of nothing.
    package var said: String { kind.isEmpty ? workload : "\(kind.lowercased())/\(workload)" }

    package var cpuSuggested: Double? { cpu95.map { KubeSizing.cpuRequest(p95: $0) } }
    package var memorySuggested: Double? { memoryMax.map { KubeSizing.memory(max: $0) } }
    /// What it requests over the suggestion: positive, more than it needs.
    package var cpuSpare: Double? { cpuRequest.flatMap { request in cpuSuggested.map { request - $0 } } }
    package var memorySpare: Double? { memoryRequest.flatMap { request in memorySuggested.map { request - $0 } } }
}

package enum KubeSizingTable {
    /// The most pods a namespace's table reads with the mixin's rules.
    package static let maxPods = KubeQueryCost.rawNamespaceSeries
    /// The rows drawn; the CSV has every one.
    package static let shown = 50

    /// What the table is ranked by: the most requested over need first.
    package enum Order: String, CaseIterable, Sendable {
        case cpu, memory
        package var title: String { self == .cpu ? "CPU over need" : "Memory over need" }
    }

    /// Why a namespace's workloads can't be told apart here.
    package static let noOwners =
        "Telling this namespace's pods' workloads apart needs kube-state-metrics (kube_pod_owner and kube_replicaset_owner) or the mixin's workload rule: nothing is ranked."

    /// The pods and their workloads over the window, one series a pod:
    /// the rule's or the owners', their highest over the window in steps of
    /// an hour (one series a pod — cheap), so last week's pods count too.
    package static func owners(namespace: String, window: TimeInterval, profile: KubePromProfile) -> String? {
        guard let selection = KubeTabQueries.namespaceSelection(profile) else { return nil }
        let now = KubeTabQueries.ownersIn(namespace: namespace, selection: selection, profile: profile)
        return "max by (namespace,pod,workload,workload_type)(max_over_time((\(now))[\(KubePromQL.duration(window)):1h]))"
    }

    /// Why `pods` pods aren't ranked; nil, they are.
    package static func refusal(pods: Int, namespace: String, window: TimeInterval, profile: KubePromProfile) -> String? {
        if profile.hasContainerRules {
            guard pods > maxPods else { return nil }
            return "\(namespace) had \(pods) pods over \(KubeSizing.said(window: window)): the table reads at most \(maxPods). Size its workloads one at a time."
        }
        guard pods > KubeQueryCost.maxSubqueryPods else { return nil }
        let samples = KubeQueryCost.said(KubeQueryCost.samples(series: pods, span: window, scrape: profile.scrapeInterval))
        return "The table reads each of \(namespace)'s \(pods) pods' \(KubeSizing.said(window: window)) in a subquery, about \(samples) samples a measure, and this Prometheus "
            + "has no recording rules: it is offered for a namespace of at most \(KubeQueryCost.maxSubqueryPods) pods. Size its workloads one at a time."
    }

    /// The table's queries once its pods are listed: CPU's p95 and
    /// memory's max a pod and container, and each one's requests (cpu,
    /// memory) — those pods' alone where they are read raw.
    package static func queries(namespace: String, pods: [String], window: TimeInterval, profile: KubePromProfile) -> [KubeChartQuery] {
        let over = KubePromQL.duration(window)
        let inNamespace = KubePromQL.matchers([("namespace", namespace)])
        var queries: [KubeChartQuery] = []
        if let rule = profile.hasContainerRules ? profile.containerCPURule : nil {
            let selector = KubeTabQueries.joined([inNamespace, #"container!="""#, #"container!="POD""#])
            queries.append(
                KubeChartQuery(id: "cpu95", promql: "max by (namespace,pod,container)(quantile_over_time(0.95, \(rule){\(selector)}[\(over)]))", instant: true))
            queries.append(
                KubeChartQuery(
                    id: "memoryMax", promql: "max by (namespace,pod,container)(max_over_time(\(KubePromProfile.containerMemoryRule){\(selector)}[\(over)]))",
                    instant: true))
        } else {
            let selector = KubeTabQueries.joined([profile.cadvisorMatchers, inNamespace, KubeTabQueries.podsMatcher(pods.sorted())])
            let rate = KubePromQL.duration(KubeSizing.rateWindow(scrape: profile.scrapeInterval))
            let step = KubePromQL.duration(KubeSizing.resolution)
            let cpu = "sum by (namespace,pod,container)(rate(container_cpu_usage_seconds_total{\(selector)}[\(rate)]))"
            queries.append(KubeChartQuery(id: "cpu95", promql: "max by (namespace,pod,container)(quantile_over_time(0.95, (\(cpu))[\(over):\(step)]))", instant: true))
            queries.append(
                KubeChartQuery(
                    id: "memoryMax", promql: "max by (namespace,pod,container)(max_over_time(container_memory_working_set_bytes{\(selector)}[\(over)]))",
                    instant: true))
        }
        if !profile.ksmMissing, profile.mayHave("kube_pod_container_resource_requests") {
            for (id, resource) in [("cpuRequest", "cpu"), ("memoryRequest", "memory")] {
                let selector = KubeTabQueries.joined([profile.ksmMatcher, inNamespace, KubePromQL.matchers([("resource", resource)])])
                queries.append(
                    KubeChartQuery(
                        id: id, promql: "max by (namespace,pod,container)(max_over_time(kube_pod_container_resource_requests{\(selector)}[\(over)]))", instant: true))
            }
        }
        return queries
    }

    /// The answers folded: a row a workload and container — the highest
    /// pod's figure each, its pods counted; a pod no owner names under its
    /// own name. `owners`, the list's series; `answers` by query id.
    package static func rows(owners: [KubeSeries], answers: [String: [KubeSeries]]) -> [KubeSizingTableRow] {
        var ownerOf: [String: (kind: String, name: String)] = [:]
        for series in owners {
            guard let pod = series.labels["pod"], !pod.isEmpty else { continue }
            let workload = series.labels["workload"] ?? ""
            ownerOf[pod] = workload.isEmpty ? ("", pod) : (KubeTabQueries.kindTitle(series.labels["workload_type"] ?? ""), workload)
        }
        var rows: [String: KubeSizingTableRow] = [:]
        var podsOf: [String: Set<String>] = [:]
        func fold(_ id: String, _ apply: (inout KubeSizingTableRow, Double) -> Void) {
            for series in answers[id] ?? [] {
                guard let pod = series.labels["pod"], let container = series.labels["container"], !container.isEmpty, container != "POD",
                    let value = series.points.last?.value, value.isFinite
                else { continue }
                let owner = ownerOf[pod] ?? ("", pod)
                let key = "\(owner.kind)/\(owner.name)/\(container)"
                var row = rows[key] ?? KubeSizingTableRow(kind: owner.kind, workload: owner.name, container: container, pods: 0)
                apply(&row, value)
                podsOf[key, default: []].insert(pod)
                row.pods = podsOf[key]?.count ?? 0
                rows[key] = row
            }
        }
        fold("cpu95") { row, value in row.cpu95 = max(row.cpu95 ?? value, value) }
        fold("memoryMax") { row, value in row.memoryMax = max(row.memoryMax ?? value, value) }
        // Requests only beside usage: a container with none read has nothing to rank.
        let used = Set(rows.keys)
        fold("cpuRequest") { row, value in row.cpuRequest = max(row.cpuRequest ?? value, value) }
        fold("memoryRequest") { row, value in row.memoryRequest = max(row.memoryRequest ?? value, value) }
        return rows.filter { used.contains($0.key) }.map(\.value).sorted(by: { ordered($0, $1, by: .cpu) })
    }

    /// Most over need first; a row without a request or a figure last, by name.
    package static func ordered(_ a: KubeSizingTableRow, _ b: KubeSizingTableRow, by order: Order) -> Bool {
        let x = order == .cpu ? a.cpuSpare : a.memorySpare
        let y = order == .cpu ? b.cpuSpare : b.memorySpare
        switch (x, y) {
        case (let x?, let y?) where x != y: return x > y
        case (.some, nil): return true
        case (nil, .some): return false
        default: return a.id < b.id
        }
    }

    package static let columns = [
        "workload", "kind", "container", "pods", "cpu_request", "cpu_p95", "cpu_suggested", "cpu_over_need", "memory_request", "memory_max",
        "memory_suggested", "memory_over_need",
    ]

    /// The table as CSV, in `order`: CPU in cores, memory in bytes — numbers a spreadsheet sums.
    package static func csv(_ rows: [KubeSizingTableRow], order: Order) -> String {
        func number(_ value: Double?, _ digits: Int) -> String? { value.map { String(format: "%.\(digits)f", $0) } }
        let lines = rows.sorted { ordered($0, $1, by: order) }.map { row -> [String?] in
            [
                row.workload, row.kind, row.container, String(row.pods), number(row.cpuRequest, 3), number(row.cpu95, 3), number(row.cpuSuggested, 3),
                number(row.cpuSpare, 3), number(row.memoryRequest, 0), number(row.memoryMax, 0), number(row.memorySuggested, 0), number(row.memorySpare, 0),
            ]
        }
        return ResultExport.text(.csv, columns: columns, rows: lines)
    }

    /// What its rows add up to over need: `CPU 2.4 cores, memory 3.1 GiB more than they need`.
    package static func total(_ rows: [KubeSizingTableRow]) -> String? {
        let cpu = rows.compactMap(\.cpuSpare).filter { $0 > 0 }.reduce(0, +)
        let memory = rows.compactMap(\.memorySpare).filter { $0 > 0 }.reduce(0, +)
        guard cpu > 0 || memory > 0 else { return nil }
        return "Requested over need, where over: CPU \(KubeMetricsFormat.cpu(cpu)), memory \(KubeMetricsFormat.memory(memory))."
    }
}
