import XCTest

@testable import Overterm
@testable import OvertermAPI
@testable import OvertermCore

/// API-N9: what a review changes of the API — its requests and the files
/// of its routes — and the comment its run is posted as.
final class APIReviewTests: XCTestCase {
    private func file(_ path: String, _ kind: ChangedFile.Kind = .modified) -> ChangedFile {
        ChangedFile(path: path, originalPath: nil, kind: kind, isStaged: false, hasUnstaged: false)
    }

    func testOnlyRequestsAreListed() {
        let files = [
            file("bruno/Users/List.bru"), file("bruno/Users/Create.bru", .added), file("bruno/Old.bru", .deleted), file("bruno/folder.bru"),
            file("bruno/collection.bru"), file("bruno/environments/Local.bru"), file("README.md"),
        ]
        let requests = APIReview.requests(files)
        XCTAssertEqual(requests.map(\.path), ["bruno/Users/List.bru", "bruno/Users/Create.bru", "bruno/Old.bru"])
        XCTAssertEqual(requests.map(\.said), ["changed", "added", "removed"])
    }

    func testRoutesAreFoundByTheirPlaceNotRead() {
        let files = [
            file("src/routes/users.ts"), file("app/controllers/orders_controller.rb"), file("api/openapi.yaml"), file("internal/handler/health.go"),
            file("docs/routes.md"), file("src/util/strings.ts"),
        ]
        XCTAssertEqual(
            APIReview.routes(files), ["src/routes/users.ts", "app/controllers/orders_controller.rb", "api/openapi.yaml", "internal/handler/health.go"])
    }

    func testTheCommentSaysWhoseCodeItRan() {
        let text = APIReview.comment(report: "| a | b |", checkout: "shop-feature", head: "0123456789abcdef0123")
        XCTAssertTrue(text.contains("`shop-feature` at `0123456789ab`"), text)
        XCTAssertTrue(text.hasSuffix("| a | b |"))
    }

    func testOnlyARunOfThePullRequestsHeadCommittedIsPosted() {
        let head = "0123456789abcdef0123456789abcdef01234567"
        XCTAssertNil(APIReview.postRefusal(runHead: head, changed: false, pullRequestHead: head, checkout: "shop"))
        XCTAssertNil(APIReview.postRefusal(runHead: head, changed: false, pullRequestHead: String(head.prefix(12)), checkout: "shop"))
        let other = APIReview.postRefusal(runHead: "fedcba9876543210", changed: false, pullRequestHead: head, checkout: "shop")
        XCTAssertEqual(other?.contains("not the pull request's head 0123456"), true)
        XCTAssertNotNil(APIReview.postRefusal(runHead: head, changed: true, pullRequestHead: head, checkout: "shop"), "uncommitted requests")
        XCTAssertNotNil(APIReview.postRefusal(runHead: head, changed: nil, pullRequestHead: head, checkout: "shop"), "git couldn't say")
        XCTAssertNotNil(APIReview.postRefusal(runHead: nil, changed: false, pullRequestHead: head, checkout: "shop"))
        XCTAssertNotNil(APIReview.postRefusal(runHead: head, changed: false, pullRequestHead: nil, checkout: "shop"))
        XCTAssertFalse(APIReview.sameCommit("012345", "0123456789"), "never under 7")
    }
}
