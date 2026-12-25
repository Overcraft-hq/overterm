import XCTest

@testable import Overterm
@testable import OvertermAPI
@testable import OvertermCore
@testable import OvertermE2E

/// API-G1: an environment is production once marked by hand — in Overterm's
/// folder, never in the collection, and never by its name — and an agent's
/// requests are asked, production closed to them unless the user lets
/// them ask.
@MainActor
final class APIProductionTests: XCTestCase {
    private var dir: URL!
    private var server: E2EEchoServer!
    private var workspace: APIWorkspace!
    private var asked: [WriteConfirmation] = []
    private var answer: String? = ""

    override func setUp() async throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("api-prod-\(UUID().uuidString)", isDirectory: true)
        server = E2EEchoServer()
        try server.start()
        func write(_ path: String, _ text: String) throws {
            let url = dir.appendingPathComponent(path)
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try text.write(to: url, atomically: true, encoding: .utf8)
        }
        try write("api/bruno.json", #"{"version":"1","name":"Shop","type":"collection"}"#)
        try write("api/environments/Local.bru", "vars {\n  base: \(server.baseURL)\n}\n")
        try write("api/environments/Prod EU.bru", "vars {\n  base: \(server.baseURL)\n}\n")
        try write("api/environments/Staging.bru", "vars {\n  base: \(server.baseURL)\n}\n")
        try write("api/List.bru", BruFile.newRequest(name: "List", url: "{{base}}/things", seq: 1).text)
        try write("api/Create.bru", BruFile.newRequest(name: "Create", method: "post", url: "{{base}}/things", seq: 2).text)
        workspace = APIWorkspace(secrets: MemorySecretStore(), scripts: APIScriptRuntime(), personalRoot: nil)
        workspace.marks = APIEnvironmentMarks(url: dir.appendingPathComponent("support/api-environments.json"))
        workspace.setRoot(dir)
        workspace.loadNow()
        workspace.environmentName = "Local"
        workspace.marks.setMarked(true, environment: "Prod EU", collection: "Shop")
        asked = []
        answer = ""
        APIMCP.askOverride = { [unowned self] confirmation in
            asked.append(confirmation)
            return answer
        }
        APIMCP.productionAllowed = { false }
    }

    override func tearDown() async throws {
        APIMCP.askOverride = nil
        APIMCP.productionAllowed = { Settings.shared.apiAgentProduction }
        server.stop()
        try? FileManager.default.removeItem(at: dir)
    }

    private func text(_ result: [String: Any]) -> String {
        ((result["content"] as? [[String: Any]])?.first?["text"] as? String) ?? ""
    }

    // MARK: The class

    func testANameMakesNothingProduction() async throws {
        let collection = try XCTUnwrap(workspace.collection)
        for name in ["prod", "Production", "live", "eu-prd", "api.prod2"] { XCTAssertFalse(workspace.isProduction(name, in: collection), name) }
        workspace.setProduction(false, environment: "Prod EU", in: collection)
        XCTAssertFalse(workspace.isProduction("Prod EU", in: collection), "unmarked, whatever its name")
        workspace.environmentName = "Prod EU"
        let create = dir.appendingPathComponent("api/Create.bru")
        XCTAssertNil(workspace.sendQuestion(BruFile(parsing: try String(contentsOf: create, encoding: .utf8)), at: create))
        // An agent's: a read goes, a change is asked, as anywhere else.
        _ = try await APIMCP.call("api_send", ["request": "List", "environment": "Prod EU"], api: workspace)
        XCTAssertTrue(asked.isEmpty)
        _ = try await APIMCP.call("api_send", ["request": "Create", "environment": "Prod EU"], api: workspace)
        XCTAssertEqual(asked.map(\.typedName), [nil])
        XCTAssertEqual(asked.map(\.production), [false])
    }

    func testTheMarkIsKeptInOvertermsFolderAndTheBruFilesAreUntouched() throws {
        let collection = try XCTUnwrap(workspace.collection)
        let files = try FileManager.default.subpathsOfDirectory(atPath: dir.appendingPathComponent("api").path).filter { $0.hasSuffix(".bru") || $0.hasSuffix(".json") }.sorted()
        func bytes() throws -> [Data] { try files.map { try Data(contentsOf: dir.appendingPathComponent("api").appendingPathComponent($0)) } }
        let before = try bytes()
        XCTAssertFalse(workspace.isProduction("Staging", in: collection))
        workspace.setProduction(true, environment: "Staging", in: collection)
        XCTAssertTrue(workspace.isProduction("Staging", in: collection))
        XCTAssertEqual(try bytes(), before, "the collection's files, byte for byte")
        XCTAssertEqual(
            try FileManager.default.subpathsOfDirectory(atPath: dir.appendingPathComponent("api").path).filter { $0.hasSuffix(".bru") || $0.hasSuffix(".json") }.sorted(), files, "no file added")
        // Read again from the file, as another window or the next launch would.
        let again = APIEnvironmentMarks(url: workspace.marks.url)
        XCTAssertTrue(again.isMarked("Staging", collection: "Shop"))
        workspace.setProduction(false, environment: "Staging", in: collection)
        XCTAssertFalse(workspace.isProduction("Staging", in: collection))
        XCTAssertTrue(workspace.isProduction("Prod EU", in: collection), "the other's mark stays")
    }

