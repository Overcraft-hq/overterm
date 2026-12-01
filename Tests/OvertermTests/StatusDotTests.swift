import AppKit
import SwiftUI
import XCTest

@testable import OvertermAPI
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker
@testable import OvertermKubernetes

/// A status dot says its state beside its colour (A11Y-U5): a shape with
/// Differentiate Without Colour, a word for VoiceOver always.
@MainActor
final class StatusDotTests: XCTestCase {
    func testWithoutTheSettingEveryKindIsThePlainDot() {
        for kind in StatusDotKind.allCases {
            XCTAssertEqual(kind.shape(differentiate: false), .dot, "\(kind)")
        }
    }

    func testWithTheSettingEachKindHasItsOwnShape() {
        XCTAssertEqual(StatusDotKind.good.shape(differentiate: true), .symbol("checkmark.circle.fill"))
        XCTAssertEqual(StatusDotKind.failed.shape(differentiate: true), .symbol("xmark.circle.fill"))
        XCTAssertEqual(StatusDotKind.pending.shape(differentiate: true), .ring)
        XCTAssertEqual(StatusDotKind.idle.shape(differentiate: true), .dot)
        let shapes = StatusDotKind.allCases.map { $0.shape(differentiate: true) }
        XCTAssertEqual(Set(shapes.map { "\($0)" }).count, shapes.count, "no two kinds look alike")
    }

    func testTheSettingIsFollowedAsItChangesAndTheOverrideWins() {
        var system = false
        let center = NotificationCenter()
        let shapes = StatusShapes(system: { system }, center: center)
        XCTAssertFalse(shapes.differentiate)
        system = true
        center.post(name: NSWorkspace.accessibilityDisplayOptionsDidChangeNotification, object: nil)
        XCTAssertTrue(shapes.differentiate)
        shapes.override = false
        XCTAssertFalse(shapes.differentiate)
        shapes.override = nil
        XCTAssertTrue(shapes.differentiate)
    }

    func testADatabaseConnectionSaysItsState() {
        XCTAssertEqual(DatabaseStatusDot.status(.open)?.kind, .good)
        XCTAssertEqual(DatabaseStatusDot.status(.open)?.word, "Connected")
        XCTAssertEqual(DatabaseStatusDot.status(.failed("refused"))?.kind, .failed)
        XCTAssertEqual(DatabaseStatusDot.status(.connecting)?.kind, .pending)
        XCTAssertNil(DatabaseStatusDot.status(.closed), "closed shows no dot")
        XCTAssertEqual(DatabaseStatusDot.same(StorageSession.State.failed("x")), .failed("x"))
    }

    func testAContainerSaysItsState() {
        func container(_ state: String, _ status: String) -> ContainerSummary {
            ContainerSummary(Id: "abc-0123456789", Names: ["/c"], Image: "redis:7", Created: 1, Labels: [:], State: state, Status: status)
        }
        XCTAssertEqual(DockerStatusStyle.status(container("running", "Up 2 minutes")).kind, .good)
        XCTAssertEqual(DockerStatusStyle.status(container("running", "Up 2 minutes")).word, "Running")
        XCTAssertEqual(DockerStatusStyle.status(container("running", "Up 2 minutes (health: starting)")).kind, .pending)
        XCTAssertEqual(DockerStatusStyle.status(container("running", "Up 2 minutes (unhealthy)")).word, "Unhealthy")
        XCTAssertEqual(DockerStatusStyle.status(container("exited", "Exited (1) 2 minutes ago")).word, "Exited with code 1")
        XCTAssertEqual(DockerStatusStyle.status(container("exited", "Exited (0) 2 minutes ago")).kind, .idle)
        XCTAssertEqual(DockerStatusStyle.status(container("paused", "Up 2 minutes (Paused)")).kind, .pending)
        // The colour follows the kind, as before.
        XCTAssertEqual(DockerStatusStyle.color(container("exited", "Exited (1) 2 minutes ago"), idle: .gray), TabStatusStyle.failed)
        XCTAssertEqual(DockerStatusStyle.color(container("exited", "Exited (0) 2 minutes ago"), idle: .gray), .gray)
    }

    func testAnMCPServerAndATreeNodeSayTheirState() {
        XCTAssertEqual(MCPServersSection.kind(.connected), .good)
        XCTAssertEqual(MCPServersSection.word(.failed("x")), "Failed")
        XCTAssertEqual(MCPServersSection.kind(.idle), .idle)
        XCTAssertEqual(KubeTreeHealth.missing.dotKind, .failed)
        XCTAssertEqual(KubeTreeHealth.missing.word, "Missing")
        XCTAssertEqual(KubeTreeHealth.waiting.dotKind, .pending)
        XCTAssertEqual(KubeTreeHealth.dim.dotKind, .idle)
    }
}
