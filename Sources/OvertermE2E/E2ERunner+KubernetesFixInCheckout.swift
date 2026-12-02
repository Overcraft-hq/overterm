#if E2E
import AppKit

/// Fix in Checkout (K8S-N3), in the `kubernetes` scenario's checkout part:
/// a finding about the Deployment the bound checkout's committed manifest
/// names is offered to its agent — the finding, the object, `k8s/api.yaml`
/// as committed, the rules that keep it off the cluster — and the brief
/// offered to the checkout's agent first; a finding on a check a manifest
/// doesn't fix, or in a namespace nothing is bound to, isn't offered; an
/// object no committed manifest names is said so. Nothing is written: no
/// request but GETs, the repository untouched.
extension E2ERunner {
    func fixInCheckoutChecks(_ page: KubernetesPageModel, _ fake: FakeKubeAPI, repo: URL, real: String, agentTab: Tab) async {
        check("the page shows the bound context", page.model.selectedName == "fake-dev", page.model.selectedName ?? "none")
        func finding(_ check: KubeHealth.Check, namespace: String = "shop", name: String = "shop-api") -> KubeHealth.Finding {
            KubeHealth.Finding(
                check: check, subject: KubeHealth.Subject(apiVersion: "apps/v1", kind: "Deployment", namespace: namespace, name: name),
                sentence: "container api has no readiness probe")
        }
        let probe = finding(.noReadinessProbe)
        check("Fix in Checkout is offered where the checkout is bound", page.fixInCheckoutBinding(probe)?.checkout == real)
        check("not on a check a manifest doesn't fix", page.fixInCheckoutBinding(finding(.recentRestarts)) == nil)
        check("not where nothing is bound", page.fixInCheckoutBinding(finding(.noReadinessProbe, namespace: "other")) == nil)

        let actions = page.actions
        var asked: KubeAgentBrief?
        page.actions?.askWhy = { asked = $0 }
        defer { page.actions = actions }
        fake.forgetRequests()
        page.fixInCheckout(probe)
        check("its brief is read", await eventually(15) { asked != nil && page.fixingInCheckout == nil }, page.commandProblem ?? "")
        if let brief = asked {
            check("it names the committed file", brief.text.contains("Files in ot-kube-shop that name it: k8s/api.yaml"), brief.text)
            check(
                "and carries it as committed",
                brief.parts.contains { $0.title == "k8s/api.yaml at HEAD" && $0.text.contains("name: shop-api") }, "\(brief.parts.map(\.title))")
            check("it tells the agent never to apply it to the cluster", brief.text.contains("Never apply it to the cluster"))
            check("it asks for the fix in the checkout", brief.message.contains("in this checkout's manifests — not in the cluster"), brief.message)
            check("for the checkout's agent first", brief.checkout == real && app.kubernetesBriefTargets(brief).first === agentTab)
        }
        check("nothing but GETs was asked of the cluster", fake.requests.allSatisfy { $0.method == "GET" }, "\(fake.requests.map(\.method))")
        let status = ((try? await Git.run(["status", "--porcelain"], in: repo)) ?? "?").trimmingCharacters(in: .whitespacesAndNewlines)
        check("and nothing written into the checkout", status.isEmpty, status)

        // An object no committed manifest names: said so, no brief.
        asked = nil
        page.fixInCheckout(finding(.noLimits, name: "shop-worker"))
        check(
            "an object the manifests don't name is said so",
            await eventually(15) { page.commandProblem?.hasPrefix("No committed manifest in ot-kube-shop names Deployment shop/shop-worker") == true },
            page.commandProblem ?? "none")
        check("and nothing handed over", asked == nil)
        page.commandProblem = nil

        // Sizing's Write to Checkout (K8S-N4): the same hand-off, its brief the suggestion's.
        asked = nil
        fake.forgetRequests()
        let subject = probe.subject
        let yaml = KubeSizing.resourcesYAML(
            [KubeContainerResources(name: "api", cpuRequest: "70m", memoryRequest: "46Mi", memoryLimit: "46Mi")], containers: [], window: KubeSizing.span)
        if let binding = page.fixInCheckoutBinding(probe) {
            page.handToCheckout(subject, context: "fake-dev", binding: binding, busy: "sizing:\(subject.said)") { context, files, more, shown, scrub in
                KubeSizing.checkoutBrief(
                    subject, yaml: yaml, context: context, checkout: binding.checkout, checkoutName: "ot-kube-shop", files: files, moreFiles: more, object: shown,
                    scrub: scrub)
            }
        }
        check("Write to Checkout's brief is read", await eventually(15) { asked != nil && page.fixingInCheckout == nil }, page.commandProblem ?? "")
        if let brief = asked {
            check("it asks for the suggested values in the checkout", brief.message.hasPrefix("Set the requests and limits Sizing suggests on deployment/shop-api"), brief.message)
            check("with the values and the committed file", brief.text.contains("cpu: 70m") && brief.parts.contains { $0.title == "k8s/api.yaml at HEAD" }, brief.text)
            check("for the checkout's agent first", brief.checkout == real && app.kubernetesBriefTargets(brief).first === agentTab)
        }
        check("still nothing but GETs", fake.requests.allSatisfy { $0.method == "GET" })
        let after = ((try? await Git.run(["status", "--porcelain"], in: repo)) ?? "?").trimmingCharacters(in: .whitespacesAndNewlines)
        check("and the checkout untouched", after.isEmpty, after)
    }
}
#endif
