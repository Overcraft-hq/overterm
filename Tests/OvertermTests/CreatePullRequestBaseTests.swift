import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker
@testable import OvertermKubernetes
@testable import OvertermTerraform
@testable import OvertermShell
@testable import OvertermOvergit
@testable import OvertermAPI
@testable import OvertermNotes
@testable import OvertermSimulator
@testable import OvertermUsage
@testable import OvertermSettingsPage
@testable import OvertermAgents
@testable import OvertermActivity
@testable import OvertermE2E

/// Create Pull Request's base picker (GIT-N1): origin's branches, the
/// default first, origin's HEAD and the branch itself left out, capped.
final class CreatePullRequestBaseTests: XCTestCase {
    func testTheChoices() {
        let refs = "origin\norigin/HEAD\norigin/develop\norigin/main\norigin/feat/new\norigin/release/2.0\nupstream/main\n"
        XCTAssertEqual(
            CreatePullRequestFacts.baseChoices(remoteRefs: refs, default: "main", branch: "feat/new"), ["main", "develop", "release/2.0"])
        // The default not on origin yet: still first, typed as it is.
        XCTAssertEqual(CreatePullRequestFacts.baseChoices(remoteRefs: "", default: "trunk", branch: "x"), ["trunk"])
        let many = (0..<500).map { "origin/b\($0)" }.joined(separator: "\n")
        XCTAssertEqual(CreatePullRequestFacts.baseChoices(remoteRefs: many, default: "main", branch: "x").count, CreatePullRequestFacts.maxBases)
    }
}
