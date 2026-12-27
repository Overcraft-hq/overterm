import XCTest

@testable import Overterm
@testable import OvertermAPI
@testable import OvertermCore
@testable import OvertermDocker
@testable import OvertermKubernetes
@testable import OvertermTerraform

/// A file that can't be read is not an empty one: what the person made is
/// in it, and a store that begins empty writes over it at its next change.
@MainActor
final class UnreadableFileTests: XCTestCase {
    /// One store: its file read, changed as the person would, and saved.
    private struct Store {
        let name: String
        let change: @MainActor (URL) throws -> Void
        /// Whether the change is in the file, read anew.
        let holds: @MainActor (URL) -> Bool

        init(_ name: String, change: @escaping @MainActor (URL) throws -> Void, holds: @escaping @MainActor (URL) -> Bool) {
            self.name = name
            self.change = change
            self.holds = holds
        }
    }

    private let folder = FileManager.default.temporaryDirectory.appendingPathComponent("ot-unreadable-\(UUID().uuidString)", isDirectory: true)

    override func tearDown() {
        try? FileManager.default.removeItem(at: folder)
    }

    private var stores: [Store] {
        let repo = URL(fileURLWithPath: "/r/shop")
        let secrets = MemoryMCPSecrets()
        let site = BrowserLoginOrigin(url: URL(string: "https://shop.example/login"))!
        let entry = KubeForwardSet.Entry(context: "dev", namespace: "shop", target: .service("web"), remotePort: 80, localPort: 8080)
        return [
            Store("tasks") {
                TaskRecords(file: $0).started(TaskRecord(worktree: "/r/shop-wt", repo: "/r/shop", branch: "b"))
            } holds: {
                TaskRecords(file: $0).records.map(\.branch) == ["b"]
            },
            Store("setups") {
                try TaskSetupStore.save(TaskSetup(command: "npm ci"), for: repo, file: $0)
            } holds: {
                TaskSetupStore.setup(for: repo, file: $0).command == "npm ci"
            },
            Store("presets") {
                try TaskPresetStore.save(TaskPreset(name: "Spike", agent: .codex), for: repo, file: $0)
            } holds: {
                TaskPresetStore.presets(for: repo, file: $0).map(\.name) == ["Spike"]
            },
            Store("working-sets") {
                WorkingSetStore(url: $0).remember(WorkingSet(checkout: "/r/shop", composeProject: "shop"), for: repo)
            } holds: {
                WorkingSetStore(url: $0).workingSet(for: repo)?.composeProject == "shop"
            },
            Store("addresses") {
                BrowserAddressStore(file: $0).pin(URL(string: "https://shop.example/")!, title: "Shop")
            } holds: {
                BrowserAddressStore.load($0).map { $0 != BrowserAddressBook() } == true
            },
            Store("logins") {
                XCTAssertNotNil(BrowserLogins(secrets: BrowserMemoryLoginSecrets(), file: $0).save(origin: site, username: "u", password: "p", profile: "x"))
            } holds: {
                BrowserLogins(secrets: BrowserMemoryLoginSecrets(), file: $0).logins(profile: "x").map(\.username) == ["u"]
            },
            Store("environments") {
                APIEnvironmentMarks(url: $0).setMarked(true, environment: "live", collection: "/r/shop/api")
            } holds: {
                APIEnvironmentMarks(url: $0).isMarked("live", collection: "/r/shop/api")
            },
            Store("overrides") {
                APIEnvironmentOverrides(url: $0).set("4000", name: "port", environment: "local", collection: repo)
            } holds: {
                APIEnvironmentOverrides(url: $0).values(collection: repo, environment: "local") == ["port": "4000"]
            },
            Store("calls") {
                MCPSavedCalls(file: $0, secrets: secrets).save(name: "mine", tool: "t", arguments: .object([:]), server: "s")
            } holds: {
                MCPSavedCalls(file: $0, secrets: secrets).calls(server: "s").map(\.name) == ["mine"]
            },
            Store("servers") {
                let added = MCPAddedServers(file: $0, secrets: secrets)
                try added.save(added.load() + [MCPServerConfig(name: "api", source: .overterm, transport: .http(url: "https://x/mcp", headers: [:]))])
            } holds: {
                MCPAddedServers(file: $0, secrets: secrets).load().map(\.name) == ["api"]
            },
            Store("forward-sets") {
                var sets = KubeForwardSetStore.load(from: $0)
                sets["/r/shop"] = KubeForwardSet(checkout: "/r/shop", name: "shop", entries: [entry])
                KubeForwardSetStore.save(sets, to: $0)
            } holds: {
                KubeForwardSetStore.load(from: $0)["/r/shop"]?.entries == [entry]
            },
            Store("forwards") {
                let spec = KubeForwardSpec(context: "dev", namespace: "shop", target: .service("web"), remotePort: 80, localPort: 8080)
                KubeForwardStore.save(KubeForwardStore.load(from: $0) + [spec], to: $0)
            } holds: {
                KubeForwardStore.load(from: $0).map(\.localPort) == [8080]
            },
            Store("bindings") {
                XCTAssertTrue(KubeBindingStore(file: $0).set(KubeBinding(checkout: "/r/shop", context: "dev", namespace: "shop")))
            } holds: {
                KubeBindingStore(file: $0).bindings(on: "dev", namespace: "shop").count == 1
            },
            Store("terraform-roots") {
                TerraformRootStore(url: $0).setPluginCache(true)
            } holds: {
                TerraformRootStore(url: $0).pluginCache == true
            },
            Store("containers") {
                let store = AgentContainerStore(folder: $0.deletingLastPathComponent())
                try store.save(store.load() + [AgentContainerRecord(name: "c", id: "1", worktree: "/r/shop", repository: "/r", image: "i", task: "t")])
            } holds: {
                AgentContainerStore(folder: $0.deletingLastPathComponent()).load().map(\.name) == ["c"]
            },
        ]
    }