    // MARK: The agent's gate

    func testTheGatePerMethod() {
        for method in ["GET", "get", "HEAD", "OPTIONS", nil] {
            XCTAssertEqual(APIAgentGate.decide(tool: "api_send", method: method, production: false, productionAllowed: false), .go, method ?? "nil")
        }
        for method in ["POST", "PUT", "PATCH", "DELETE", "grpc"] {
            XCTAssertEqual(APIAgentGate.decide(tool: "api_send", method: method, production: false, productionAllowed: false), .ask, method)
        }
        XCTAssertEqual(APIAgentGate.decide(tool: "api_run", method: nil, production: false, productionAllowed: false), .ask, "every run")
        for method in ["GET", "POST"] {
            XCTAssertEqual(APIAgentGate.decide(tool: "api_send", method: method, production: true, productionAllowed: false), .refuse, method)
            XCTAssertEqual(APIAgentGate.decide(tool: "api_send", method: method, production: true, productionAllowed: true), .ask, method)
        }
    }

    func testAnAgentsGetGoesAndItsPostIsAskedNamingTheEnvironment() async throws {
        let list = text(try await APIMCP.call("api_send", ["request": "List"], api: workspace))
        XCTAssertTrue(list.contains("200 OK"), list)
        XCTAssertTrue(asked.isEmpty, "a read isn't asked")
        let created = text(try await APIMCP.call("api_send", ["request": "Create"], api: workspace))
        XCTAssertTrue(created.contains("POST"), created)
        XCTAssertEqual(asked.count, 1)
        XCTAssertEqual(asked.first?.title, "An agent wants to send POST “Create”")
        XCTAssertEqual(asked.first?.scope, "Environment “Local” · collection “Shop”")
        XCTAssertFalse(asked.first?.production ?? true)
        XCTAssertNil(asked.first?.typedName)
        answer = nil
        let reached = server.connections
        do {
            _ = try await APIMCP.call("api_request", ["method": "DELETE", "url": "{{base}}/things/1"], api: workspace)
            XCTFail("declined")
        } catch let error as BrowserMCP.ToolError {
            XCTAssertEqual(error.message, APIAgentGate.declined)
        }
        XCTAssertEqual(server.connections, reached, "nothing reached the server")
    }

    func testEveryRunIsAsked() async throws {
        let ran = text(try await APIMCP.call("api_run", [:], api: workspace))
        XCTAssertTrue(ran.hasPrefix("Ran Shop: 2 of 2"), ran)
        XCTAssertEqual(asked.count, 1)
        XCTAssertEqual(asked.first?.title, "An agent wants to run “Shop” (2 requests)")
        XCTAssertTrue(asked.first?.detail.contains("POST Create") == true, asked.first?.detail ?? "")
    }

    /// Done for the API (#20): an agent's POST to a production environment
    /// doesn't go, and the agent reads why.
    func testProductionIsClosedToAgentsAndTheyReadWhy() async throws {
        let before = server.connections
        for (tool, arguments) in [
            ("api_send", ["request": "Create", "environment": "Prod EU"]), ("api_send", ["request": "List", "environment": "Prod EU"]),
            ("api_request", ["method": "POST", "url": "{{base}}/things", "environment": "Prod EU"]), ("api_run", ["environment": "Prod EU"]),
        ] as [(String, [String: Any])] {
            do {
                _ = try await APIMCP.call(tool, arguments, api: workspace)
                XCTFail("\(tool) to production")
            } catch let error as BrowserMCP.ToolError {
                XCTAssertTrue(error.message.contains("“Prod EU” is a production environment"), error.message)
                XCTAssertTrue(error.message.contains("nothing was sent"), error.message)
            }
        }
        XCTAssertTrue(asked.isEmpty, "refused, never asked")
        XCTAssertEqual(server.connections, before, "nothing reached the server")
        let listed = text(try await APIMCP.call("api_collections", [:], api: workspace))
        XCTAssertTrue(listed.contains("Prod EU (production)"), listed)
    }

