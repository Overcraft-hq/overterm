#if E2E
import AppKit
import Foundation

/// K8S-N9's check: in fake-dev's `shop`, a default-deny and a policy that
/// lets `app=net-api` reach `app=net-db` on 5432. A pod's Network tab reads
/// the namespace's NetworkPolicies, its pods and the namespaces (three
/// GETs, no watch), and says — under the sentence that only standard
/// NetworkPolicy was read — that the database is isolated, which policy
/// lets the api in and that the web pod is let in by none; a Service's
/// answers for the pods it selects. Reads only.
extension E2ERunner {
    package func kubernetesNetwork(_ model: KubernetesModel, _ page: KubernetesPageModel, _ fake: FakeKubeAPI) async {
        let wasShowing = app.store.showingOverlay == .kubernetes
        if !wasShowing { app.toggleKubernetesPage(nil) }
        fake.addPod("net-db-0", namespace: "shop", FakeKubeAPI.Pod(ports: [FakeKubeAPI.ContainerPort(5432, name: "pg")]), labels: ["app": "net-db"])
        fake.addPod("net-api-1", namespace: "shop", labels: ["app": "net-api"])
        fake.addPod("net-web-1", namespace: "shop", labels: ["app": "net-web"])
        fake.add("networkpolicies.networking.k8s.io", "net-default-deny", namespace: "shop", fields: ["spec": ["podSelector": [:], "policyTypes": ["Ingress"]]])
        fake.add(
            "networkpolicies.networking.k8s.io", "net-db-from-api", namespace: "shop",
            fields: [
                "spec": [
                    "podSelector": ["matchLabels": ["app": "net-db"]],
                    "ingress": [["from": [["podSelector": ["matchLabels": ["app": "net-api"]]]], "ports": [["port": 5432, "protocol": "TCP"]]]],
                ]
            ])
        fake.add(
            "services", "net-db", namespace: "shop",
            fields: ["spec": ["selector": ["app": "net-db"], "ports": [["name": "pg", "port": 5432, "targetPort": "pg", "protocol": "TCP"]]]])
        defer {
            for pod in ["net-db-0", "net-api-1", "net-web-1"] { fake.deletePod(pod, namespace: "shop") }
            fake.delete("networkpolicies.networking.k8s.io", "net-default-deny", namespace: "shop")
            fake.delete("networkpolicies.networking.k8s.io", "net-db-from-api", namespace: "shop")
            fake.delete("services", "net-db", namespace: "shop")
        }
        if model.selectedName != "fake-dev" { model.select("fake-dev") }
        model.setScope(.namespace("shop"))
        page.filter = ""
        page.applySelector()
        page.closeDetail()
        page.showKind(.pods)
        check("the pods of fake-dev's shop", await eventually(15) { model.rows[KubeRowID(namespace: "shop", name: "net-db-0")] != nil })
        fake.forgetRequests()
        page.showTab(.network)
        page.open(KubeObjectRef(context: "fake-dev", kind: .pods, namespace: "shop", name: "net-db-0"), from: .list)
        check("a pod's detail has a Network tab", page.detail.map { KubeDetailTab.tabs(for: $0.ref).contains(.network) } == true && page.detailTab == .network)
        guard let network = page.detail?.network else { return check("its reachability", false) }
        check("read", await eventually(15) { network.state == .loaded }, "\(network.state)")
        let lines = network.lines
        check("every answer says it covers standard NetworkPolicy alone", lines.first == KubeReachability.scope, lines.first ?? "none")
        check(
            "isolated, by both policies", lines.contains("  Isolated for ingress by net-db-from-api, net-default-deny; allowed only:"), lines.joined(separator: "\n"))
        check("the policy that lets the api in, and its port", lines.contains("  net-db-from-api allows from pods app=net-api in shop on TCP 5432"))
        check("the api pod named with it", lines.contains { $0.contains("may reach it: shop/net-api-1 (net-db-from-api; TCP 5432)") }, lines.joined(separator: "\n"))
        check("the web pod let in by none", lines.contains { $0.hasPrefix("  Listed pods that no policy allows:") && $0.contains("shop/net-web-1") })
        check("egress open, said", lines.contains("  No NetworkPolicy selects it for egress: it may reach any pod or address."))
        let paths = fake.requests.map(\.path)
        check(
            "the namespace's policies, its pods, the namespaces — no watch",
            paths.contains("/apis/networking.k8s.io/v1/namespaces/shop/networkpolicies") && paths.contains("/api/v1/namespaces/shop/pods")
                && paths.contains("/api/v1/namespaces") && !fake.requests.contains { $0.isWatch && $0.path.hasSuffix("networkpolicies") },
            "\(paths)")
        check("drawn: the scope", await shownText(15) { $0.contains("Only standard NetworkPolicies") } != nil)
        check("drawn: the allowing policy", await shownText(15) { $0.contains("net-db-from-api allows from") } != nil)

        // A Service: its pods' answer.
        page.open(KubeObjectRef(context: "fake-dev", kind: .services, namespace: "shop", name: "net-db"), from: .list)
        check("a Service's detail stays on Network", page.detailTab == .network)
        guard let service = page.detail?.network else { return check("the Service's reachability", false) }
        check("read", await eventually(15) { service.state == .loaded }, "\(service.state)")
        check(
            "answered for the pods it selects",
            service.lines.first == KubeReachability.scope && service.lines.contains { $0.hasPrefix("Service shop/net-db selects 1 pod") }
                && service.lines.contains("  net-db-from-api allows from pods app=net-api in shop on TCP 5432"), service.lines.joined(separator: "\n"))
        check("reads only", fake.writes.isEmpty, "\(fake.writes)")

        // K8S-G8: the policy's own Overview — whom it applies to (the pods
        // listed, one list of rows) and its rules in the Network tab's words.
        page.showTab(.overview)
        if let kind = model.discovery?.kind("networkpolicies") {
            page.open(KubeObjectRef(context: "fake-dev", kind: kind, namespace: "shop", name: "net-db-from-api"), from: .list)
            check("a NetworkPolicy's detail read", await eventually(15) { page.detail?.state == .loaded && page.detail?.overview != nil })
            let overview = page.detail?.overview
            check("it says whom it applies to", overview?.item("Applies to")?.value == "pods app=net-db in shop", "\(String(describing: overview?.facts))")
            check(
                "its rule in words", overview?.section("Ingress: who may reach them")?.items.first?.value == "from pods app=net-api in shop",
                "\(String(describing: overview?.sections.map(\.title)))")
            page.detail?.loadPods()
            check(
                "the pods it selects listed",
                await eventually(15) {
                    if case .loaded(let rows) = page.detail?.pods { return rows.map(\.row.id.name) == ["net-db-0"] }
                    return false
                })
            check("drawn: its rules", await shownText(15) { $0.localizedCaseInsensitiveContains("Ingress: who may reach them") } != nil)
        } else {
            check("fake-dev serves NetworkPolicies", false)
        }
        check("still reads only", fake.writes.isEmpty, "\(fake.writes)")

        page.closeDetail()
        if !wasShowing { app.toggleKubernetesPage(nil) }
    }
}
#endif
