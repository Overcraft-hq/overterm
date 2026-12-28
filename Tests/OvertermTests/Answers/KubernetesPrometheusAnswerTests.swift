import Foundation
import XCTest

@testable import OvertermKubernetes

/// Every query Overterm asks a cluster's Prometheus, as Swift writes it, for
/// the Rust side (`SharedAnswers`, docs/rust-answers.md): for each chart, for
/// what each kind of server holds and for each scope. Swift's are asked of
/// real servers every day, and Rust's can't be tried against one here: so
/// they are the same, character for character. Every name here is made up.
final class KubernetesPrometheusAnswerTests: XCTestCase {
    // MARK: What a server holds

    private typealias Profile = KubePromProfile

    /// A server by its name; the other files name one, `prometheus-profile` says what it holds.
    private static let profiles: [(name: String, profile: Profile)] = {
        let raw: [String: Int] = [
            Profile.cpuMetric: 1200, Profile.memoryMetric: 1200, "container_memory_rss": 1200, "container_cpu_cfs_throttled_periods_total": 300,
            "container_cpu_cfs_periods_total": 300, "container_network_receive_bytes_total": 400,
        ]
        let states: [String: Int] = [
            "kube_pod_status_phase": 900, Profile.requestsMetric: 800, "kube_pod_container_status_last_terminated_reason": 12, "kube_pod_owner": 200,
            "kube_replicaset_owner": 150, "kube_node_status_allocatable": 24, "kube_horizontalpodautoscaler_status_current_replicas": 4,
            "kube_horizontalpodautoscaler_status_target_metric": 4, "kube_resourcequota": 8,
        ]
        let exporter: [String: Int] = [
            "node_cpu_seconds_total": 256, "node_memory_MemAvailable_bytes": 4, "node_memory_MemTotal_bytes": 4, "node_uname_info": 4,
            KubePromQL.nodeFilesystemMetric: 12, KubePromQL.nodeNetworkMetric: 16,
        ]
        let rules: [String: Int] = [
            Profile.containerCPURate5m: 1100, Profile.containerMemoryRule: 1100, Profile.workloadRule: 200, Profile.activeRequestsRule: 700,
            Profile.nodeCPURule: 4, Profile.nodeMemoryRule: 4, Profile.nodeCPUCountRule: 4,
        ]
        let gpus: [String: Int] = [
            Profile.dcgmUtilisation: 8, Profile.dcgmEngineActive: 8, Profile.dcgmMemoryUsed: 8, Profile.dcgmMemoryFree: 8, Profile.dcgmPower: 8,
            Profile.dcgmTemperature: 8,
        ]
        func holding(_ sets: [String: Int]..., without: [String] = []) -> Profile {
            var metrics: [String: Int] = [:]
            for set in sets { metrics.merge(set) { $1 } }
            for name in without { metrics[name] = nil }
            var profile = Profile.unknown
            profile.metrics = metrics
            profile.nodeLabel = .node
            profile.scrape = 30
            return profile
        }
        /// Nobody said what it holds.
        let unknown = Profile.unknown
        /// cAdvisor's and kube-state-metrics', no rule: the `prometheus` chart as it comes.
        var plain = holding(raw, states)
        plain.nodeLabel = .instance
        plain.scrape = nil
        /// kube-prometheus-stack, with containers' files, node-exporter and all rules.
        let stack = holding(raw, states, exporter, rules, ["container_fs_usage_bytes": 60, "container_oom_events_total": 1200])
        /// Rules of an older mixin, which didn't say whose a pod is, and no rules of nodes.
        let olderRules = holding(
            raw, states, exporter, [Profile.containerCPUIrate: 1100, Profile.containerMemoryRule: 1100], ["container_oom_events_total": 1200])
        /// Its containers alone.
        var containers = holding(raw)
        containers.scrape = 15
        /// kube-state-metrics before 2.0.
        let oldStates = holding(
            raw, exporter, ["kube_pod_status_phase": 900, Profile.requestsCPUCores: 800, "kube_pod_owner": 200, "kube_replicaset_owner": 150, "kube_hpa_status_current_replicas": 4],
            ["container_fs_usage_bytes": 60])
        /// Everything scraped twice, by jobs whose names have to be quoted.
        var twice = holding(raw, states, ["container_fs_usage_bytes": 60, "container_oom_events_total": 1200])
        twice.cadvisorPath = "/metrics/cadvisor"
        twice.cadvisorJob = #"kube"let\1"#
        twice.cadvisorJobPinned = true
        twice.ksmJob = "kube-state-metrics\"\n"
        /// So many series that they are ranked over a shorter stretch, and one namespace is too much.
        var big = holding(raw.mapValues { $0 * 100 }, states, without: ["kube_replicaset_owner", "container_cpu_cfs_periods_total"])
        big.scrape = 15
        big.namespaceSeries = ["shop": 1999, "crowd": 2000]
        /// GPUs, by a pod's label that is the exporter's own.
        var gpusApart = holding(raw, states, gpus)
        gpusApart.dcgm = Profile.DCGM(podPrefix: "exported_", namesPods: true, nodeLabel: "Hostname", mig: true)
        /// GPUs, by a pod's label, some numbers not reported; no label names a node.
        var gpusPlain = holding(raw, states, gpus, without: [Profile.dcgmUtilisation, Profile.dcgmPower, Profile.dcgmMemoryFree])
        gpusPlain.dcgm = Profile.DCGM(podPrefix: "", namesPods: true, nodeLabel: nil, mig: false)
        gpusPlain.nodeLabel = nil
        /// GPUs of an exporter that names no pods, one whose labels couldn't be read.
        var gpusNameless = gpusApart
        gpusNameless.dcgm?.namesPods = false
        gpusNameless.dcgm?.nodeLabel = "node"
        var gpusUnread = gpusApart
        gpusUnread.dcgm = nil
        return [
            ("unknown", unknown), ("plain", plain), ("stack", stack), ("older-rules", olderRules), ("containers", containers), ("old-states", oldStates),
            ("twice", twice), ("big", big), ("gpus-apart", gpusApart), ("gpus-plain", gpusPlain), ("gpus-nameless", gpusNameless), ("gpus-unread", gpusUnread),
        ]
    }()

