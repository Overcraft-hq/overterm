import AppKit
import XCTest

@testable import Overterm
@testable import OvertermKubernetes

/// What VoiceOver is told, said in one place (A11Y-G4): recorded by a fake
/// in place of `NSAccessibility.post`.
@MainActor
final class AnnouncerTests: XCTestCase {
    private var now = Date(timeIntervalSince1970: 1_000_000)
    private var posted: [(String, Announcer.Priority)] = []

    private func announcer(voiceOver: Bool = true, records: Bool = false) -> Announcer {
        Announcer(records: records, voiceOver: { voiceOver }, clock: { [unowned self] in self.now }, post: { [unowned self] in self.posted.append(($0, $1)) })
    }

    func testItPostsOnlyWhileVoiceOverRuns() {
        announcer(voiceOver: false).announce("api needs you")
        XCTAssertTrue(posted.isEmpty)
        announcer().announce("api needs you", priority: .high)
        XCTAssertEqual(posted.map(\.0), ["api needs you"])
        XCTAssertEqual(posted.map(\.1), [.high])
    }

    func testRecordingPostsNothingAndKeepsWhatItWouldHaveSaid() {
        let said = announcer(records: true)
        said.announce("api failed")
        XCTAssertTrue(posted.isEmpty)
        XCTAssertEqual(said.recorded.map(\.text), ["api failed"])
        said.reset()
        XCTAssertTrue(said.recorded.isEmpty)
    }

    func testTheSharedOneIsSilentInTests() {
        XCTAssertTrue(Announcer.shared.records)
    }

    func testTheSameWordsAreNotSaidTwiceInARow() {
        let said = announcer(records: true)
        said.announce("api needs you", priority: .high)
        now += 3
        said.announce("api needs you", priority: .high)
        XCTAssertEqual(said.recorded.count, 1)
        XCTAssertEqual(said.dropped, 1)
        now += Announcer.repeatWindow
        said.announce("api needs you", priority: .high)
        XCTAssertEqual(said.recorded.count, 2)
    }

    func testABurstIsHeldBackButATabThatNeedsYouIsNot() {
        let said = announcer(records: true)
        for n in 0..<5 { said.announce("write \(n) done") }
        XCTAssertEqual(said.recorded.map(\.text), ["write 0 done", "write 1 done", "write 2 done"])
        said.announce("web needs you", priority: .high)
        XCTAssertEqual(said.recorded.last?.text, "web needs you")
        now += Announcer.burstWindow
        said.announce("write 9 done")
        XCTAssertEqual(said.recorded.last?.text, "write 9 done")
    }

    func testWhatIsSaidIsOneShortMaskedLine() {
        XCTAssertEqual(Announcer.spoken("  one\n\ttwo\u{1b}[0m  "), "one two [0m")
        XCTAssertEqual(Announcer.spoken("failed at postgres://app:hunter2@db/x"), "failed at postgres://app:••••••@db/x")
        let long = Announcer.spoken(String(repeating: "a", count: 500))
        XCTAssertEqual(long.count, Announcer.longest)
        XCTAssertTrue(long.hasSuffix("…"))
    }

    func testATabIsNamedWithoutItsSecrets() {
        XCTAssertEqual(Announcer.tabName(custom: "api", shellTitle: "mysql --password=hunter2"), "api")
        let named = Announcer.tabName(custom: nil, shellTitle: "mysql --password=hunter2")
        XCTAssertFalse(named.contains("hunter2"), named)
        XCTAssertFalse(Announcer.tabName(custom: nil, shellTitle: "psql postgres://u:pw1234@h/db").contains("pw1234"))
        XCTAssertEqual(Announcer.tabName(custom: nil, shellTitle: ""), "A tab")
    }

    func testOnlyNeedsYouAndFailedAreSaid() {
        XCTAssertEqual(Announcer.markText(tab: "api", agent: "Claude Code", mark: .waiting)?.0, "api: Claude Code needs you")
        XCTAssertEqual(Announcer.markText(tab: "api", agent: nil, mark: .waiting)?.1, .high)
        XCTAssertEqual(Announcer.markText(tab: "api", agent: nil, mark: .failed)?.0, "api failed")
        XCTAssertNil(Announcer.markText(tab: "api", agent: nil, mark: .done))
        XCTAssertNil(Announcer.markText(tab: "api", agent: nil, mark: .none))
    }

    func testAWritesEndIsSaidButNotItsProgress() {
        XCTAssertNil(KubeWriteStatus.working("Scaling…").announcement)
        XCTAssertEqual(KubeWriteStatus.done("Scaled").announcement?.1, .medium)
        XCTAssertEqual(KubeWriteStatus.failed("Forbidden").announcement?.0, "Forbidden")
        XCTAssertEqual(KubeWriteStatus.failed("Forbidden").announcement?.1, .high)
    }
}
