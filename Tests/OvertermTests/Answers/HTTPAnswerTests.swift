import XCTest

@testable import OvertermCore

/// What Overterm reads of a server's answer, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): a header by name, and the message an error shows.
final class HTTPAnswerTests: XCTestCase {
    func testAHeaderByItsName() {
        let headers = [("Content-Type", "application/json"), ("X-Docker-Version", "27.1"), ("content-type", "text/plain"), ("Empty", "")]
        let names = ["Content-Type", "content-type", "CONTENT-TYPE", "x-docker-version", "Empty", "Missing", ""]
        let response = HTTPResponse(status: 200, headers: headers, body: Data())
        SharedAnswers.check(
            "http", "header",
            names.map { name in
                SharedAnswers.Case(["headers": headers.map { [$0.0, $0.1] }, "name": name], response.header(name) ?? NSNull())
            })
    }

    func testAnErrorsMessage() {
        let cases: [(Int, String)] = [
            (404, #"{"message":"No such container: web"}"#),
            (500, #"{"kind":"Status","message":"pods \"web\" is forbidden","code":403}"#),
            (409, #"{"message":7}"#),
            (502, "upstream connect error"),
            (503, ""),
            (400, String(repeating: "x", count: 450)),
            (418, "[1,2]"),
            (500, "{\"message\":\"caf\u{E9}\"}"),
        ]
        SharedAnswers.check(
            "http", "error-message",
            cases.map { status, body in
                SharedAnswers.Case(["status": status, "body": body], HTTPResponse(status: status, headers: [], body: Data(body.utf8)).errorMessage)
            })
    }
}