    private static func profile(_ name: String) -> Profile { profiles.first { $0.name == name }!.profile }

    func testProfiles() {
        let cases = Self.profiles.map { name, profile -> SharedAnswers.Case in
            let input: [String: Any] = [
                "name": name, "metrics": orNull(profile.metrics), "path": orNull(profile.cadvisorPath), "job": orNull(profile.cadvisorJob),
                "twice": profile.cadvisorJobPinned, "states_job": orNull(profile.ksmJob), "node_label": orNull(profile.nodeLabel?.rawValue),
                "scrape": orNull(profile.scrape.map { Int($0) }), "namespaces": profile.namespaceSeries,
                "gpus": orNull(profile.dcgm.map { ["prefix": $0.podPrefix, "names_pods": $0.namesPods, "node": orNull($0.nodeLabel), "mig": $0.mig] as [String: Any] }),
            ]
            let answer: [String: Any] = [
                "containers": profile.cadvisorMatchers, "pins": profile.cadvisorPins, "states": profile.ksmMatcher, "version": orNull(profile.ksmMajor),
                "no_states": profile.ksmMissing, "rule": orNull(profile.containerCPURule), "container_rules": profile.hasContainerRules,
                "node_rules": profile.hasNodeRules, "node_exporter": profile.hasNodeExporter, "knows_nodes": profile.nodeExporterMapped, "gpus": profile.hasDCGM,
                "throttling": profile.hasThrottling, "scrape": Int(profile.scrapeInterval), "node_label": orNull(KubeTabQueries.nodeLabel(profile)?.rawValue),
            ]
            return SharedAnswers.Case(input, answer)
        }
        SharedAnswers.check("kubernetes", "prometheus-profile", cases)
    }

