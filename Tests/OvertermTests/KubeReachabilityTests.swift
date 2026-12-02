import XCTest

@testable import OvertermKubernetes

/// K8S-N9: reachability from standard NetworkPolicies — a pod's ingress
/// and egress isolation, the policy that allows a peer or none, selectors,
/// namespace selectors, ipBlocks, ports — and the scope sentence on every
/// answer.
final class KubeReachabilityTests: XCTestCase {
    private static let web = KubeReachPod(name: "web-1", namespace: "shop", labels: ["app": "web"], ip: "10.0.0.5", namedPorts: ["http": 8080])
    private static let api = KubeReachPod(name: "api-1", namespace: "shop", labels: ["app": "api"], ip: "10.0.0.6", namedPorts: ["grpc": 9090])
    private static let db = KubeReachPod(name: "db-0", namespace: "shop", labels: ["app": "db"], ip: "10.0.0.7", namedPorts: ["pg": 5432])
    private static let prom = KubeReachPod(name: "prom-0", namespace: "monitoring", labels: ["app": "prometheus"], ip: "10.0.1.2")
    private static let other = KubeReachPod(name: "x-1", namespace: "other", labels: ["app": "web"], ip: "10.0.2.2")
    private static let namespaces: [String: [String: String]] = [
        "shop": ["kubernetes.io/metadata.name": "shop"], "monitoring": ["kubernetes.io/metadata.name": "monitoring", "team": "obs"],
        "other": ["kubernetes.io/metadata.name": "other"],
    ]

    private func world(_ policies: [KubeNetworkPolicy], namespaces: [String: [String: String]]? = KubeReachabilityTests.namespaces) -> KubeReachWorld {
        KubeReachWorld(policies: policies, pods: [Self.web, Self.api, Self.db, Self.prom, Self.other], namespaces: namespaces)
    }

