import XCTest

@testable import Overterm
@testable import OvertermCore

/// A busy log's Errors strip and pins (DOCK-N7).
final class LogErrorsTests: XCTestCase {
    private func line(_ message: String, _ level: LogLine.Level? = .info, source: String? = nil, second: Int = 0) -> LogLine {
        LogLine(timestamp: String(format: "2026-12-01T10:42:%02d.123Z", second), level: level, message: message, source: source)
    }

    func testTheNewestErrorsFirst() {
        var lines = (0..<30).map { line("ok \($0)", second: $0 % 60) }
        lines[3] = line("boom 1", .error, source: "api", second: 3)
        lines[20] = line("boom 2", .fatal, source: "db", second: 20)
        lines[25] = line("warned", .warning)
        let errors = LogErrors.recent(lines)
        XCTAssertEqual(errors.map(\.line.message), ["boom 2", "boom 1"])
        XCTAssertEqual(errors.first?.label, "db · 10:42:20")
        XCTAssertEqual(LogErrors.recent(lines, limit: 1).count, 1)
        XCTAssertEqual(LogErrors.timeOfDay("2026-12-01T10:42:20Z"), "10:42:20")
        XCTAssertNil(LogErrors.timeOfDay("yesterday"))
    }

    func testAPinKeepsTheLinesAroundItsOwnSource() throws {
        var lines: [LogLine] = []
        for index in 0..<12 {
            lines.append(line("api \(index)", source: "api", second: index))
            lines.append(line("web \(index)", source: "web", second: index))
        }
        lines[12] = line("api failed", .error, source: "api", second: 6)
        let entry = try XCTUnwrap(LogErrors.recent(lines).first)
        let pin = try XCTUnwrap(LogErrors.pin(entry, in: lines, around: 2))
        XCTAssertEqual(pin.lines.count, 5)
        XCTAssertEqual(pin.marked, 2)
        XCTAssertTrue(pin.lines[2].contains("api failed"))
        XCTAssertFalse(pin.lines.contains { $0.contains("web") })

        // The feed moved on: found again by its line; gone, no pin.
        XCTAssertNotNil(LogErrors.pin(entry, in: Array(lines.dropFirst(4)), around: 2))
        XCTAssertNil(LogErrors.pin(entry, in: Array(lines.suffix(4)), around: 2))
    }

    func testPickedLinesPinnedAndTheOldestDropped() throws {
        XCTAssertNil(LogErrors.pin(text: "  \n"))
        var pins: [LogErrors.Pin] = []
        for number in 0..<5 { pins = LogErrors.adding(try XCTUnwrap(LogErrors.pin(text: "line \(number)")), to: pins) }
        XCTAssertEqual(pins.count, LogErrors.maxPins)
        XCTAssertEqual(pins.last?.lines, ["line 4"])
        XCTAssertEqual(pins.first?.lines, ["line 2"])
    }
}
