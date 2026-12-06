import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker

/// What issue-tracker#99 filled in on the Docker page: a production
/// engine (DOCK-G1), and the rest each in its own test.
final class DockerGapsTests: XCTestCase {
    // MARK: DOCK-G1

    private func endpoint(_ host: String, context: String? = nil) -> DockerEndpoint {
        DockerEndpoint(address: DockerEndpoint.address(of: host), context: context, source: context.map { "context \($0)" } ?? "DOCKER_HOST")
    }

    func testAnEngineIsProductionByItsContextOrHostAsKubernetesReadsAName() {
        XCTAssertTrue(DockerEngineClass.isProduction(endpoint("ssh://deploy@docker.prod.example.com"), raised: []))
        XCTAssertTrue(DockerEngineClass.isProduction(endpoint("unix:///var/run/docker.sock", context: "acme-prod"), raised: []))
        XCTAssertTrue(DockerEngineClass.isProduction(endpoint("tcp://10.0.0.5:2376", context: "live"), raised: []))
        XCTAssertFalse(DockerEngineClass.isProduction(endpoint("ssh://me@product-builds.example.com"), raised: []), "product isn't prod")
        XCTAssertFalse(DockerEngineClass.isProduction(endpoint("unix:///var/run/docker.sock", context: "desktop-linux"), raised: []))
        XCTAssertFalse(DockerEngineClass.isProduction(endpoint("unix:///var/run/docker.sock"), raised: []), "this Mac's, by nothing")
    }

    func testRaisedByHandByContextHostOrAddressNeverLowered() {
        XCTAssertTrue(DockerEngineClass.isProduction(endpoint("ssh://me@builder.example.com"), raised: ["Builder.Example.com"]))
        XCTAssertTrue(DockerEngineClass.isProduction(endpoint("unix:///x.sock", context: "shared"), raised: [" shared "]))
        XCTAssertTrue(DockerEngineClass.isProduction(endpoint("unix:///tmp/ot.sock"), raised: ["unix:///tmp/ot.sock"]))
        XCTAssertTrue(DockerEngineClass.isProduction(endpoint("ssh://me@acme-prod"), raised: ["something-else"]), "a list never lowers")
        XCTAssertFalse(DockerEngineClass.isProduction(endpoint("unix:///x.sock", context: "shared"), raised: ["", "share"]))
    }

    func testTheNameTypedIsTheContextElseTheHost() {
        XCTAssertEqual(DockerEngineClass.name(of: endpoint("unix:///x.sock", context: "acme-prod")), "acme-prod")
        XCTAssertEqual(DockerEngineClass.name(of: endpoint("ssh://deploy@docker.prod.example.com")), "docker.prod.example.com")
        XCTAssertEqual(DockerEngineClass.name(of: endpoint("unix:///tmp/ot.sock")), "unix:///tmp/ot.sock")
        XCTAssertTrue(DockerEngineClass.typedMatches(" acme-prod\n", name: "acme-prod"))
        XCTAssertFalse(DockerEngineClass.typedMatches("acme", name: "acme-prod"))
        XCTAssertFalse(DockerEngineClass.typedMatches(nil, name: "acme-prod"))
    }

    func testProductionAsksPlainlyOnlyWhatInterrupts() {
        let asked: [DockerEngine.ContainerAction] = [.stop, .restart, .pause, .kill]
        for action in asked { XCTAssertTrue(DockerEngineClass.asksPlainly(action), action.rawValue) }
        XCTAssertFalse(DockerEngineClass.asksPlainly(.start))
        XCTAssertFalse(DockerEngineClass.asksPlainly(.unpause))
        let question = DockerEngineClass.plainQuestion(.stop, names: ["web"], engine: "acme-prod")
        XCTAssertEqual(question.title, "Stop “web” on acme-prod?")
        XCTAssertEqual(DockerEngineClass.plainQuestion(.restart, names: ["a", "b"], engine: "acme-prod").title, "Restart 2 containers on acme-prod?")
    }

    func testTheScopeSaysProductionFirst() {
        let scope = DockerEngineClass.scope(endpoint("ssh://deploy@docker.prod.example.com"), runtime: .engine, production: true)
        XCTAssertTrue(scope.hasPrefix(WriteConfirmation.productionMark), scope)
        XCTAssertTrue(scope.contains("docker.prod.example.com"), scope)
        XCTAssertFalse(
            DockerEngineClass.scope(endpoint("unix:///tmp/ot.sock"), runtime: .engine, production: false).hasPrefix(WriteConfirmation.productionMark))
    }

    @MainActor func testTheSettingsAreHeldAndAgentsOffARemoteEngineByDefault() {
        let specs = Dictionary(uniqueKeysWithValues: SettingsSchema.all.map { ($0.key, $0) })
        XCTAssertEqual(specs["docker.agentRemoteWrites"]?.defaultValue, .bool(false))
        XCTAssertTrue(specs["docker.agentRemoteWrites"]?.heldWhenEditedOutside == true)
        XCTAssertTrue(specs["docker.productionEngines"]?.heldWhenEditedOutside == true)
        XCTAssertTrue(DockerEngineClass.remoteRefusal(host: "builder").contains("Settings ▸ Docker"))
    }

    func testCleanUpsSummarySaysWhatGoes() {
        var plan = DockerPrunePlan()
        XCTAssertEqual(plan.summary, "Nothing is listed to remove.")
        plan.buildCache = 10
        XCTAssertEqual(plan.summary, "It removes the build cache.")
    }
}
