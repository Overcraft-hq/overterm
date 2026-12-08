import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker

/// Ask Why on a failed build (DOCK-N4): the step, its output, the
/// Dockerfile's lines, the platform — a secret build arg's value never in it.
final class DockerBuildBriefTests: XCTestCase {
    private static let fixtures = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("Fixtures")

    private func failedProgress() throws -> DockerBuildProgress {
        let text = try String(contentsOf: Self.fixtures.appendingPathComponent("buildkit-rawjson-failed.jsonl"), encoding: .utf8)
        var progress = DockerBuildProgress()
        for line in text.split(separator: "\n") { progress.add(String(line)) }
        progress.end()
        return progress
    }

    private let record = DockerBuildRecord(
        ref: "default/default/abc123", name: "worker", status: "Error", createdAt: "2026-12-01T10:00:00Z", completedAt: nil, totalSteps: 7,
        cachedSteps: 0, completedSteps: 5)

    private func detail(source: String? = nil) -> DockerBuildDetail {
        DockerBuildDetail(
            context: "/Users/me/src/worker", dockerfile: "Dockerfile", buildArgs: [("NPM_TOKEN", "••••••")], repository: nil, revision: "deadbeef",
            error: "process did not complete successfully: exit code: 2", status: "failed", errorStep: nil, errorSource: source,
            secrets: ["npm-secret"], platforms: ["linux/arm64"])
    }

    func testNothingUntilTheBuildArgsAreKnown() throws {
        XCTAssertNil(DockerBuildBrief.brief(record, progress: try failedProgress(), detail: nil))
    }

    func testABuildThatDidNotFailHasNone() {
        var built = record
        built.status = "Completed"
        var detail = detail()
        detail.status = "completed"
        XCTAssertNil(DockerBuildBrief.brief(built, progress: DockerBuildProgress(), detail: detail))
    }

    func testTheBriefSaysTheStepItsOutputAndThePlatformSecretsOut() throws {
        let brief = try XCTUnwrap(DockerBuildBrief.brief(record, progress: try failedProgress(), detail: detail()))
        XCTAssertTrue(brief.text.contains("Failed step: #7"), brief.text)
        XCTAssertTrue(brief.text.contains("Platform: linux/arm64"), brief.text)
        XCTAssertTrue(brief.text.contains("NPM_TOKEN=••••••"), brief.text)
        XCTAssertEqual(brief.folder, "/Users/me/src/worker")
        let output = try XCTUnwrap(brief.parts.first { $0.title.contains("output") })
        XCTAssertTrue(output.text.contains("fatal error: 'missing.h' file not found"), output.text)
        for said in [brief.text, brief.subject ?? ""] + brief.parts.map(\.text) {
            XCTAssertFalse(said.contains("npm-secret"), said)
        }
    }

    func testBuildKitsOwnExcerptIsPreferred() throws {
        let brief = try XCTUnwrap(
            DockerBuildBrief.brief(
                record, progress: try failedProgress(), detail: detail(source: ">>> RUN echo npm-secret > .npmrc && make"),
                dockerfile: "FROM alpine\nRUN true\n"))
        let lines = try XCTUnwrap(brief.parts.first { $0.title == "Dockerfile lines" })
        XCTAssertTrue(lines.text.contains(">>> RUN echo •••••• > .npmrc"), lines.text)
    }

    func testTheDockerfileReadAroundTheInstruction() {
        XCTAssertEqual(DockerBuildBrief.instruction(of: "[worker 2/3] RUN make"), "RUN make")
        XCTAssertEqual(DockerBuildBrief.instruction(of: "RUN make"), "RUN make")
        XCTAssertNil(DockerBuildBrief.instruction(of: "[internal] load build context"))
        let file = "FROM alpine\nWORKDIR /app\nrun  apk add \\\n  make\nCOPY . .\n"
        let excerpt = DockerBuildBrief.excerpt(file, instruction: "RUN apk add make")
        XCTAssertEqual(
            excerpt,
            ["    1 | FROM alpine", "    2 | WORKDIR /app", ">>> 3 | run  apk add \\", ">>> 4 |   make", "    5 | COPY . .", "    6 | "].joined(separator: "\n"))
        XCTAssertNil(DockerBuildBrief.excerpt(file, instruction: "RUN go build"))
    }

    func testPlatformsAreRead() {
        let json = #"{"Status":"failed","Platform":["linux/amd64","linux/arm64"]}"#
        XCTAssertEqual(DockerBuildDetail.parse(json)?.platforms, ["linux/amd64", "linux/arm64"])
    }
}
