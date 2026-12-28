import Foundation
import XCTest

@testable import OvertermCore

/// A workload's merged log as Overterm picks it, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): stern's include and exclude
/// (`KubeMergedLogFilter` — which pods, containers and lines it takes, and
/// what it says of one that isn't a regular expression) and the streams
/// followed under the cap (`KubeMergedLogPlan.plan`). Every name is made up.
final class KubernetesMergedLogAnswerTests: XCTestCase {
    private typealias Case = SharedAnswers.Case

    private typealias Filter = KubeMergedLogFilter

    private static func words(_ filter: Filter) -> [String: Any] {
        ["pods": filter.pods, "exclude-pods": filter.excludePods, "containers": filter.containers, "lines": filter.lines, "exclude-lines": filter.excludeLines]
    }

    // MARK: The filter

    private static let pods = ["web-7d9f-abcde", "web-canary-x1", "WEB-OLD", "api-0", "worker-2", "", "ünïcode-pod"]
    private static let containers = ["app", "worker", "istio-proxy", "App", "linkerd-init", ""]
    private static let lines: [(String, [(String, String)])] = [
        ("GET /healthz 200", []), ("ERROR: connection refused", []), ("request timeout after 30s", [("path", "/api")]), ("all good", [("level", "error")]),
        ("", [("msg", "")]), ("", []), ("Timeout", []), ("two  spaces", []), ("Ünïcode ERRÖR", []), ("ends with error", []), ("x", [("a", "1"), ("b", "two words")]),
    ]

    private static var filters: [Filter] {
        [
            Filter(), Filter(pods: "web-.*"), Filter(pods: "^web"), Filter(pods: "web", excludePods: "canary"), Filter(excludePods: "canary|old"), Filter(containers: "app|worker"),
            Filter(containers: "^app$"), Filter(lines: "error|timeout"), Filter(excludeLines: "healthz"), Filter(lines: "error", excludeLines: "refused"),
            Filter(pods: "web", excludePods: "canary", containers: "app", lines: "error|timeout", excludeLines: "healthz"), Filter(lines: "error$"), Filter(lines: "  "),
            Filter(lines: "^$"), Filter(lines: "level=error"), Filter(lines: "b=two words"), Filter(lines: "a=1 b"), Filter(pods: "ÜNÏCODE"), Filter(lines: "errör"),
            Filter(pods: "."), Filter(pods: "^$"), Filter(containers: "^$"), Filter(lines: "\\d+s"), Filter(lines: "[[:digit:]]+"), Filter(lines: "\\bgood\\b"),
            // What isn't a regular expression, to one or to both.
            Filter(pods: "("), Filter(excludePods: "[a-"), Filter(containers: "*"), Filter(lines: "a{2,1}"), Filter(excludeLines: "\\"), Filter(pods: "(", lines: "["),
            Filter(lines: "error", excludeLines: ")"), Filter(lines: "(?i)ERROR"), Filter(lines: "time(?=out)"), Filter(lines: "(a)\\1"), Filter(lines: "\\p{Lu}+"),
        ]
    }

    func testTheFilterPicksAsOvertermPicks() {
        let cases = Self.filters.map { filter -> Case in
            let input: [String: Any] = [
                "filter": Self.words(filter), "pods": Self.pods, "containers": Self.containers,
                "lines": Self.lines.map { ["message": $0.0, "fields": $0.1.map { [$0.0, $0.1] }] },
            ]
            var answer: [String: Any] = ["empty": filter.isEmpty, "count": filter.count, "problem": filter.problem ?? NSNull()]
            // One with a problem is never put to use: the page keeps the one before.
            if filter.problem == nil {
                let matcher = filter.lineMatcher()
                answer["pods"] = Self.pods.map { filter.picks(pod: $0) }
                answer["containers"] = Self.containers.map { filter.picks(container: $0) }
                answer["lines"] = Self.lines.map { matcher.keeps(LogLine(timestamp: nil, level: nil, message: $0.0, fields: $0.1)) }
            }
            return Case(input, answer)
        }
        SharedAnswers.check("kubernetes", "merged-log-filter", cases)
    }

    // MARK: The plan

    private typealias Pod = (name: String, containers: [String]?)

    private struct Plan {
        var pods: [Pod]
        var following: [(String, String)] = []
        var cap: Int
        var filter = Filter()
    }

    private static var plans: [Plan] {
        let three: [Pod] = [("web-c", ["app", "sidecar"]), ("web-a", ["app"]), ("web-b", ["app", "sidecar", "init-like"])]
        let unread: [Pod] = [("web-a", ["app"]), ("web-b", nil), ("web-c", nil), ("web-d", ["app", "sidecar"])]
        return [
            Plan(pods: [], cap: 5), Plan(pods: three, cap: 20), Plan(pods: three, cap: 3), Plan(pods: three, cap: 1), Plan(pods: three, cap: 0), Plan(pods: three, cap: -4),
            Plan(pods: three, following: [("web-c", "sidecar"), ("web-b", "init-like")], cap: 2),
            Plan(pods: three, following: [("web-c", "sidecar"), ("web-b", "init-like"), ("web-a", "app")], cap: 2),
            Plan(pods: three, following: [("web-z", "app"), ("web-a", "gone")], cap: 2), Plan(pods: three, following: [("web-c", "app")], cap: 20),
            Plan(pods: unread, cap: 20), Plan(pods: unread, cap: 3), Plan(pods: unread, cap: 2), Plan(pods: unread, cap: 1),
            Plan(pods: unread, following: [("web-d", "sidecar"), ("web-d", "app")], cap: 2), Plan(pods: [("web-a", []), ("web-b", nil)], cap: 1),
            Plan(pods: three, cap: 20, filter: Filter(pods: "web-[ab]")), Plan(pods: three, cap: 20, filter: Filter(excludePods: "b$")),
            Plan(pods: three, cap: 20, filter: Filter(containers: "^app$")), Plan(pods: unread, cap: 20, filter: Filter(containers: "side")),
            Plan(pods: three, following: [("web-c", "sidecar")], cap: 20, filter: Filter(containers: "^app$")),
            Plan(pods: three, cap: 20, filter: Filter(lines: "error")), Plan(pods: [("B", ["x"]), ("a", ["x"]), ("A", ["x"]), ("b-1", ["x"]), ("b", ["x"])], cap: 3),
            Plan(pods: [("web-a", ["sidecar", "app", "init"])], following: [("web-a", "init")], cap: 2),
        ]
    }

    func testTheStreamsFollowedAreOvertermsStreams() {
        let cases = Self.plans.map { item -> Case in
            let following = Set(item.following.map { KubeLogStreamKey(pod: $0.0, container: $0.1) })
            let plan = KubeMergedLogPlan.plan(pods: item.pods, following: following, cap: item.cap, filter: item.filter)
            let input: [String: Any] = [
                "pods": item.pods.map { ["name": $0.name, "containers": $0.containers.map { $0 as Any } ?? NSNull()] }, "following": item.following.map { [$0.0, $0.1] },
                "cap": item.cap, "filter": Self.words(item.filter),
            ]
            let answer: [String: Any] = ["streams": plan.streams.map { [$0.pod, $0.container] }, "fetch": plan.fetch, "total": plan.total, "capped": plan.capped]
            return Case(input, answer)
        }
        SharedAnswers.check("kubernetes", "merged-log-plan", cases)
    }
}