    func testAllowedProductionIsAskedEveryTimeWithItsNameTyped() async throws {
        APIMCP.productionAllowed = { true }
        let collection = try XCTUnwrap(workspace.collection)
        workspace.setProduction(true, environment: "Staging", in: collection)
        answer = "Staging"
        _ = try await APIMCP.call("api_send", ["request": "List", "environment": "Staging"], api: workspace)
        _ = try await APIMCP.call("api_send", ["request": "List", "environment": "Staging"], api: workspace)
        XCTAssertEqual(asked.count, 2, "every time, a GET too")
        XCTAssertEqual(asked.first?.typedName, "Staging")
        XCTAssertTrue(asked.first?.production == true)
        XCTAssertEqual(asked.first?.scope, "PRODUCTION · environment “Staging” · collection “Shop”")
        answer = "staging?"
        do {
            _ = try await APIMCP.call("api_send", ["request": "Create", "environment": "Staging"], api: workspace)
            XCTFail("the name wasn't typed")
        } catch let error as BrowserMCP.ToolError {
            XCTAssertEqual(error.message, APIAgentGate.declined)
        }
    }

    /// API-G9: the user's run going on is never cancelled for an agent's —
    /// its api_run is refused, unasked, and the user's run carries on.
    func testAnAgentsRunNeverCancelsTheUsersRun() async throws {
        let collection = try XCTUnwrap(workspace.collection)
        let id = workspace.runner.run([collection.tree], title: "Mine", in: collection, workspace: workspace)
        do {
            _ = try await APIMCP.call("api_run", [:], api: workspace)
            XCTFail("the agent's run replaced the user's")
        } catch let error as BrowserMCP.ToolError {
            XCTAssertEqual(error.message, APIMCP.runBusy("Mine"))
        }
        XCTAssertTrue(asked.isEmpty, "refused before it was asked")
        XCTAssertEqual(workspace.runner.runID, id, "the user's run is the one going on")
        let deadline = Date().addingTimeInterval(5)
        while workspace.runner.isRunning(id), Date() < deadline { try await Task.sleep(nanoseconds: 50_000_000) }
        XCTAssertEqual(workspace.runner.entries(of: id).filter { $0.state == .done }.count, 2, "and ran to its end")
    }

    // MARK: A person

    func testAPersonsChangeToProductionIsAskedWithTheNameTyped() throws {
        let create = dir.appendingPathComponent("api/Create.bru")
        let list = dir.appendingPathComponent("api/List.bru")
        let file = BruFile(parsing: try String(contentsOf: create, encoding: .utf8))
        let get = BruFile(parsing: try String(contentsOf: list, encoding: .utf8))
        XCTAssertNil(workspace.sendQuestion(file, at: create), "Local: no question")
        workspace.environmentName = "Prod EU"
        XCTAssertNil(workspace.sendQuestion(get, at: list), "a GET to production goes")
        let (question, environment) = try XCTUnwrap(workspace.sendQuestion(file, at: create))
        XCTAssertEqual(environment, "Prod EU")
        XCTAssertEqual(question.typedName, "Prod EU")
        XCTAssertTrue(question.production)
        XCTAssertEqual(question.title, "Send POST “Create” to production?")
        // A folder run is asked on production; a run of reads alone isn't.
        let collection = try XCTUnwrap(workspace.collection)
        XCTAssertTrue(APIEnvironmentClass.runAsks([collection.tree]))
        XCTAssertFalse(APIEnvironmentClass.runAsks(collection.tree.allRequests.filter { $0.method == "GET" }))
        let run = APIEnvironmentClass.runQuestion(title: "Shop", requests: collection.tree.allRequests, environment: "Prod EU", collection: "Shop")
        XCTAssertEqual(run.detail, "2 requests, 1 of which may change something. Type “Prod EU” to run them.")
        XCTAssertEqual(run.typedName, "Prod EU")
    }

    /// A gRPC call says nothing of whether it writes: on production every
    /// one is asked, the name typed, and a wrong name sends nothing.
    func testAPersonsGRPCCallOnProductionIsAskedAsAWrite() throws {
        let call = dir.appendingPathComponent("api/Call.bru")
        var file = BruFile.newGRPCRequest(name: "Call", url: "{{base}}", seq: 3)
        file.grpcMethod = "/orders.Orders/Cancel"
        try file.text.write(to: call, atomically: true, encoding: .utf8)
        workspace.loadNow()
        XCTAssertNil(workspace.grpcQuestion(file, at: call), "Local: no question")
        workspace.environmentName = "Prod EU"
        let (question, environment) = try XCTUnwrap(workspace.grpcQuestion(file, at: call))
        XCTAssertEqual(environment, "Prod EU")
        XCTAssertEqual(question.typedName, "Prod EU")
        XCTAssertTrue(question.production)
        XCTAssertEqual(question.title, "Call /orders.Orders/Cancel of “Call” on production?")
        var asks = 0
        var actions = APIActions(
            open: { _ in }, prompt: { _, _, _ in }, report: { _ in }, run: { _, _ in }, editSecrets: { _, _ in }, rename: { item, _ in item.url },
            trash: { _ in })
        actions.confirm = { _, then in
            asks += 1
            then("nope")
        }
        workspace.actions = actions
        workspace.sendGRPC(file, at: call)
        XCTAssertEqual(asks, 1, "Send asked")
        XCTAssertNil(workspace.grpcResult(for: call), "the wrong name sends nothing")
    }
}
