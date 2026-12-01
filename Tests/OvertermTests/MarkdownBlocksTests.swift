import XCTest

@testable import OvertermCore

final class MarkdownBlocksTests: XCTestCase {
    func testAPullRequestTemplatesBlocks() {
        let body = """
            <!-- Describe the change; delete this line. -->
            ## Summary

            Moves the **cache** to `redis`.
            Second line of it.

            - [x] tests
            - [ ] docs
              - nested note
            1. first
            2) second

            ```swift
            let x = 1
            ```

            > a quote
            > goes on

            ---
            | a | b |
            |---|---|
            | 1 | 2 |
            """
        XCTAssertEqual(
            MarkdownBlock.parse(body),
            [
                .heading(level: 2, text: "Summary"),
                .paragraph("Moves the **cache** to `redis`.\nSecond line of it."),
                .listItem(depth: 0, ordinal: nil, checked: true, text: "tests"),
                .listItem(depth: 0, ordinal: nil, checked: false, text: "docs"),
                .listItem(depth: 1, ordinal: nil, checked: nil, text: "nested note"),
                .listItem(depth: 0, ordinal: 1, checked: nil, text: "first"),
                .listItem(depth: 0, ordinal: 2, checked: nil, text: "second"),
                .code(language: "swift", text: "let x = 1"),
                .quote("a quote\ngoes on"),
                .rule,
                .table(["| a | b |", "| 1 | 2 |"]),
            ])
    }

    func testAnImageIsALinkNeverFetched() {
        XCTAssertEqual(
            MarkdownBlock.parse("Before ![screenshot](https://example.test/a.png) after"),
            [.paragraph("Before [🖼 screenshot](https://example.test/a.png) after")])
        XCTAssertEqual(MarkdownBlock.images("![](https://example.test/b.png)"), "[🖼 image](https://example.test/b.png)")
        XCTAssertEqual(MarkdownBlock.images("a ![broken"), "a ![broken", "not an image: left as written")
    }

    func testAnUnclosedFenceAndCommentRunToTheEnd() {
        XCTAssertEqual(MarkdownBlock.parse("```\ncode\nmore"), [.code(language: nil, text: "code\nmore")])
        XCTAssertEqual(MarkdownBlock.parse("text\n<!-- never closed\nhidden"), [.paragraph("text")])
    }

    func testWhatIsNotAHeadingOrAListStaysText() {
        XCTAssertEqual(MarkdownBlock.parse("#hashtag and -dash"), [.paragraph("#hashtag and -dash")])
        XCTAssertEqual(
            MarkdownBlock.parse("2024. was a year"), [.listItem(depth: 0, ordinal: 2024, checked: nil, text: "was a year")],
            "as CommonMark reads it: up to nine digits and a dot start a list")
    }
}