    private func aside(of file: URL) throws -> [String] {
        let names = try FileManager.default.contentsOfDirectory(atPath: file.deletingLastPathComponent().path)
        return names.filter { $0 != file.lastPathComponent && !$0.hasPrefix(".") }
    }

    func testAStoresFileThatCantBeReadIsKeptBesideTheNewOne() throws {
        // Cut short, of another kind, and of a version to come.
        for (index, garbled) in ["{\"half\": [", "\"another kind\"", #"{"version":2,"sets":[],"forwards":[],"bindings":"moved","production":7,"varFiles":1,"logins":1}"#].enumerated() {
            for store in stores {
                let own = folder.appendingPathComponent("\(index)-\(store.name)", isDirectory: true)
                try FileManager.default.createDirectory(at: own, withIntermediateDirectories: true)
                let file = own.appendingPathComponent("\(store.name).json")
                try Data(garbled.utf8).write(to: file)
                try store.change(file)
                XCTAssertTrue(store.holds(file), "\(store.name): the change is kept")
                let kept = try aside(of: file)
                XCTAssertEqual(kept.count, 1, "\(store.name), \(garbled): \(kept)")
                guard let name = kept.first else { continue }
                XCTAssertTrue(name.hasPrefix("\(store.name).unreadable-"), name)
                XCTAssertEqual(try String(contentsOf: own.appendingPathComponent(name), encoding: .utf8), garbled, store.name)
            }
        }
    }

    func testAFileThatCanBeReadStaysWhereItIs() throws {
        for store in stores {
            let own = folder.appendingPathComponent(store.name, isDirectory: true)
            try FileManager.default.createDirectory(at: own, withIntermediateDirectories: true)
            let file = own.appendingPathComponent("\(store.name).json")
            try store.change(file)
            XCTAssertTrue(store.holds(file), store.name)
            XCTAssertEqual(try aside(of: file), [], store.name)
            XCTAssertFalse(UnreadableFile.isAnyAside(of: file), store.name)
        }
    }
}