    /// What is asked to find that out.
    func testProbe() {
        SharedAnswers.check(
            "kubernetes", "prometheus-probe",
            [
                SharedAnswers.Case(["asks": "what"], Profile.existsQuery), SharedAnswers.Case(["asks": "twice"], Profile.duplicatesQuery),
                SharedAnswers.Case(["asks": "oldest"], Profile.retentionQuery), SharedAnswers.Case(["asks": "gpus"], Profile.dcgmQuery),
                SharedAnswers.Case(["asks": "scrape", "job": "kubelet"], Profile.scrapeQuery(job: "kubelet")),
                SharedAnswers.Case(["asks": "scrape", "job": #"kube"let\1"#], Profile.scrapeQuery(job: #"kube"let\1"#)),
            ])
    }

    // MARK: A page

    private static let now = Date(timeIntervalSince1970: 1_800_000_000)

    private static func of(_ kind: String, _ name: String, scaler: String? = nil, namespace: String = "shop") -> [String: Any] {
        var of: [String: Any] = ["kind": kind, "name": name, "namespace": namespace]
        if let scaler { of["scaler"] = scaler }
        return of
    }

    private static var api: [String: Any] { of("Deployment", "api", scaler: "api") }
    private static var pod: [String: Any] { of("Pod", "api-5d7c9-x2k4m").merging(["cpu_limit": true, "nodes_network": false]) { $1 } }
    private static var node: [String: Any] { ["kind": "Node", "name": "worker-1.acme.example"] }
    private static var shop: [String: Any] { ["kind": "Namespace", "name": "shop"] }
    private static var scaler: [String: Any] { of("HorizontalPodAutoscaler", "api.v2") }
    private static var stateful: [String: Any] { of("StatefulSet", "db.v2") }
    private static var others: [[String: Any]] {
        [
            of("Pod", #"odd"}) or (up{x=""#, namespace: #"a\b"#).merging(["cpu_limit": false, "nodes_network": true]) { $1 }, of("Deployment", "api.v2"),
            of("DaemonSet", "agent", scaler: "agent"), of("ReplicaSet", "api-5d7c9"), of("Job", "nightly"), of("Rollout", "api"),
            // Kubernetes cuts what it makes names of.
            of("Deployment", "a-very-long-name-of-a-service-that-somebody-gave-it-all-the-same"),
        ]
    }

    private static func subject(_ of: [String: Any]) -> KubeTabSubject {
        let name = of["name"] as! String
        let namespace = of["namespace"] as? String ?? ""
        switch of["kind"] as! String {
        case "Pod": return .pod(namespace: namespace, name: name, cpuLimited: of["cpu_limit"] as! Bool, hostNetwork: of["nodes_network"] as! Bool)
        case "Node": return .node(name)
        case "Namespace": return .namespace(name)
        case "HorizontalPodAutoscaler": return .hpa(namespace: namespace, name: name)
        case let kind: return .workload(namespace: namespace, kind: kind, name: name, hpa: of["scaler"] as? String)
        }
    }

    private static func span(_ length: Int, _ step: Int) -> KubePromSpan {
        KubePromSpan(start: now.addingTimeInterval(-TimeInterval(length)), end: now, step: TimeInterval(step), refresh: nil)
    }

    /// Each object on each server, over an hour or a day in turn; and what a
    /// stretch, a name and a kind change, on two of them.
    private static func pages() -> [(String, [String: Any], Int, Int)] {
        var pages: [(String, [String: Any], Int, Int)] = []
        for (at, server) in profiles.enumerated() {
            for (nth, of) in [pod, api, scaler, node, shop, stateful].enumerated() {
                let isDay = (at + nth) % 2 == 1
                pages.append((server.name, of, isDay ? 86400 : 3600, isDay ? 300 : 30))
            }
        }
        for server in ["plain", "stack"] {
            for (length, step) in [(900, 60), (21600, 120), (604_800, 1800), (2400, 15), (5_400_000, 10800)] {
                for of in [pod, api, node, shop] { pages.append((server, of, length, step)) }
            }
            for of in others { pages.append((server, of, 3600, 30)) }
        }
        pages.append(("unknown", others[1], 3600, 30))
        pages.append(("containers", others[1], 3600, 30))
        pages.append(("containers", others[2], 604_800, 1800))
        pages.append(("big", ["kind": "Namespace", "name": "crowd"], 3600, 30))
        return pages
    }

    /// The largest, as a ranking named them.
    private static func largest(_ of: [String: Any]) -> [String: [String]] {
        switch of["kind"] as! String {
        case "Namespace": ["cpu": ["StatefulSet/db.v2", "Deployment/api", "Job/api"], "memory": ["Deployment/api"]]
        case "Pod", "Node", "HorizontalPodAutoscaler": [:]
        default: ["cpu": ["\(of["name"]!)-x.1", "\(of["name"]!)-b"], "memory": ["\(of["name"]!)-b"]]
        }
    }

    func testPages() {
        let cases = Self.pages().map { server, of, length, step -> SharedAnswers.Case in
            let request = KubeTabRequest(subject: Self.subject(of), span: .range(.hour), families: Set(KubeTabFamily.allCases).subtracting([.saved]))
            let names = Self.largest(of)
            let plan = KubeTabQueries.plan(
                request, span: Self.span(length, step), profile: Self.profile(server), ranking: names.isEmpty ? nil : KubeTabRanking(key: "", names: names))
            let answer: [String: Any] = [
                "queries": Dictionary(uniqueKeysWithValues: plan.queries.map { ($0.id, $0.promql) }), "instant": plan.queries.filter(\.instant).map(\.id),
                "refused": plan.refused.keys.map(\.rawValue).sorted(), "from": plan.tier.rawValue, "by": orNull(plan.selection?.rawValue),
            ]
            return SharedAnswers.Case(["profile": server, "of": of, "length": length, "step": step, "largest": names], answer)
        }
        SharedAnswers.check("kubernetes", "prometheus-page", cases)
    }

    /// Which are the largest, and what is counted before.
    func testRankings() {
        var cases: [SharedAnswers.Case] = []
        let counts: [(name: Any, count: KubeTabCount?)] = [
            (NSNull(), nil), ("failed", .failed), (["pods": 50, "series": 120], KubeTabCount(series: 120, pods: 50)),
            (["pods": 51, "series": 2_000_000], KubeTabCount(series: 2_000_000, pods: 51)),
        ]
        for server in Self.profiles.map(\.name) {
            for of in [Self.api, Self.stateful, Self.shop, Self.others[4], ["kind": "Namespace", "name": "crowd"]] {
                for (length, step) in [(900, 60), (21600, 120), (604_800, 1800)] {
                    let isShort = length == 900
                    if isShort, !["plain", "stack"].contains(server) { continue }
                    let isNamespace = of["kind"] as! String == "Namespace"
                    for (name, count) in isNamespace || (isShort && server != "plain") ? [counts[0]] : counts {
                        let request = KubeTabRequest(subject: Self.subject(of), span: .range(.hour), families: [.cpu, .memory])
                        let profile = Self.profile(server)
                        let plan = KubeTabQueries.ranking(request, span: Self.span(length, step), profile: profile, counted: count)
                        // With one: only what it changes.
                        if count != nil, plan?.queries == KubeTabQueries.ranking(request, span: Self.span(length, step), profile: profile)?.queries { continue }
                        let answer: [String: Any] = [
                            "queries": orNull(plan.map { plan in Dictionary(uniqueKeysWithValues: plan.queries.map { ($0.id, $0.promql) }) }),
                            "count": orNull(plan?.count?.promql ?? KubeTabQueries.namespaceCount(request, profile: profile)?.promql),
                            "skipped": orNull(plan?.skipped.sorted()),
                        ]
                        cases.append(SharedAnswers.Case(["profile": server, "of": of, "length": length, "step": step, "counted": name], answer))
                    }
                }
            }
        }
        SharedAnswers.check("kubernetes", "prometheus-ranking", cases)
    }

    // MARK: A cluster

    /// A line and what is asked with it, as it is sent; what no line carries, alone.
    private func asked(_ queries: KubeChartQueries) -> [[String]] {
        var asked: [[String]] = []
        var carried: Set<KubeChartMeasure> = []
        for (lines, parts, totals) in [(queries.series, false, queries.totals), (queries.parts, true, queries.partTotals)] {
            for line in lines {
                let beside = queries.carried(by: line.0, parts: parts)
                carried.formUnion(beside.map(\.0))
                asked.append([(parts ? "each." : "") + line.0.rawValue, KubeChartQueries.union(line, carrying: beside)])
            }
            for (measure, promql) in totals where !carried.contains(measure) { asked.append([measure.rawValue, promql]) }
        }
        return asked
    }

    func testClusters() {
        var cases: [SharedAnswers.Case] = []
        for (server, profile) in Self.profiles where !["gpus-nameless", "gpus-unread", "gpus-apart"].contains(server) {
            for range in KubeChartRange.allCases {
                func add(_ chart: String, _ queries: KubeChartQueries, step: TimeInterval, _ more: [String: Any] = [:], _ said: [String: Any] = [:]) {
                    let input: [String: Any] = ["chart": chart, "profile": server, "length": Int(range.seconds), "step": Int(step)]
                    let answer: [String: Any] = ["asked": asked(queries), "refused": queries.refused != nil, "from": orNull(queries.tier?.rawValue)]
                    cases.append(SharedAnswers.Case(input.merging(more) { $1 }, answer.merging(said) { $1 }))
                }
                add("cluster", KubeChart.cluster.queries(range: range, profile: profile), step: range.step)
                add("nodes", KubeChart.nodeQueries(range: range, profile: profile), step: KubeChart.nodeStep(range))
                for (picked, top) in [([], []), ([], ["shop", "a.b"]), (["shop"], ["shop"]), (["pay\"ments", "a.b"], ["a.b"])] as [([String], [String])] {
                    let queries = KubeChart.namespaceQueries(range: range, profile: profile, picked: picked, top: top)
                    let ranking = KubeChart.namespaceRanking(range: range, profile: profile, picked: picked)?.query
                    add("namespaces", queries, step: range.step, ["picked": picked, "largest": top], ["ranking": orNull(ranking)])
                }
            }
        }
        SharedAnswers.check("kubernetes", "prometheus-cluster", cases)
    }

    func testVolumes() {
        var cases: [SharedAnswers.Case] = []
        for (namespace, claim) in [("shop", "data-db-0"), ("a\"b", #"c\d"#)] {
            cases.append(
                SharedAnswers.Case(
                    ["namespace": namespace, "claim": claim],
                    asked(KubeChart.volume(namespace: namespace, claim: claim).queries(range: .hour))
                        + asked(KubeChart.volumeInodes(namespace: namespace, claim: claim).queries(range: .hour))))
        }
        for names in [nil, ["shop"], ["shop", "a.b"]] as [[String]?] {
            cases.append(
                SharedAnswers.Case(
                    ["namespaces": orNull(names)],
                    [
                        ["volumeUsed", KubePromQL.volumes(KubePromQL.volumeUsed, namespaces: names)],
                        ["volumeCapacity", KubePromQL.volumes(KubePromQL.volumeCapacity, namespaces: names)],
                    ]))
        }
        SharedAnswers.check("kubernetes", "prometheus-volumes", cases)
    }

    /// What a list's pods ask for.
    func testShares() {
        let cases = ["unknown", "stack", "old-states", "twice"].flatMap { server in
            ["shop", "a\"b"].map { SharedAnswers.Case(["profile": server, "namespace": $0], KubePodShares.query(namespace: $0, profile: Self.profile(server))) }
        }
        SharedAnswers.check("kubernetes", "prometheus-shares", cases)
    }

    // MARK: Seven days, for a request

    /// How far back a server keeps something: all of the seven days, less, too little.
    private static let kept: [Int?] = [nil, 200_000, 3599]

    private static func keeping(_ server: String, _ kept: Int?) -> Profile {
        var profile = profile(server)
        profile.retention = kept.map { now.addingTimeInterval(-TimeInterval($0)) }
        return profile
    }

    private static func sized(_ of: [String: Any]) -> KubeSizingSubject {
        let namespace = of["namespace"] as! String
        let name = of["name"] as! String
        let kind = of["kind"] as! String
        return kind == "Pod" ? .pod(namespace: namespace, name: name) : .workload(namespace: namespace, kind: kind, name: name)
    }

    private static let servers = profiles.map(\.name).filter { !$0.hasPrefix("gpus") }

    /// What a pod or a workload used in seven days. Without rules a
    /// workload's pods are listed first, and are read by their names.
    func testSizing() {
        var cases: [SharedAnswers.Case] = []
        for server in Self.servers {
            let isOne = ["plain", "stack"].contains(server)
            for of in [Self.pod, Self.api] + (isOne ? Self.others + [Self.stateful] : []) {
                for kept in of["name"] as! String == "api" || of["kind"] as! String == "Pod" ? Self.kept : [nil] {
                    let few = ["\(of["name"]!)-x.1", "\(of["name"]!)-b"]
                    let many = [[], few, (0..<50).map { "p-\($0)" }, (0..<51).map { "p-\($0)" }]
                    for pods in [nil] + (of["kind"] as! String == "Pod" || kept != nil ? [] : many) as [[String]?] {
                        let plan = KubeSizing.plan(Self.sized(of), profile: Self.keeping(server, kept), now: Self.now, pods: pods)
                        // With rules they aren't listed.
                        if pods != nil, plan.count == nil, plan.refused == nil, plan.tier == .rules { continue }
                        let answer: [String: Any] = [
                            "window": Int(plan.window), "queries": Dictionary(uniqueKeysWithValues: plan.queries.map { ($0.id, $0.promql) }),
                            "pods": orNull(plan.count?.promql), "refused": plan.refused != nil, "from": plan.tier.rawValue, "by": orNull(plan.selection?.rawValue),
                            "is_of_an_hour": !plan.notes.isEmpty,
                        ]
                        cases.append(
                            SharedAnswers.Case(["profile": server, "of": of, "kept": orNull(kept), "pods": orNull(pods)], answer))
                    }
                }
            }
        }
        SharedAnswers.check("kubernetes", "prometheus-sizing", cases)
    }

    /// The same of a namespace's workloads, beside what they ask for.
    func testSizingOfNamespaces() {
        var cases: [SharedAnswers.Case] = []
        for server in Self.servers {
            for kept in Self.kept {
                let profile = Self.keeping(server, kept)
                guard let window = KubeSizing.window(profile, now: Self.now) else { continue }
                for count in kept == nil ? [2, 50, 51, 2000, 2001] : [2] {
                    let pods = (0..<count).map { "p-\($0)" }
                    let isRefused = KubeSizingTable.refusal(pods: count, namespace: "shop", window: window, profile: profile) != nil
                    let queries = isRefused ? [] : KubeSizingTable.queries(namespace: "shop", pods: pods, window: window, profile: profile)
                    let answer: [String: Any] = [
                        "owners": orNull(KubeSizingTable.owners(namespace: "shop", window: window, profile: profile)), "refused": isRefused,
                        "queries": Dictionary(uniqueKeysWithValues: queries.map { ($0.id, $0.promql) }),
                    ]
                    cases.append(SharedAnswers.Case(["profile": server, "namespace": "shop", "kept": orNull(kept), "pods": count], answer))
                }
            }
        }
        SharedAnswers.check("kubernetes", "prometheus-sizing-namespace", cases)
    }

    // MARK: A person's own

    func testSaved() {
        let mine = #"{namespace="$ns",pod=~"$pod"}"#
        let queries = [
            #"sum(rate(http_requests_total{namespace="$ns",pod=~"$pod"}[$w]))"#, #"queue_depth{namespace="$ns",deployment="$name"}"#,
            #"queue_depth{namespace="$ns",app="$name",service=~"$name-(grpc|http)"}"#, #"x{namespace=`$ns`,app=`$name`,host=~`$name\.internal`}"#,
            #"x{namespace="$ns",app=~"$name",host=~"$name\\.internal"}"#, #"x{namespace="$ns",app="$name",host=~"$name$"}"#,
            "  histogram_quantile(0.99, sum by (le) (rate(seconds_bucket{namespace=\"$ns\", pod=~\"$pod\"}[$w])))\n# p99, seconds\n",
            #"sum(rate(errors_total{namespace="$ns",app="$name"}[5m])) / sum(rate(requests_total{namespace="$ns",app="$name"}[5m]))"#,
            #"{"http.server.requests", namespace="$ns", pod=~"$pod"}"#, #"{__name__=~"queue_.*",namespace="$ns",app="$name"}"#,
            #"count by (code) (x{namespace="$ns",app="$name"}) or vector(0)"#, #"rate(x{namespace="$ns",app="$name"}[5m] offset 1h) > bool 0"#,
            #"x{namespace="$ns",app="$name"} offset -5m and on (pod) group_left y{namespace="$ns",app="$name"}"#,
            "sum without (pod) (a\(mine)) unless b\(mine) atan2 c\(mine)", "rate(a\(mine)[1h])", "rate(a\(mine)[30m30m])", "topk(5, a\(mine)) == bool Inf",
            "max_over_time(a\(mine)[$w]) @ end()", "a'\(mine)'", "a{namespace='$ns', pod=~'$pod'}", "sum\(mine)", "1 + 1", "a\(mine) # $ns, up", "a{namespace=\"$ns\",pod=~\"$pod\",}",
            // None of these reads one workload alone, or for little.
            "rate(count[5m])", "max", #"x{namespace="$ns",app="$name"} + sum"#, #"x{namespace="$ns",app="$name"} offset by"#, "rate(and[5m])",
            #"x{namespace="$ns",app="$name"} + group_left"#, "sum(rate(http_requests_total[5m]))", #"x{pod=~"$pod"}"#, #"x{namespace=~"$ns",pod=~"$pod"}"#,
            #"x{namespace="$ns"}"#, #"x{namespace="$ns",pod!~"$pod"}"#, #"x{namespace="other",pod=~"$pod"}"#, #"x{namespace="$ns",pod=~"$pod|.*"}"#,
            #"x{namespace="$ns",app=~"$name.*"}"#, #"x{namespace="$ns",app=~".*$name.*"}"#, #"x{namespace="$ns",job=~"$name|.*"}"#,
            #"x{namespace="$ns",__name__="$name"}"#, #"x{exported_namespace="$ns",pod=~"$pod"}"#, #"x{foo_namespace="$ns",app="$name"}"#,
            #"x{namespace="$ns",pod="$pod"}"#, "rate(a\(mine)[5m]) * $w", "label_replace(a\(mine), \"who\", \"$name\", \"\", \"\")", "rate(a\(mine)[$ns])",
            "max_over_time(rate(a\(mine)[5m])[1h:1m])", "rate(a\(mine)[2h])", "rate(a\(mine)[30m30m1s])", "   ", "a\(mine) + " + String(repeating: "1 + ", count: 600) + "1",
            #"x{namespace="$ns",pod=~"$pod}"#, #"x{namespace="$ns",pod=~"\q"}"#, "a\(mine)[5m", "a{namespace=\"$ns\",pod=~\"$pod\"", "{}", "up{}", "a\(mine) or up",
        ]
        let whose = [("shop", "Deployment", "web", 240), ("a.b", "StatefulSet", "api.v2", 120), ("sh\"op", "Job", "nightly", 3660)]
        var cases: [SharedAnswers.Case] = []
        for (at, query) in queries.enumerated() {
            for (namespace, kind, name, window) in at < 8 ? whose : [whose[0]] {
                let filled = KubeSavedQueries.fill(query, namespace: namespace, kind: kind, name: name, window: TimeInterval(window))
                cases.append(
                    SharedAnswers.Case(["query": query, "namespace": namespace, "kind": kind, "name": name, "window": window], orNull(try? filled.get())))
            }
        }
        SharedAnswers.check("kubernetes", "prometheus-saved", cases)
    }

    // MARK: How it is asked

    func testSpans() {
        var cases: [SharedAnswers.Case] = []
        for scrape in [15, 30, 60, 120] {
            for range in KubeMetricsRange.allCases {
                for now in [1_800_000_000, 1_800_001_799] {
                    let span = KubeMetricsSpan.of(range, scrape: TimeInterval(scrape), now: Date(timeIntervalSince1970: TimeInterval(now)))
                    cases.append(SharedAnswers.Case(["range": range.rawValue, "scrape": scrape, "now": now], said(span)))
                }
            }
            for length in [60, 2400, 3750, 3751, 7500, 86400, 200_000, 7 * 86400, 90 * 86400, 5 * 365 * 86400] {
                let start = Date(timeIntervalSince1970: 1_700_000_001)
                let span = KubeMetricsSpan.of(KubeChartWindow(start: start, end: start.addingTimeInterval(TimeInterval(length)), kind: .zoom), scrape: TimeInterval(scrape))
                cases.append(SharedAnswers.Case(["start": 1_700_000_001, "length": length, "scrape": scrape], said(span)))
            }
        }
        SharedAnswers.check("kubernetes", "prometheus-span", cases)
    }

    /// What a cluster shows as a whole goes in other steps than a page does.
    func testSpansOfClusters() {
        var cases: [SharedAnswers.Case] = []
        for range in KubeChartRange.allCases {
            for now in [1_800_000_000, 1_800_001_799, 1_800_003_599] {
                let (start, end) = range.window(now: Date(timeIntervalSince1970: TimeInterval(now)))
                cases.append(
                    SharedAnswers.Case(
                        ["range": range.rawValue, "now": now],
                        [
                            "start": Int(start.timeIntervalSince1970), "end": Int(end.timeIntervalSince1970), "step": Int(range.step),
                            "again": Int(range.refresh.components.seconds), "step_of_nodes": Int(KubeChart.nodeStep(range)),
                        ]))
            }
        }
        SharedAnswers.check("kubernetes", "prometheus-span-of-cluster", cases)
    }

    private func said(_ span: KubePromSpan) -> [String: Any] {
        [
            "start": Int(span.start.timeIntervalSince1970), "end": Int(span.end.timeIntervalSince1970), "step": Int(span.step), "points": span.points,
            "again": orNull(span.refresh.map { Int($0) }),
        ]
    }

    /// A Service as a person writes it, and the only paths its proxy lets through.
    func testServices() {
        let long = String(repeating: "a", count: 63)
        let settings = [
            "monitoring/prometheus:9090", "monitoring/prometheus", " monitoring/prometheus:web ", "a/b:65535", "a/b:65536", "a/b:0", "a/b:0080", "a/b:-1", "a/b:80-81", "a/b:8a",
            "a/b:", "a/b:web-of-more-than-15", "a/b:Web", "\(long)/\(long):80", "\(long)a/b:80", "a/\(long)a:80", "", "a", "/", "a/", "/b", "a/b/c", "a/b:80:81", "a.b/c:80",
            "a/b.c:80", "A/b:80", "-a/b:80", "a/b-:80", "a/b%2F..:80", "../b:80", "a/https:prometheus:80", "a/b :80", "a/b?x:80", "a/b|c:80", "a/b:80|81", "a/é:80",
        ]
        SharedAnswers.check(
            "kubernetes", "prometheus-service",
            settings.map { setting in
                SharedAnswers.Case(
                    setting,
                    orNull(
                        KubePrometheusService(setting: setting).map {
                            ["service": $0.description, "paths": [$0.queryPath, $0.rangePath], "accepts": KubePrometheusFlags.acceptedPaths($0)] as [String: Any]
                        }))
            })
    }

    func testPaths() throws {
        let service = try XCTUnwrap(KubePrometheusService(setting: "monitoring/prometheus:9090"))
        let queries = ["up", #"sum by (pod)(rate(a{pod=~"api-.+|b\\.c",x!=""}[4m])) * 100 + 1 > 0 or b # é & c=d;%2F"#]
        var cases: [SharedAnswers.Case] = []
        for query in queries {
            cases.append(SharedAnswers.Case(["query": query], KubePromQL.instantPath(service, query)))
            cases.append(SharedAnswers.Case(["query": query, "at": 1_800_000_000], KubePromQL.instantPath(service, query, at: Self.now)))
            for (length, step) in [(3600, 30), (3600, 60), (86400, 300), (604_800, 10080), (604_800, 3600), (3600, 90)] {
                let span = Self.span(length, step)
                cases.append(
                    SharedAnswers.Case(
                        ["query": query, "length": length, "step": step],
                        KubePromQL.rangePath(service, query, start: span.start, end: span.end, step: span.step)))
            }
        }
        SharedAnswers.check("kubernetes", "prometheus-path", cases)
    }

    private func orNull(_ value: Any?) -> Any { value ?? NSNull() }
}
