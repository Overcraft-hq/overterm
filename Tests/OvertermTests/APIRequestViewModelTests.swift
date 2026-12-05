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

/// The request view's own words before anything is sent: why Copy as cURL
/// or Prettify did nothing, the environment, the undefined variables, a
/// credential moved to the keychain, and a request's own settings.
@MainActor
final class APIRequestViewModelTests: XCTestCase {
    private var dir: URL!

    override func setUp() async throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("request-view-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: dir)
    }

    private func model(_ text: String) -> (APIRequestModel, () -> String) {
        let model = APIRequestModel(url: dir.appendingPathComponent("R.bru"), text: text, workspace: nil)
        var buffer = text
        model.onEdit = { buffer = $0 }
        return (model, { buffer })
    }

    // MARK: API-U9 — said, never a beep alone

    func testCopyAsCurlSaysWhyItCopiedNothing() {
        let (model, _) = model("get {\n  url: http://x/\n  auth: digest\n}\n\nauth:digest {\n  username: a\n  password: b\n}\n")
        model.copyCurl()
        XCTAssertEqual(model.curlProblem, APIRequestPlan.Problem.unsupportedAuth(BruFile.AuthMode.digest.title).errorDescription)
        // The request changed: what was said may no longer hold.
        model.update { $0.authMode = .none }
        XCTAssertNil(model.curlProblem)
    }

    func testPrettifySaysTheJSONError() {
        let (model, buffer) = model("post {\n  url: http://x/\n  body: json\n}\n\nbody:json {\n  {\"a\": 1,,}\n}\n")
        model.prettifyBody()
        let problem = model.prettifyProblem ?? ""
        XCTAssertTrue(problem.hasPrefix("Not JSON: "), problem)
        XCTAssertFalse(buffer().contains("\"a\": 1\n"), "the body is left as it was")
        model.update { $0.setBody(.json, "{\"a\":1}") }
        XCTAssertNil(model.prettifyProblem)
        model.prettifyBody()
        XCTAssertNil(model.prettifyProblem)
        XCTAssertEqual(model.file.body(.json), "{\n  \"a\": 1\n}")
    }

    func testAnEmptyBodyIsSaidSo() {
        XCTAssertThrowsError(try APIRequestModel.prettyJSON("  \n")) { error in
            XCTAssertEqual(error.localizedDescription, "Not JSON: the body is empty.")
        }
    }

    // MARK: API-U3 — the environment in the address bar and the summary

    /// A checkout with two collections, each with environments.
    private func twoCollections() throws -> (APIWorkspace, BrunoCollection, BrunoCollection) {
        for name in ["one", "two"] {
            let root = dir.appendingPathComponent(name, isDirectory: true)
            try FileManager.default.createDirectory(at: root.appendingPathComponent("environments"), withIntermediateDirectories: true)
            try "{\"version\":\"1\",\"name\":\"\(name)\"}".write(to: root.appendingPathComponent("bruno.json"), atomically: true, encoding: .utf8)
            for environment in ["Local", "Staging"] {
                try "vars {\n  baseUrl: http://\(environment.lowercased())\n}\n".write(
                    to: root.appendingPathComponent("environments/\(environment).bru"), atomically: true, encoding: .utf8)
            }
        }
        let workspace = APIWorkspace(secrets: MemorySecretStore(), scripts: APIScriptRuntime(), personalRoot: nil)
        workspace.setRoot(dir)
        workspace.loadNow()
        let one = try XCTUnwrap(workspace.collections.first { $0.name == "one" })
        let two = try XCTUnwrap(workspace.collections.first { $0.name == "two" })
        workspace.selectedRoot = one.root
        return (workspace, one, two)
    }

    func testTheChipPicksForItsOwnCollectionNotThePanels() throws {
        let (workspace, one, two) = try twoCollections()
        let request = APIRequestModel(url: two.root.appendingPathComponent("R.bru"), text: "get {\n  url: {{baseUrl}}/\n}\n", workspace: workspace)
        XCTAssertEqual(request.collection?.root.standardizedFileURL, two.root.standardizedFileURL)
        workspace.pickEnvironment("Staging", for: two)
        XCTAssertEqual(request.environmentName, "Staging", "the request's collection's pick")
        XCTAssertNil(workspace.environmentName, "the panel's collection's pick is left alone")
        workspace.pickEnvironment("Local", for: one)
        XCTAssertEqual(workspace.environmentName, "Local", "the panel's own collection: the panel's pick")
        XCTAssertEqual(request.environmentName, "Staging")
        XCTAssertEqual(workspace.setup(for: request.url, file: request.file).environmentName, "Staging", "and Send uses it")
    }

    func testAResultKeepsTheEnvironmentItWasSentWith() async throws {
        var setup = APIExecution.Setup(file: BruFile(parsing: "get {\n  url: \n}\n"))
        setup.environmentName = "Staging"
        let result = await APIExecution.run(setup, client: APIClient(), scripts: APIScriptRuntime())
        XCTAssertNotNil(result.error, "nothing to send to")
        XCTAssertEqual(result.environmentName, "Staging")
    }
}
