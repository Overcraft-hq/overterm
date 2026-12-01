import XCTest

@testable import Overterm

/// GIT-N10 (Overcraft-hq/issue-tracker#113): a repository's named New Task
/// presets, kept in Overterm's folder by the repository's path, never read
/// from the repository; picking one fills the sheet against what it has.
final class TaskPresetTests: XCTestCase {
    private var root: URL!
    private var file: URL!

    override func setUpWithError() throws {
        root = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-presets-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        file = root.appendingPathComponent("support/task-presets.json")
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: root)
    }

    private let bugFix = TaskPreset(
        name: "Bug fix", base: "develop", agent: .claude, arguments: "--model opus", copy: [".env"], setupCommand: "npm ci", startStack: true,
        kubeContext: "kind-dev", task: "Fix the bug on {{branch}}, from {{base}}", layout: "Server + tests")

    func testSavedByRepositoryReplacedByNameAndForgotten() throws {
        let shop = root.appendingPathComponent("shop-api")
        let other = root.appendingPathComponent("other")
        XCTAssertEqual(TaskPresetStore.presets(for: shop, file: file), [], "nothing before anything is saved")
        try TaskPresetStore.save(bugFix, for: shop, file: file)
        var spike = TaskPreset(name: "  Spike  ", agent: .codex)
        let list = try TaskPresetStore.save(spike, for: shop, file: file)
        XCTAssertEqual(list.map(\.name), ["Bug fix", "Spike"], "sorted, the name trimmed")
        XCTAssertEqual(TaskPresetStore.presets(for: other, file: file), [], "another repository's are its own")
        XCTAssertEqual(TaskPresetStore.presets(for: root.appendingPathComponent("x/../shop-api"), file: file).count, 2, "by the standardized path")

        spike.name = "Spike"
        spike.agent = nil
        try TaskPresetStore.save(spike, for: shop, file: file)
        let saved = TaskPresetStore.presets(for: shop, file: file)
        XCTAssertEqual(saved.count, 2, "a name already used is replaced")
        XCTAssertNil(saved.first { $0.name == "Spike" }?.agent, "a shell only, kept as such")
        XCTAssertEqual(saved.first { $0.name == "Bug fix" }, bugFix, "every field round-trips")

        let mode = try FileManager.default.attributesOfItem(atPath: file.path)[.posixPermissions] as? Int
        XCTAssertEqual(mode, 0o600)

        XCTAssertEqual(try TaskPresetStore.delete("Spike", for: shop, file: file).map(\.name), ["Bug fix"])
        try TaskPresetStore.delete("Bug fix", for: shop, file: file)
        XCTAssertEqual(TaskPresetStore.load(file: file).count, 0, "a repository with none is forgotten")
    }

    func testANameIsRequired() {
        XCTAssertNotNil(TaskPreset.nameProblem("   "))
        XCTAssertNotNil(TaskPreset.nameProblem("a\nb"))
        XCTAssertNotNil(TaskPreset.nameProblem(String(repeating: "x", count: 61)))
        XCTAssertNil(TaskPreset.nameProblem("Bug fix"))
        XCTAssertThrowsError(try TaskPresetStore.save(TaskPreset(name: " "), for: root, file: file))
        XCTAssertFalse(FileManager.default.fileExists(atPath: file.path), "nothing written for a refused name")
    }

    func testAFileEditedByHandOrOlderStillReads() throws {
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        let key = TaskSetupStore.key(root)
        try Data(#"{"\#(key)": [{"name": "Bare"}, {"name": "Future", "agent": "someNewAgent", "startStack": true}]}"#.utf8).write(to: file)
        let presets = TaskPresetStore.presets(for: root, file: file)
        XCTAssertEqual(presets.map(\.name), ["Bare", "Future"])
        XCTAssertEqual(presets[0], TaskPreset(name: "Bare"))
        XCTAssertNil(presets[1].agent, "an agent this version doesn't know is a shell")
        XCTAssertTrue(presets[1].startStack)
    }

    func testPickingFillsTheSheetAgainstWhatItHas() {
        let all = bugFix.applied(defaultBase: "main", hasCompose: true, contexts: ["kind-dev"], layouts: ["Server + tests"])
        XCTAssertEqual(all.base, "develop")
        XCTAssertEqual(all.agent, .claude)
        XCTAssertEqual(all.arguments, "--model opus")
        XCTAssertEqual(all.copyField, ".env")
        XCTAssertEqual(all.setupCommand, "npm ci")
        XCTAssertTrue(all.startStack)
        XCTAssertEqual(all.kubeContext, "kind-dev")
        XCTAssertEqual(all.layout, "Server + tests")
        XCTAssertEqual(all.notes, [])

        let bare = bugFix.applied(defaultBase: "main", hasCompose: false, contexts: [], layouts: [])
        XCTAssertFalse(bare.startStack, "no compose file, no stack")
        XCTAssertNil(bare.kubeContext, "a context not offered isn't pinned")
        XCTAssertNil(bare.layout, "a layout no longer saved isn't picked")
        XCTAssertEqual(bare.notes.count, 3, "each said")

        let unread = bugFix.applied(defaultBase: "main", hasCompose: true, contexts: nil, layouts: ["Server + tests"])
        XCTAssertNil(unread.kubeContext)
        XCTAssertEqual(unread.notes, [], "contexts not read yet: nothing said yet")

        XCTAssertEqual(TaskPreset(name: "x").applied(defaultBase: "main", hasCompose: true, contexts: nil, layouts: []).base, "main", "an empty From keeps the sheet's")
    }

    func testTheTaskTextAndArguments() {
        XCTAssertEqual(bugFix.taskText(branch: "fix/cart", base: "develop"), "Fix the bug on fix/cart, from develop")
        XCTAssertEqual(TaskPreset.fill("{{other}} {{branch}}", branch: "b", base: "m"), "{{other}} b", "only the two")
        XCTAssertEqual(TaskPreset.argumentsLine(" --model opus\n\n --verbose "), "--model opus --verbose", "one line")
        XCTAssertEqual(bugFix.paletteTitle, "New Task: Bug fix")
        XCTAssertEqual(bugFix.summary, "Claude · from develop · runs npm ci · compose · ⎈ kind-dev · Server + tests")
        XCTAssertEqual(TaskPreset(name: "s").summary, "Shell only")
    }
}
