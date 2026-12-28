import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker

/// Check for Updates' local side, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): each tag's repo digests in its own repository
/// (`DockerImageUpdates.localDigests`), the tags whose digests prove
/// nothing (`unprovenTags`), which image each tag names (`taggedImages`),
/// and the header's words (`headline`). Every input is made up.
final class DockerUpdatesAnswerTests: XCTestCase {
    private static func digest(_ character: Character) -> String { "sha256:" + String(repeating: character, count: 64) }

    private static func sets(_ map: [String: Set<String>]) -> [String: Any] { map.mapValues { Array($0).sorted() } }

    func testLocalSide() {
        let a = Self.digest("a")
        let lists: [String] = [
            #"[{"Id":"sha256:1","RepoTags":["nginx:1.27","my/nginx:custom"],"RepoDigests":["nginx@\#(a)"],"Created":1,"Size":1},{"Id":"sha256:2","RepoTags":["ghcr.io/x/y:1"],"RepoDigests":["ghcr.io/x/y@\#(Self.digest("b"))"],"Created":1,"Size":1},{"Id":"sha256:3","RepoTags":["<none>:<none>"],"RepoDigests":["nginx@\#(Self.digest("c"))"],"Created":1,"Size":1}]"#,
            #"[{"Id":"\#(Self.digest("d"))","RepoTags":["shop-api:dev"],"RepoDigests":["shop-api@\#(Self.digest("d"))"],"Created":1,"Size":1},{"Id":"sha256:9","RepoTags":["redis:7","redis:latest"],"RepoDigests":["redis@\#(a)","docker.io/library/redis@\#(Self.digest("e"))","bad"],"Created":1,"Size":1}]"#,
            #"[{"Id":"sha256:5","RepoTags":null,"Created":1,"Size":1},{"Id":"sha256:6","RepoTags":["UPPER:1","localhost:5000/app","app@\#(a)"],"RepoDigests":["localhost:5000/app@\#(Self.digest("f"))"],"Created":1,"Size":1},{"Id":"sha256:7","RepoTags":["localhost:5000/app:latest"],"Created":2,"Size":1}]"#,
            "[]",
        ]
        SharedAnswers.check(
            "docker", "update-local",
            lists.map { text in
                let images = try! JSONDecoder().decode([ImageSummary].self, from: Data(text.utf8))
                return SharedAnswers.Case(
                    try! JSONSerialization.jsonObject(with: Data(text.utf8)),
                    [
                        "local": Self.sets(DockerImageUpdates.localDigests(images)),
                        "unproven": Array(DockerImageUpdates.unprovenTags(images, containerd: false)).sorted(),
                        "unprovenContainerd": Array(DockerImageUpdates.unprovenTags(images, containerd: true)).sorted(),
                        "tagged": DockerImageUpdates.taggedImages(images),
                    ])
            })
    }

    func testHeadline() {
        let counts: [(Int, Int, Int, Int)] = [(0, 0, 0, 0), (1, 0, 0, 0), (3, 0, 0, 0), (0, 0, 2, 0), (0, 0, 0, 28), (1, 1, 1, 2), (1234, 0, 1, 0), (0, 2, 0, 0)]
        SharedAnswers.check(
            "docker", "update-headline",
            counts.map {
                SharedAnswers.Case(
                    ["available": $0.0, "differs": $0.1, "failed": $0.2, "unchecked": $0.3],
                    DockerImageUpdates.headline(DockerImageUpdateCounts(available: $0.0, differs: $0.1, failed: $0.2, unchecked: $0.3)))
            })
    }
}
