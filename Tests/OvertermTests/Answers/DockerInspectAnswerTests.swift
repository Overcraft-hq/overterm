import Foundation
import XCTest

@testable import OvertermCore
@testable import OvertermDocker

/// A container's Inspect, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): its text with the env's secrets taken out
/// (`ContainerSession.redacted(inspect:)`), and folded and searched
/// (`DockerInspectOutline`). Every input is made up.
final class DockerInspectAnswerTests: XCTestCase {
    static let texts: [String] = [
        "{\n  \"Config\" : {\n    \"Env\" : [\n      \"A=1\"\n    ],\n    \"Image\" : \"nginx\"\n  },\n  \"Id\" : \"abc\",\n  \"Mounts\" : [\n\n  ],\n  \"State\" : {\n    \"Health\" : {\n      \"Status\" : \"healthy\"\n    },\n    \"Running\" : true\n  }\n}",
        "[\n  {\n    \"Name\" : \"Web\"\n  },\n  {\n    \"Name\" : \"db\"\n  }\n]",
        "",
        "{",
        "  }\n{\n\t\"a\" : [\n\t]\n}",
    ]

    func testOutline() {
        var cases: [SharedAnswers.Case] = []
        for text in Self.texts {
            let outline = DockerInspectOutline(text)
            for (folded, query) in [([Int](), ""), ([1], ""), ([1, 11], "health"), ([0], "WEB"), ([2], "nginx"), ([5], "x")] {
                let shown = outline.visible(folded: Set(folded), query: query)
                cases.append(
                    SharedAnswers.Case(
                        ["text": text, "folded": folded, "query": query],
                        [
                            "visible": shown.map { ["source": $0.source, "text": $0.text, "hidden": $0.hidden.map { $0 as Any } ?? NSNull()] as [String: Any] },
                            "matches": outline.matches(query),
                            "opened": outline.opened(by: outline.matches(query)).sorted(),
                        ] as [String: Any]))
            }
            cases.append(
                SharedAnswers.Case(
                    ["text": text, "depths": true],
                    [
                        "blocks": outline.blocks.sorted { $0.key < $1.key }.map { [$0.key, $0.value] },
                        "depths": outline.depths.sorted { $0.key < $1.key }.map { [$0.key, $0.value] },
                        "one": outline.folds(deeperThan: 1).sorted(), "two": outline.folds(deeperThan: 2).sorted(), "none": outline.folds(deeperThan: nil).sorted(),
                    ] as [String: Any]))
        }
        SharedAnswers.check("docker", "inspect-outline", cases)
    }

    func testRedacted() {
        let texts = [
            #"{"Config":{"Env":["POSTGRES_PASSWORD=hunter22","PATH=/usr/bin","API_TOKEN=a\"b\\c1234","SHORT_KEY=abc"],"Cmd":["--password","hunter22"]},"Note":"api_token a\"b\\c1234 postgres://u:pw1@db/x"}"#,
            #"{"Config":{"Env":null},"Url":"redis://:secret@cache:6379"}"#,
            #"{"Config":{"Env":["DB_URL=postgres://app:s3cret@db/app","SESSION_SECRET=xyzw"]},"Labels":{"x":"xyzwv"}}"#,
            "not json postgres://a:b@c",
            #"{"Config":{"Env":["EMPTY_PASSWORD=","NOEQUALS"]}}"#,
        ]
        SharedAnswers.check("docker", "inspect-redacted", texts.map { SharedAnswers.Case(["text": $0], ContainerSession.redacted(inspect: $0)) })
    }
}
