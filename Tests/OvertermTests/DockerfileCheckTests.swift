import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker

/// A Dockerfile's bar (DOCK-N5): which files, BuildKit's check read, the
/// FROM lines and what is known of their images.
final class DockerfileCheckTests: XCTestCase {
    func testWhichFilesAreDockerfiles() {
        for name in ["Dockerfile", "Containerfile", "web.Dockerfile", "Dockerfile.dev", "dockerfile"] {
            XCTAssertTrue(DockerfileCheck.isDockerfile(URL(fileURLWithPath: "/w/" + name)), name)
        }
        for name in ["Dockerfile-notes.md", "compose.yaml", "Makefile"] {
            XCTAssertFalse(DockerfileCheck.isDockerfile(URL(fileURLWithPath: "/w/" + name)), name)
        }
    }

    func testTheChecksJSONRead() throws {
        let output = """
            Check complete, 1 warning has been found!
            {
              "warnings": [
                {
                  "ruleName": "FromAsCasing",
                  "description": "The 'as' keyword should match the case of the 'from' keyword",
                  "url": "https://docs.docker.com/go/dockerfile/rule/from-as-casing/",
                  "detail": "'as' and 'FROM' keywords' casing do not match",
                  "location": { "sourceIndex": 0, "ranges": [ { "start": { "line": 2 }, "end": { "line": 2 } } ] }
                }
              ]
            }
            """
        let result = try XCTUnwrap(DockerfileCheck.parse(output))
        XCTAssertNil(result.error)
        XCTAssertEqual(result.findings.count, 1)
        XCTAssertEqual(result.findings.first?.line, 2)
        XCTAssertEqual(result.findings.first?.message, "FromAsCasing: 'as' and 'FROM' keywords' casing do not match")
        XCTAssertEqual(DockerfileCheck.parse("{}")?.findings, [])
        XCTAssertNil(DockerfileCheck.parse("unknown flag: --call"))

        let marks = DockerfileCheck.diagnostics(result.findings, in: "FROM a\nFROM b as c\nRUN x\n" as NSString)
        XCTAssertEqual(marks.first?.range, NSRange(location: 7, length: 11))
        XCTAssertEqual(marks.first?.severity, .warning)
    }

    func testTheCommands() {
        let file = URL(fileURLWithPath: "/w/shop/api/Dockerfile")
        XCTAssertEqual(DockerfileCheck.checkArguments(file: file), ["buildx", "build", "--call=check,format=json", "-f", file.path, "/w/shop/api"])
        XCTAssertEqual(DockerfileCheck.buildCommand(file: file, endpoint: nil), "docker build -f /w/shop/api/Dockerfile /w/shop/api")
    }

    func testBaseImagesAndWhatIsKnownOfThem() {
        let text = "ARG V=20\nFROM --platform=$BUILDPLATFORM node:20-alpine AS deps\nFROM deps AS build\nFROM scratch\nfrom postgres\n"
        let bases = DockerfileCheck.baseImages(text)
        XCTAssertEqual(bases.map(\.reference), ["node:20-alpine", "postgres"])
        XCTAssertEqual(bases.first?.stage, "deps")
        XCTAssertEqual(bases.first?.line, 2)

        let now = Date(timeIntervalSince1970: 1_800_000_000)
        let image = ImageSummary(Id: "sha256:x", RepoTags: ["postgres:latest"], RepoDigests: nil, Created: 1_800_000_000 - 3 * 86_400, Size: 400_000_000)
        XCTAssertTrue(DockerfileCheck.known("postgres", images: [image], now: now).hasSuffix("3 days old"))
        XCTAssertEqual(DockerfileCheck.known("node:20-alpine", images: [image], now: now), "not pulled here")
    }

    /// Check runs on the engine: refused on a read-only one, asked on production.
    func testCheckOnAReadOnlyOrProductionEngine() {
        XCTAssertEqual(DockerfileCheck.checkStep(nil), .run)
        XCTAssertEqual(DockerfileCheck.checkStep(DockerWriteGate.none), .run)
        XCTAssertEqual(DockerfileCheck.checkStep(.plain), .ask)
        XCTAssertEqual(DockerfileCheck.checkStep(.refused("read-only")), .refuse("read-only"))
        let production = DockerEngineGuard(engineClass: .production, name: "prod-1", scope: "prod-1")
        XCTAssertEqual(DockerfileCheck.checkStep(production.gate(.change)), .ask)
        let readOnly = DockerEngineGuard(engineClass: .local, writable: false, name: "desktop", scope: "desktop")
        XCTAssertEqual(DockerfileCheck.checkStep(readOnly.gate(.change)), .refuse(readOnly.readOnlyReason!))
    }

    func testFindingsDroppedForAnEditedBuffer() {
        XCTAssertTrue(DockerfileCheck.applies(checked: 4, now: 4))
        XCTAssertFalse(DockerfileCheck.applies(checked: 4, now: 5))
    }
}