    private func policy(_ json: String) throws -> KubeNetworkPolicy {
        let object = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any])
        return try XCTUnwrap(KubeNetworkPolicy(json: object))
    }

    // MARK: Reading a policy

    func testPolicyTypesDefaultAsTheAPIDoes() throws {
        let ingressOnly = try policy(#"{"metadata":{"name":"a","namespace":"shop"},"spec":{"podSelector":{}}}"#)
        XCTAssertEqual(ingressOnly.types, [.ingress], "no policyTypes, no egress: Ingress")
        let both = try policy(#"{"metadata":{"name":"b","namespace":"shop"},"spec":{"podSelector":{},"egress":[{}]}}"#)
        XCTAssertEqual(both.types, [.ingress, .egress], "egress rules: Egress too")
        let egressOnly = try policy(#"{"metadata":{"name":"c","namespace":"shop"},"spec":{"podSelector":{},"policyTypes":["Egress"]}}"#)
        XCTAssertEqual(egressOnly.types, [.egress])
        XCTAssertNil(KubeNetworkPolicy(json: ["spec": [:]]), "no name, no policy")
    }

    func testPeersAndPortsAreReadByShape() throws {
        let read = try policy(
            #"""
            {"metadata":{"name":"p","namespace":"shop"},"spec":{"podSelector":{"matchLabels":{"app":"db"}},"ingress":[
              {"from":[{"podSelector":{"matchLabels":{"app":"api"}}},
                       {"namespaceSelector":{"matchLabels":{"team":"obs"}},"podSelector":{"matchExpressions":[{"key":"app","operator":"In","values":["prometheus"]}]}},
                       {"namespaceSelector":{}},
                       {"ipBlock":{"cidr":"10.0.0.0/16","except":["10.0.0.6/32"]}},
                       {}],
               "ports":[{"port":5432},{"port":"pg","protocol":"TCP"},{"port":30000,"endPort":30010,"protocol":"UDP"},{"protocol":"SCTP"}]}]}}
            """#)
        let rule = try XCTUnwrap(read.ingress.first)
        XCTAssertEqual(rule.peers?.count, 5)
        XCTAssertEqual(rule.peers?[0], .pods(KubePolicySelector(labels: ["app": "api"])))
        guard case .namespaces(let ns, let pods)? = rule.peers?[1] else { return XCTFail("namespace and pods") }
        XCTAssertEqual(ns.labels, ["team": "obs"])
        XCTAssertEqual(pods?.requirements.first?.op, .in)
        XCTAssertEqual(rule.peers?[2], .namespaces(KubePolicySelector(), pods: nil))
        XCTAssertEqual(rule.peers?[3], .ipBlock(cidr: "10.0.0.0/16", except: ["10.0.0.6/32"]))
        XCTAssertEqual(rule.peers?[4], .unreadable, "an empty peer is no shape the API accepts")
        XCTAssertEqual(rule.ports?.map(\.said), ["TCP 5432", "TCP pg", "UDP 30000-30010", "any SCTP port"])
    }

    func testSelectorsMatchAsTheAPIMatches() {
        let selector = KubePolicySelector(
            labels: ["app": "web"],
            requirements: [
                .init(key: "tier", op: .in, values: ["front", "edge"]), .init(key: "legacy", op: .doesNotExist, values: []),
                .init(key: "env", op: .notIn, values: ["prod"]), .init(key: "team", op: .exists, values: []),
            ])
        XCTAssertTrue(selector.matches(["app": "web", "tier": "front", "team": "a"]))
        XCTAssertTrue(selector.matches(["app": "web", "tier": "edge", "team": "a", "env": "dev"]))
        XCTAssertFalse(selector.matches(["app": "web", "tier": "front", "team": "a", "env": "prod"]), "NotIn")
        XCTAssertFalse(selector.matches(["app": "web", "tier": "front", "team": "a", "legacy": "1"]), "DoesNotExist")
        XCTAssertFalse(selector.matches(["app": "web", "tier": "back", "team": "a"]), "In")
        XCTAssertFalse(selector.matches(["app": "web", "tier": "front"]), "Exists")
        XCTAssertTrue(KubePolicySelector().matches([:]), "empty matches everything")
        let odd = KubePolicySelector(json: ["matchExpressions": [["key": "a", "operator": "Gt", "values": ["1"]]]])
        XCTAssertEqual(odd?.unreadable, true)
        XCTAssertEqual(odd?.matches(["a": "2"]), false, "an operator it can't read matches nothing")
        XCTAssertEqual(selector.said, "app=web,tier in (edge,front),!legacy,env notin (prod),team")
    }

    // MARK: Isolation

    func testNoPolicySelectingAPodLeavesItOpenBothWays() {
        let world = world([KubeNetworkPolicy(name: "db-only", namespace: "shop", podSelector: KubePolicySelector(labels: ["app": "db"]), types: [.ingress])])
        XCTAssertEqual(KubeReachability.isolation(of: Self.web, .ingress, in: world), .open)
        XCTAssertEqual(KubeReachability.verdict(for: Self.web, .ingress, peer: Self.other, port: 8080, portsOf: Self.web, in: world), .open)
        XCTAssertEqual(KubeReachability.side(of: Self.web, .ingress, in: world).lines, ["No NetworkPolicy selects it for ingress: any pod or address may reach it."])
        XCTAssertEqual(KubeReachability.isolation(of: Self.db, .egress, in: world), .open, "an Ingress policy isolates no egress")
    }

    func testDefaultDenyIsolatesAndNamesThePolicyWithNothingAllowed() {
        let deny = KubeNetworkPolicy(name: "default-deny", namespace: "shop", types: [.ingress, .egress])
        let world = world([deny])
        XCTAssertEqual(KubeReachability.verdict(for: Self.db, .ingress, peer: Self.api, port: 5432, portsOf: Self.db, in: world), .denied(isolatedBy: ["default-deny"]))
        XCTAssertEqual(
            KubeReachability.side(of: Self.db, .ingress, in: world).lines,
            ["Isolated for ingress by default-deny, and no policy allows any: nothing may reach it."])
        XCTAssertEqual(
            KubeReachability.side(of: Self.db, .egress, in: world).lines,
            ["Isolated for egress by default-deny, and no policy allows any: it may reach nothing (DNS included)."])
        XCTAssertEqual(KubeReachability.isolation(of: Self.other, .ingress, in: world), .open, "another namespace's pods aren't selected")
    }

    // MARK: Allowing

    func testAPodSelectorPeerIsThePolicysNamespaceOnlyAndPortsCount() {
        let allow = KubeNetworkPolicy(
            name: "db-from-api", namespace: "shop", podSelector: KubePolicySelector(labels: ["app": "db"]), types: [.ingress],
            ingress: [.init(peers: [.pods(KubePolicySelector(labels: ["app": "api"]))], ports: [.init(port: "pg")])])
        let world = world([allow])
        XCTAssertEqual(
            KubeReachability.verdict(for: Self.db, .ingress, peer: Self.api, port: 5432, portsOf: Self.db, in: world),
            .allowed(policies: ["db-from-api"], ports: "TCP pg"), "a named port is the destination's")
        XCTAssertEqual(
            KubeReachability.verdict(for: Self.db, .ingress, peer: Self.api, port: 22, portsOf: Self.db, in: world), .denied(isolatedBy: ["db-from-api"]),
            "another port: no")
        XCTAssertEqual(
            KubeReachability.verdict(for: Self.db, .ingress, peer: Self.web, port: 5432, portsOf: Self.db, in: world), .denied(isolatedBy: ["db-from-api"]))
        var api = Self.api
        api.namespace = "other"
        XCTAssertEqual(
            KubeReachability.verdict(for: Self.db, .ingress, peer: api, port: 5432, portsOf: Self.db, in: world), .denied(isolatedBy: ["db-from-api"]),
            "a podSelector alone is the policy's namespace")
        XCTAssertEqual(
            KubeReachability.side(of: Self.db, .ingress, in: world).lines,
            ["Isolated for ingress by db-from-api; allowed only:", "db-from-api allows from pods app=api in shop on TCP pg"])
    }

    func testPoliciesAddUpAndEachAllowingOneIsNamed() {
        let a = KubeNetworkPolicy(
            name: "a", namespace: "shop", podSelector: KubePolicySelector(labels: ["app": "db"]), types: [.ingress],
            ingress: [.init(peers: [.pods(KubePolicySelector(labels: ["app": "api"]))], ports: nil)])
        let b = KubeNetworkPolicy(
            name: "b", namespace: "shop", podSelector: KubePolicySelector(labels: ["app": "db"]), types: [.ingress],
            ingress: [.init(peers: [.pods(KubePolicySelector())], ports: [.init(port: "5432")])])
        let world = world([a, b])
        XCTAssertEqual(
            KubeReachability.verdict(for: Self.db, .ingress, peer: Self.api, port: 5432, portsOf: Self.db, in: world),
            .allowed(policies: ["a", "b"], ports: "every port; TCP 5432"))
        XCTAssertEqual(
            KubeReachability.verdict(for: Self.db, .ingress, peer: Self.web, port: 5432, portsOf: Self.db, in: world),
            .allowed(policies: ["b"], ports: "TCP 5432"), "an empty pod selector: every pod of its namespace")
        XCTAssertEqual(KubeReachability.verdict(for: Self.db, .ingress, peer: Self.web, port: 80, portsOf: Self.db, in: world), .denied(isolatedBy: ["a", "b"]))
    }

    func testNamespaceSelectorsAndTheirPodSelectorTogether() {
        let scrape = KubeNetworkPolicy(
            name: "allow-prometheus", namespace: "shop", types: [.ingress],
            ingress: [.init(peers: [.namespaces(KubePolicySelector(labels: ["team": "obs"]), pods: KubePolicySelector(labels: ["app": "prometheus"]))], ports: nil)])
        let world = world([scrape])
        XCTAssertEqual(
            KubeReachability.verdict(for: Self.web, .ingress, peer: Self.prom, port: 8080, portsOf: Self.web, in: world),
            .allowed(policies: ["allow-prometheus"], ports: "every port"))
        var impostor = Self.prom
        impostor.namespace = "other"
        XCTAssertEqual(
            KubeReachability.verdict(for: Self.web, .ingress, peer: impostor, port: 8080, portsOf: Self.web, in: world), .denied(isolatedBy: ["allow-prometheus"]),
            "the namespace must match too")
        XCTAssertEqual(
            KubeReachability.verdict(for: Self.web, .ingress, peer: Self.api, port: 8080, portsOf: Self.web, in: world), .denied(isolatedBy: ["allow-prometheus"]),
            "and the pod")
        let any = KubeNetworkPolicy(name: "any-ns", namespace: "shop", types: [.ingress], ingress: [.init(peers: [.namespaces(KubePolicySelector(), pods: nil)], ports: nil)])
        XCTAssertEqual(
            KubeReachability.verdict(for: Self.web, .ingress, peer: Self.other, port: nil, portsOf: Self.web, in: self.world([any])),
            .allowed(policies: ["any-ns"], ports: "every port"), "an empty namespace selector: every namespace")
    }

    func testUnreadNamespacesLeaveANamespaceSelectorUndecidedNeverAllowed() {
        let scrape = KubeNetworkPolicy(
            name: "allow-prometheus", namespace: "shop", types: [.ingress],
            ingress: [.init(peers: [.namespaces(KubePolicySelector(labels: ["team": "obs"]), pods: nil)], ports: nil)])
        let blind = world([scrape], namespaces: nil)
        guard case .unknown(let why) = KubeReachability.verdict(for: Self.web, .ingress, peer: Self.prom, port: nil, portsOf: Self.web, in: blind) else {
            return XCTFail("undecided")
        }
        XCTAssertTrue(why.contains("namespace monitoring's labels couldn't be read"), why)
        XCTAssertFalse(KubeReachability.verdict(for: Self.web, .ingress, peer: Self.prom, port: nil, portsOf: Self.web, in: blind).isAllowed)
        let report = KubeReachability.report(for: Self.web, in: blind)
        XCTAssertTrue(report.contains { $0.hasPrefix("Namespaces couldn't be listed") }, "\(report)")
    }

    func testIPBlocksByCIDRWithExceptions() {
        let block = KubeNetworkPolicy(
            name: "from-lan", namespace: "shop", podSelector: KubePolicySelector(labels: ["app": "web"]), types: [.ingress],
            ingress: [.init(peers: [.ipBlock(cidr: "10.0.0.0/24", except: ["10.0.0.6/32"])], ports: nil)])
        let world = world([block])
        XCTAssertEqual(
            KubeReachability.verdict(for: Self.web, .ingress, peer: Self.db, port: 8080, portsOf: Self.web, in: world),
            .allowed(policies: ["from-lan"], ports: "every port"))
        XCTAssertEqual(
            KubeReachability.verdict(for: Self.web, .ingress, peer: Self.api, port: 8080, portsOf: Self.web, in: world), .denied(isolatedBy: ["from-lan"]),
            "the exception")
        XCTAssertEqual(
            KubeReachability.verdict(for: Self.web, .ingress, peer: Self.prom, port: 8080, portsOf: Self.web, in: world), .denied(isolatedBy: ["from-lan"]),
            "outside the block")
        XCTAssertTrue(KubeCIDR.contains("0.0.0.0/0", "192.168.1.1"))
        XCTAssertFalse(KubeCIDR.contains("10.0.0.0/8", "fd00::1"), "IPv6 is not decided inside")
        XCTAssertFalse(KubeCIDR.contains("10.0.0.0/33", "10.0.0.1"))
        XCTAssertNil(KubeCIDR.v4("10.0.0.256"))
    }

    func testPortRangesAndProtocols() {
        let range = KubeNetworkPolicy(
            name: "range", namespace: "shop", podSelector: KubePolicySelector(labels: ["app": "api"]), types: [.ingress],
            ingress: [.init(peers: nil, ports: [.init(proto: "TCP", port: "9000", endPort: 9100), .init(proto: "UDP", port: "53")])])
        let world = world([range])
        XCTAssertTrue(KubeReachability.verdict(for: Self.api, .ingress, peer: Self.web, port: 9090, portsOf: Self.api, in: world).isAllowed)
        XCTAssertFalse(KubeReachability.verdict(for: Self.api, .ingress, peer: Self.web, port: 9101, portsOf: Self.api, in: world).isAllowed)
        XCTAssertFalse(KubeReachability.verdict(for: Self.api, .ingress, peer: Self.web, port: 53, portsOf: Self.api, in: world).isAllowed, "UDP's 53, not TCP's")
        XCTAssertTrue(KubeReachability.verdict(for: Self.api, .ingress, peer: Self.web, port: 53, proto: "UDP", portsOf: Self.api, in: world).isAllowed)
        XCTAssertTrue(KubeReachability.verdict(for: Self.api, .ingress, peer: Self.web, port: nil, portsOf: Self.api, in: world).isAllowed, "any port: one allowed")
        var named = KubeNetworkPolicy(
            name: "named", namespace: "shop", podSelector: KubePolicySelector(labels: ["app": "api"]), types: [.ingress],
            ingress: [.init(peers: nil, ports: [.init(port: "nope")])])
        named.name = "named"
        XCTAssertFalse(
            KubeReachability.verdict(for: Self.api, .ingress, peer: Self.web, port: 9090, portsOf: Self.api, in: self.world([named])).isAllowed,
            "a named port the pod doesn't have allows nothing")
    }

    // MARK: Both sides

    func testAConnectionNeedsTheSourcesEgressAndTheDestinationsIngress() {
        let egress = KubeNetworkPolicy(
            name: "web-egress", namespace: "shop", podSelector: KubePolicySelector(labels: ["app": "web"]), types: [.egress],
            egress: [.init(peers: [.pods(KubePolicySelector(labels: ["app": "api"]))], ports: [.init(port: "grpc")])])
        let ingress = KubeNetworkPolicy(
            name: "api-ingress", namespace: "shop", podSelector: KubePolicySelector(labels: ["app": "api"]), types: [.ingress],
            ingress: [.init(peers: [.pods(KubePolicySelector(labels: ["app": "web"]))], ports: nil)])
        let both = KubeReachability.reach(from: Self.web, to: Self.api, port: 9090, in: world([egress, ingress]))
        XCTAssertEqual(both.egress, .allowed(policies: ["web-egress"], ports: "TCP grpc"), "the egress's named port is the destination's")
        XCTAssertEqual(both.ingress, .allowed(policies: ["api-ingress"], ports: "every port"))
        let toDB = KubeReachability.reach(from: Self.web, to: Self.db, port: 5432, in: world([egress, ingress]))
        XCTAssertEqual(toDB.egress, .denied(isolatedBy: ["web-egress"]))
        XCTAssertEqual(toDB.ingress, .open, "db's ingress open, but web may not send")
    }

    // MARK: The answer

    func testEveryReportStartsWithItsScopeAndNamesPodsBothWays() {
        let deny = KubeNetworkPolicy(name: "default-deny", namespace: "shop", types: [.ingress])
        let allow = KubeNetworkPolicy(
            name: "db-from-api", namespace: "shop", podSelector: KubePolicySelector(labels: ["app": "db"]), types: [.ingress],
            ingress: [.init(peers: [.pods(KubePolicySelector(labels: ["app": "api"]))], ports: [.init(port: "5432")])])
        let report = KubeReachability.report(for: Self.db, in: world([deny, allow]))
        XCTAssertEqual(report.first, KubeReachability.scope)
        XCTAssertTrue(KubeReachability.scope.contains("Cilium") && KubeReachability.scope.contains("Calico") && KubeReachability.scope.contains("enforces"))
        XCTAssertTrue(report.contains("  Isolated for ingress by db-from-api, default-deny; allowed only:"), "\(report)")
        XCTAssertTrue(report.contains("  db-from-api allows from pods app=api in shop on TCP 5432"), "\(report)")
        XCTAssertTrue(report.contains { $0.contains("Listed pods that may reach it: shop/api-1 (db-from-api; TCP 5432)") }, "\(report)")
        XCTAssertTrue(report.contains { $0.contains("Listed pods that no policy allows:") && $0.contains("shop/web-1") && $0.contains("other/x-1") }, "\(report)")
        XCTAssertTrue(report.contains("  No NetworkPolicy selects it for egress: it may reach any pod or address."))
        let many = KubeReachWorld(
            policies: [deny], pods: [Self.db] + (0..<30).map { KubeReachPod(name: "p\($0)", namespace: "shop") }, namespaces: Self.namespaces)
        XCTAssertTrue(KubeReachability.report(for: Self.db, in: many, limit: 5).contains { $0.hasSuffix("and 25 more") })
    }

    // MARK: The tab's answer from what it read

    private func data(_ object: Any) -> Data { (try? JSONSerialization.data(withJSONObject: object)) ?? Data() }

    func testAServiceAnswersForItsPodsAndSaysWhatItCouldntRead() {
        let policies = data([
            "items": [
                ["metadata": ["name": "deny", "namespace": "shop"], "spec": ["podSelector": [:], "policyTypes": ["Ingress"]]]
            ]
        ])
        let pods = data([
            "items": [
                ["metadata": ["name": "db-0", "namespace": "shop", "labels": ["app": "db"]]],
                ["metadata": ["name": "db-1", "namespace": "shop", "labels": ["app": "db"]]],
                ["metadata": ["name": "web-1", "namespace": "shop", "labels": ["app": "web"]]],
            ]
        ])
        let service = data(["metadata": ["name": "db", "namespace": "shop"], "spec": ["selector": ["app": "db"]]])
        let made = KubeNetworkSession.answer(object: service, isService: true, policies: policies, pods: pods, namespaces: nil)
        XCTAssertEqual(made.lines.first, KubeReachability.scope)
        XCTAssertTrue(made.lines.contains { $0.hasPrefix("Service shop/db selects 2 pods") }, "\(made.lines)")
        XCTAssertEqual(made.lines.filter { $0.hasPrefix("Ingress to") }, ["Ingress to shop/db-0:"], "one answer for pods with the same labels")
        XCTAssertTrue(made.lines.contains("  Isolated for ingress by deny, and no policy allows any: nothing may reach it."))
        XCTAssertEqual(made.policies, ["deny"])

        let manual = KubeNetworkSession.answer(
            object: data(["metadata": ["name": "ext", "namespace": "shop"], "spec": [:]]), isService: true, policies: data(["items": []]), pods: nil,
            namespaces: nil)
        XCTAssertEqual(manual.lines.first, KubeReachability.scope)
        XCTAssertTrue(manual.lines.contains { $0.contains("has no selector") }, "\(manual.lines)")
        XCTAssertTrue(manual.lines.contains { $0.hasPrefix("The namespace's pods couldn't be listed") })
        XCTAssertTrue(manual.lines.contains("No NetworkPolicy in this namespace."))

        let pod = KubeNetworkSession.answer(
            object: data(["metadata": ["name": "web-1", "namespace": "shop", "labels": ["app": "web"]]]), isService: false, policies: data(["items": []]),
            pods: pods, namespaces: data(["items": [], "metadata": ["continue": "x"]]))
        XCTAssertTrue(pod.lines.contains("  No NetworkPolicy selects it for ingress: any pod or address may reach it."), "\(pod.lines)")
    }
}
