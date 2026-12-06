import Foundation
import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDocker

/// The Docker page's lists as issue-tracker#83 left them: a filter each
/// section, what an empty list says.
final class DockerPageUXTests: XCTestCase {
    // MARK: DOCK-U2

    @MainActor
    func testEachSectionKeepsItsOwnFilter() {
        let page = DockerPageModel(docker: DockerModel(endpoint: { nil }))
        page.filter = "status:running"
        page.section = .images
        XCTAssertEqual(page.filter, "", "the containers' words don't follow to Images")
        page.filter = "redis"
        page.section = .containers
        XCTAssertEqual(page.filter, "status:running", "kept where it was typed")
        page.section = .images
        XCTAssertEqual(page.filter, "redis")
        page.filter = ""
        XCTAssertNil(page.filters[.images], "an emptied filter is no filter")
        XCTAssertEqual(page.filters[.containers], "status:running")
    }

    @MainActor
    func testTheCommandBarsFilterGoesToTheSectionItNames() {
        let page = DockerPageModel(docker: DockerModel(endpoint: { nil }))
        page.openCommand()
        page.command?.text = "images redis"
        page.runCommand()
        XCTAssertEqual(page.section, .images)
        XCTAssertEqual(page.filters[.images], "redis")
        XCTAssertNil(page.filters[.containers])
    }

    func testAnEmptyListSaysWhy() {
        XCTAssertNil(DockerResourceLists.emptySentence(total: 3, shown: 1, filter: "x", none: "No images."))
        XCTAssertEqual(DockerResourceLists.emptySentence(total: 0, shown: 0, filter: "x", none: "No images."), "No images.")
        XCTAssertEqual(DockerResourceLists.emptySentence(total: 3, shown: 0, filter: "", none: "No images."), "No images.")
        XCTAssertEqual(DockerResourceLists.emptySentence(total: 3, shown: 0, filter: "web", none: "No images."), "Nothing matches “web”.")
    }

    func testBuildsAndModelsAreFiltered() {
        let builds = [
            DockerBuildRecord(
                ref: "default/default/abc", name: "shop-web", status: "Completed", createdAt: "", completedAt: nil, totalSteps: 1, cachedSteps: 0,
                completedSteps: 1),
            DockerBuildRecord(
                ref: "default/default/def", name: "api", status: "Error", createdAt: "", completedAt: nil, totalSteps: 1, cachedSteps: 0, completedSteps: 0),
        ]
        XCTAssertEqual(DockerResourceLists.builds(builds, filter: "").map(\.name), ["shop-web", "api"])
        XCTAssertEqual(DockerResourceLists.builds(builds, filter: "web").map(\.name), ["shop-web"])
        XCTAssertEqual(DockerResourceLists.builds(builds, filter: "-web").map(\.name), ["api"])
        let models = [RunnerModel(id: "sha256:1", tags: ["ai/smollm2:latest"], created: 1), RunnerModel(id: "sha256:2", tags: ["ai/llama3.2"], created: 1)]
        XCTAssertEqual(DockerResourceLists.models(models, filter: "llama").map(\.name), ["llama3.2"])
    }
}
