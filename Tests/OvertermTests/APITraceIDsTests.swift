import XCTest

@testable import Overterm
@testable import OvertermAPI
@testable import OvertermCore

/// API-N7: the trace or request id a response carries, read for its chip.
final class APITraceIDsTests: XCTestCase {
    private func find(_ pairs: [(String, String)]) -> [APITraceIDs.Found] {
        APITraceIDs.find(pairs.map { APIResponse.Header(name: $0.0, value: $0.1) })
    }

    func testW3CsTraceparent() {
        let found = find([("traceparent", "00-4BF92F3577B34DA6A3CE929D0E0E4736-00f067aa0ba902b7-01")])
        XCTAssertEqual(found.first?.traceID, "4bf92f3577b34da6a3ce929d0e0e4736")
        XCTAssertTrue(find([("traceparent", "00-00000000000000000000000000000000-00f067aa0ba902b7-01")]).isEmpty, "an all-zero id is none")
        XCTAssertTrue(find([("traceparent", "garbage")]).isEmpty)
    }

    func testXRaysRootIsTempos32Digits() {
        let found = find([("X-Amzn-Trace-Id", "Root=1-5759e988-bd862e3fe1be46a994272793;Parent=53995c3f42cd8ad8;Sampled=1")])
        XCTAssertEqual(found.first?.header, "X-Amzn-Trace-Id")
        XCTAssertEqual(found.first?.id, "1-5759e988-bd862e3fe1be46a994272793")
        XCTAssertEqual(found.first?.traceID, "5759e988bd862e3fe1be46a994272793")
    }

    func testB3AndJaeger() {
        XCTAssertEqual(find([("X-B3-TraceId", "463ac35c9f6413ad")]).first?.traceID, "463ac35c9f6413ad")
        XCTAssertEqual(find([("b3", "80f198ee56343ba864fe8b2a57d3eff7-e457b5a2e4d86bd1-1")]).first?.traceID, "80f198ee56343ba864fe8b2a57d3eff7")
        XCTAssertEqual(find([("uber-trace-id", "abc123:1:0:1")]).first?.traceID, "0000000000abc123", "padded to 16")
    }

    func testARequestIdIsSearchedNotATrace() {
        let found = find([("X-Request-Id", "req_8f2a-77"), ("traceparent", "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01")])
        XCTAssertEqual(found.map(\.id), ["4bf92f3577b34da6a3ce929d0e0e4736", "req_8f2a-77"], "traces first")
        XCTAssertNil(found.last?.traceID)
        XCTAssertTrue(find([("X-Request-Id", "has spaces in it")]).isEmpty)
        XCTAssertTrue(find([("Content-Type", "application/json")]).isEmpty)
    }

    func testLokisQueryQuotesTheID() {
        XCTAssertEqual(APITraceIDs.lokiQuery("ab\"c"), #"{job=~".+"} |= "ab\"c""#)
        XCTAssertEqual(APITraceIDs.short("4bf92f3577b34da6"), "4bf92f35…")
        XCTAssertEqual(APITraceIDs.short("req-1"), "req-1")
    }
}
