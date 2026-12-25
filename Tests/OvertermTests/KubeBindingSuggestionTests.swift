import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker
@testable import OvertermKubernetes
@testable import OvertermTerraform
@testable import OvertermShell
@testable import OvertermOvergit
@testable import OvertermAPI
@testable import OvertermNotes
@testable import OvertermSimulator
@testable import OvertermUsage
@testable import OvertermSettingsPage
@testable import OvertermAgents
@testable import OvertermActivity
@testable import OvertermE2E

/// The unbound rail's words and its one-press binding (`KubePagePoint`,
/// `KubeBindingSuggestion`), pure: the page's context and the files' one
/// namespace, else the context's own; several, none, or one the context
/// doesn't have suggests nothing and says why; production is carried.
final class KubeBindingSuggestionTests: XCTestCase {
    private let dev = KubePagePoint(context: "fake-dev", production: false, source: .current, namespace: "default")
    private let prod = KubePagePoint(context: "do-ams3-promptrails-prod", production: true, source: .current)

    func testTheFilesOneNamespaceIsSuggested() {
        let suggestion = KubeBindingSuggestion.of(dev, files: ["shop"], known: ["default", "shop"])
        XCTAssertEqual(suggestion, .bind(context: "fake-dev", namespace: "shop", production: false))
        XCTAssertEqual(suggestion.label, "Bind to fake-dev · shop")
    }

    func testUnknownNamespacesDontStopIt() {
        XCTAssertEqual(KubeBindingSuggestion.of(dev, files: ["shop"], known: nil), .bind(context: "fake-dev", namespace: "shop", production: false))
        XCTAssertEqual(KubeBindingSuggestion.of(dev, files: ["shop"], known: []), .bind(context: "fake-dev", namespace: "shop", production: false))
    }

    func testSeveralNamespacesSuggestNothing() {
        let suggestion = KubeBindingSuggestion.of(dev, files: ["a", "b", "c", "d"], known: nil)
        guard case .unsuggested(let why) = suggestion else { return XCTFail("\(suggestion)") }
        XCTAssertEqual(why, "The files name 4 namespaces (a, b, c…): choose one.")
        XCTAssertNil(suggestion.label)
    }

    func testNoneInTheFilesFallsBackToTheContexts() {
        XCTAssertEqual(KubeBindingSuggestion.of(dev, files: [], known: nil), .bind(context: "fake-dev", namespace: "default", production: false))
        let suggestion = KubeBindingSuggestion.of(prod, files: [], known: nil)
        guard case .unsuggested(let why) = suggestion else { return XCTFail("\(suggestion)") }
        XCTAssertEqual(why, "Neither the files nor do-ams3-promptrails-prod name a namespace: choose one.")
    }

    func testANamespaceMissingOnTheContextIsNotSuggested() {
        let suggestion = KubeBindingSuggestion.of(dev, files: ["monitoring"], known: ["default", "shop"])
        XCTAssertEqual(suggestion, .unsuggested("The files' namespace monitoring isn't on fake-dev: choose one."))
        XCTAssertEqual(
            KubeBindingSuggestion.of(dev, files: [], known: ["shop"]), .unsuggested("The context's namespace default isn't on fake-dev: choose one."))
    }

    func testProductionIsFlagged() {
        XCTAssertEqual(
            KubeBindingSuggestion.of(prod, files: ["monitoring"], known: ["monitoring"]),
            .bind(context: "do-ams3-promptrails-prod", namespace: "monitoring", production: true))
        XCTAssertEqual(prod.said, "Not bound — the Kubernetes page follows kubeconfig's current context, do-ams3-promptrails-prod (production).")
        XCTAssertEqual(prod.whose, "current context")
    }

    func testWhereThePagePointsIsSaid() {
        XCTAssertEqual(
            KubePagePoint(context: "fake-dev", production: false, source: .page).said,
            "Not bound — the Kubernetes page is on fake-dev, not kubeconfig's current context.")
        XCTAssertEqual(
            KubePagePoint(context: "fake-dev", production: false, source: .first).said,
            "Not bound — kubeconfig names no current context; the Kubernetes page opens on fake-dev.")
        XCTAssertEqual(KubePagePoint(context: "fake-dev", production: false, source: .page).whose, "the page's context")
    }

    func testTheGuessListsTheNamespacesTheFilesName() {
        func manifest(_ name: String, _ namespace: String) -> KubeCheckoutFile {
            KubeCheckoutFile(
                path: "\(name).yaml", kind: .manifest, text: "apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: \(name)\n  namespace: \(namespace)\n")
        }
        XCTAssertEqual(KubeBindingGuess.from([manifest("a", "shop"), manifest("b", "shop")]).namespaces, ["shop"])
        XCTAssertEqual(KubeBindingGuess.from([manifest("a", "shop"), manifest("b", "jobs")]).namespaces, ["jobs", "shop"])
        // A kustomization's namespace is set on everything it renders.
        let kustomization = KubeCheckoutFile(path: "kustomization.yaml", kind: .kustomization, text: "namespace: monitoring\nresources: [a.yaml]\n")
        XCTAssertEqual(KubeBindingGuess.from([kustomization, manifest("a", "shop"), manifest("b", "jobs")]).namespaces, ["monitoring"])
        XCTAssertEqual(KubeBindingGuess.from([manifest("a", "shop")]).namespaces.count, 1)
        XCTAssertEqual(KubeBindingGuess.from([]).namespaces, [])
    }
}
