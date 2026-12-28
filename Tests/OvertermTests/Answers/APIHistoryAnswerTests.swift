import XCTest

@testable import OvertermAPI

/// A response's line in a request's history menu (`APIHistoryEntry.title`),
/// for the Rust side (`SharedAnswers`, docs/rust-answers.md). Its time is the
/// Mac's own way of saying one (`APIHistory.time`), so the answer has
/// `<time>` in its place: the Rust side is handed the time's text.
final class APIHistoryAnswerTests: XCTestCase {
    func testTheMenusLine() {
        let responses: [[String: Any]] = [
            ["status": 200, "duration": 12.0], ["status": 404, "duration": 0.5], ["status": 201, "duration": 1.5], ["status": 500, "duration": 2.5],
            ["status": 200, "duration": 999.4], ["status": 200, "duration": 999.5], ["status": 200, "duration": 1000.0],
            ["status": 200, "duration": 1234.567], ["status": 503, "duration": 61_005.0], ["status": 200, "duration": 12.0, "tests": [true, false, true]],
            ["status": 418, "duration": 3.0, "tests": [false]], ["status": 204, "duration": 7.0, "tests": [true]],
            ["error": "The request timed out."], ["error": "Could not connect to the server.", "tests": [true]], [:],
        ]
        SharedAnswers.check(
            "api", "history-title",
            responses.map { input in
                let tests = (input["tests"] as? [Bool] ?? []).enumerated().map { APITestResult(name: "test \($0.offset)", passed: $0.element) }
                var result = APIExecution.Result(error: input["error"] as? String, tests: tests)
                if let status = input["status"] as? Int {
                    result.response = APIResponse(status: status, headers: [], body: Data(), duration: input["duration"] as? Double ?? 0)
                }
                let entry = APIHistoryEntry(result, sent: Date(timeIntervalSince1970: 0))
                let time = APIHistory.time(entry.sent)
                XCTAssertTrue(entry.title.hasPrefix(time))
                return SharedAnswers.Case(input, "<time>" + entry.title.dropFirst(time.count))
            })
    }
}
