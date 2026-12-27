import XCTest

/// The shared answers' own rules (`SharedAnswers`): the file's form, a stale file
/// said with its first changed line, nothing of this Mac written.
final class SharedAnswersTests: XCTestCase {
    func testACaseIsALineWithItsKeysSorted() throws {
        let text = try SharedAnswers.lines([
            SharedAnswers.Case(["line": "ls -la", "b": 1], ["words": ["ls", "-la"], "none": NSNull()]),
            SharedAnswers.Case("a/b", true),
        ])
        XCTAssertEqual(
            text,
            """
            {"answer":{"none":null,"words":["ls","-la"]},"input":{"b":1,"line":"ls -la"}}
            {"answer":true,"input":"a/b"}

            """)
    }

    func testAnInputIsAskedOnce() {
        XCTAssertThrowsError(try SharedAnswers.lines([SharedAnswers.Case("x", 1), SharedAnswers.Case("x", 2)]))
    }

    func testOnlyJSONIsWritten() {
        XCTAssertThrowsError(try SharedAnswers.lines([SharedAnswers.Case(Date(), 1)]))
    }

    func testAChangedAnswerIsSaidByItsLine() {
        let written = "{\"answer\":1,\"input\":\"a\"}\n{\"answer\":2,\"input\":\"b\"}\n"
        XCTAssertNil(SharedAnswers.compare(written: written, now: written))
        XCTAssertEqual(SharedAnswers.compare(written: nil, now: written), "not written yet")
        let changed = written.replacingOccurrences(of: "2", with: "3")
        XCTAssertEqual(
            SharedAnswers.compare(written: written, now: changed),
            "line 2 was {\"answer\":2,\"input\":\"b\"}, now {\"answer\":3,\"input\":\"b\"}")
        XCTAssertEqual(
            SharedAnswers.compare(written: written, now: "{\"answer\":1,\"input\":\"a\"}\n"),
            "line 2 was {\"answer\":2,\"input\":\"b\"}, now ")
    }

    func testNothingOfThisMacIsWritten() {
        XCTAssertNil(SharedAnswers.personal(in: "{\"input\":\"/Users/alice/acme\"}"))
        XCTAssertNotNil(SharedAnswers.personal(in: "{\"input\":\"\(NSHomeDirectory())/x\"}"))
    }

    func testNamesAreLowercaseWords() {
        XCTAssertTrue(SharedAnswers.isName("shell-line"))
        XCTAssertFalse(SharedAnswers.isName("Shell"))
        XCTAssertFalse(SharedAnswers.isName("../x"))
        XCTAssertFalse(SharedAnswers.isName(""))
    }
}
