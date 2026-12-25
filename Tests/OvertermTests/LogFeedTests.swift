import AppKit
import Combine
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

/// A log left open for hours on a busy pod: what it keeps is bounded, and
/// so is what each piece costs.
@MainActor
final class LogFeedTests: XCTestCase {
    private func line(_ number: Int, _ message: String? = nil, source: String? = nil) -> LogLine {
        LogLine(timestamp: "2026-12-25T10:00:00.\(String(format: "%09d", number))Z", level: nil, message: message ?? "line \(number)", source: source)
    }

    func testAFullFeedSaysNothingIsAnotherText() {
        let feed = LogFeed()
        feed.append((0..<LogFeed.keep).map { line($0) })
        let revision = feed.revision
        feed.append((0..<30).map { line(LogFeed.keep + $0) })
        XCTAssertEqual(feed.lines.count, LogFeed.keep)
        XCTAssertEqual(feed.revision, revision, "the oldest gone: no reason to draw the rest again")
        XCTAssertEqual(feed.ids.first, 30)
        XCTAssertEqual(feed.ids.count, feed.lines.count)
    }

    func testWhatIsKeptIsBoundedInBytesToo() {
        let feed = LogFeed()
        let body = String(repeating: "b", count: 100_000)
        for number in 0..<400 { feed.append([line(number, body)]) }
        XCTAssertLessThanOrEqual(feed.lines.reduce(0) { $0 + $1.bytes }, LogFeed.keepBytes)
        XCTAssertGreaterThan(feed.lines.count, 100)
        XCTAssertEqual(feed.lines.last?.timestamp, line(399).timestamp)
        feed.append([line(400, String(repeating: "c", count: LogFeed.keepBytes + 1))])
        XCTAssertEqual(feed.lines.count, 1, "one line past it alone: kept")
        feed.clear()
        feed.append([line(401)])
        XCTAssertEqual(feed.lines.count, 1)
    }

    func testAnIntakeNobodyTakesFromIsBounded() {
        let intake = LogIntake()
        for start in stride(from: 0, to: 60_000, by: 100) { intake.put((start..<(start + 100)).map { line($0) }) }
        let taken = intake.take()
        XCTAssertLessThanOrEqual(taken.count, 2 * LogFeed.keep)
        XCTAssertGreaterThanOrEqual(taken.count, LogFeed.keep, "all the feed would show")
        XCTAssertEqual(taken.last?.message, "line 59999")
        XCTAssertTrue(intake.take().isEmpty)
        for number in 0..<100 { intake.put([line(number, String(repeating: "b", count: 1 << 20))]) }
        XCTAssertLessThanOrEqual(intake.take().reduce(0) { $0 + $1.bytes }, 2 * LogFeed.keepBytes)
    }

    /// Pieces that come close together go in together, in order.
    func testPiecesGoInTogether() async {
        let feed = LogFeed()
        var said = 0
        let watch = feed.$lines.dropFirst().sink { _ in said += 1 }
        defer { watch.cancel() }
        for number in 0..<200 { feed.take([line(number)], merging: false) }
        XCTAssertEqual(feed.lines.count, 1, "the first at once")
        for _ in 0..<200 where feed.lines.count < 200 { try? await Task.sleep(for: .milliseconds(10)) }
        XCTAssertEqual(feed.lines.map(\.message), (0..<200).map { "line \($0)" })
        XCTAssertEqual(said, 2)
    }

    func testPiecesOfSeveralStreamsGoInByTime() {
        let feed = LogFeed()
        feed.take([line(5, source: "a")], merging: true)
        feed.take([line(8, source: "a"), line(9, source: "a")], merging: true)
        feed.take([line(3, source: "b"), line(7, source: "b")], merging: true)
        feed.flush()
        XCTAssertEqual(feed.lines.map(\.message), [3, 5, 7, 8, 9].map { "line \($0)" })
        feed.take([line(10, source: "a")], merging: true)
        feed.clear()
        feed.flush()
        XCTAssertTrue(feed.lines.isEmpty, "cleared: nor what was on its way")
    }

    func testAFilterLooksAtEachLineOnce() {
        let feed = LogFeed()
        let picked = LogPicked()
        var filter = LogFilter(text: "9")
        for start in stride(from: 0, to: 12_000, by: 700) {
            feed.append((start..<(start + 700)).map { line($0) })
            let (lines, ids) = picked.lines(of: feed, filter, filter.matcher())
            XCTAssertEqual(lines, feed.lines.filter(filter.matches))
            XCTAssertEqual(ids.count, lines.count)
        }
        filter.text = "77"
        XCTAssertEqual(picked.lines(of: feed, filter, filter.matcher()).0, feed.lines.filter(filter.matches), "another filter")
    }

    func testALinesTimeIsReadAsAFormatterReadsIt() {
        let formatter = DateFormatter()
        formatter.dateFormat = "HH:mm:ss.SSS"
        let reader = ISO8601DateFormatter()
        for stamp in ["2026-10-27T10:00:07.120Z", "2026-10-27T23:59:59.000Z", "2026-03-29T01:00:00.500Z", "2026-07-01T04:30:12.250+05:30"] {
            reader.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
            let date = reader.date(from: stamp)!
            XCTAssertEqual(LogStyle.time(stamp), formatter.string(from: date), stamp)
        }
        XCTAssertEqual(LogStyle.time("2026-10-27T10:00:07.123456789Z").suffix(7), ":07.123".suffix(7))
        XCTAssertEqual(LogStyle.time("2026-10-27T10:00:07.12Z").suffix(7), ":07.120")
        XCTAssertEqual(LogStyle.time("2026-10-27T10:00:07Z").suffix(7), ":07.000")
        XCTAssertEqual(LogStyle.time("Timeout"), "Timeout")
        XCTAssertEqual(LogStyle.time("2026-10-27T10:00:07"), "2026-10-27T10:00:07", "no zone: as written")
    }

    func testAHugeLineIsDrawnInPart() {
        let long = line(1, String(repeating: "é", count: LogStyle.drawnLimit + 25))
        let drawn = LogStyle.line(long, text: .white, dim: .gray, timestamps: false).string
        XCTAssertTrue(drawn.hasSuffix("é… (25 more characters)"))
        XCTAssertTrue(long.plain.hasSuffix("ééé"), "all of it for Save As")
    }
}
