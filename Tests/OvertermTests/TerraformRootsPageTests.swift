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

/// The Terraform page (TF-N9): every open checkout's roots in one list —
/// class, workspace, backend, the last plan's and drift check's age, the
/// applies going, the state two checkouts share — read only while the
/// page shows, each checkout as the panel reads one. Over scratch
/// repositories; no terraform runs.
@MainActor
final class TerraformRootsPageTests: XCTestCase {
    private var folder: URL!

    override func setUpWithError() throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-tf-page-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws { try? FileManager.default.removeItem(at: folder) }

    private func card(
        _ path: String, in checkout: URL, rootClass: TerraformClass = .local, identity: TerraformStateIdentity? = nil, backend: String = "local"
    ) -> TerraformRootCard {
        TerraformRootCard(
            path: path, name: path, folder: checkout.appendingPathComponent(path), kind: .root, facts: TerraformRootFacts(), backendSummary: backend,
            identity: identity, verdict: .init(rootClass: rootClass, reason: "a test's"))
    }

    private let s3 = TerraformStateIdentity(product: "terraform", backend: "s3", location: "acme-tfstate/net.tfstate")

    // MARK: Pure

    func testRowsSayTheSharedStateAcrossCheckouts() {
        let main = URL(fileURLWithPath: "/acme/live", isDirectory: true)
        let bump = URL(fileURLWithPath: "/acme/live-bump", isDirectory: true)
        let other = URL(fileURLWithPath: "/acme/other", isDirectory: true)
        let checkouts = [
            TerraformRootsPage.Checkout(
                url: main, roots: [card("envs/net", in: main, rootClass: .remote, identity: s3, backend: "s3"), card("envs/prod", in: main, rootClass: .production)]),
            TerraformRootsPage.Checkout(url: bump, roots: [card("envs/net", in: bump, rootClass: .remote, identity: s3, backend: "s3")]),
            TerraformRootsPage.Checkout(url: other, roots: [card("net", in: other, rootClass: .remote, identity: s3, backend: "s3")]),
        ]
        let rows = TerraformRootsPage.rows(checkouts, runs: .init())
        XCTAssertEqual(rows.map(\.card.path), ["envs/net", "envs/prod", "envs/net", "net"], "the checkouts' order, each checkout's roots as listed")
        XCTAssertEqual(rows[0].sharedWith, ["live-bump", "other"], "the same state in two other checkouts, whatever the root's path there")
        XCTAssertEqual(rows[2].sharedWith, ["live", "other"])
        XCTAssertEqual(rows[1].sharedWith, [], "a root with no identity shares nothing")
        XCTAssertEqual(Set(rows.map(\.id)).count, 4, "a root's id is its checkout's and its own")
        XCTAssertEqual(rows[0].cell("shared"), "live-bump, other")
        XCTAssertTrue(rows[0].said.contains("shares state with live-bump, other"), rows[0].said)

        // Two roots of one checkout on one state aren't "another checkout".
        let one = TerraformRootsPage.Checkout(
            url: main, roots: [card("a", in: main, identity: s3), card("b", in: main, identity: s3)])
        XCTAssertTrue(TerraformRootsPage.sharedState([one]).isEmpty)
    }

    func testSummaryFilterAndSort() {
        let main = URL(fileURLWithPath: "/acme/live", isDirectory: true)
        let bump = URL(fileURLWithPath: "/acme/live-bump", isDirectory: true)
        let checkouts = [
            TerraformRootsPage.Checkout(url: main, roots: [card("envs/dev", in: main), card("envs/prod", in: main, rootClass: .production)]),
            TerraformRootsPage.Checkout(url: bump, roots: [card("envs/dev", in: bump)]),
        ]
        let runs = TerraformRootsPage.Runs(
            plan: { checkout, card in
                checkout == main && card.path == "envs/dev" ? .init(text: "+1 ~0 -0 · 40 min ago", warns: true, why: "older than 30 minutes: plan again") : nil
            },
            apply: { checkout, card in checkout == bump ? .init(text: "applying since 10:42", warns: true) : nil })
        let rows = TerraformRootsPage.rows(checkouts, runs: runs)
        XCTAssertEqual(
            TerraformRootsPage.summary(checkouts: checkouts, rows: rows), "2 checkouts · 3 roots · 1 production · 1 apply going · 1 stale plan")
        XCTAssertEqual(rows[1].cell("plan"), "—", "never planned this session")
        XCTAssertEqual(rows[2].cell("apply"), "applying since 10:42")

        XCTAssertEqual(TerraformRootsPage.filtered(rows, by: "prod").map(\.id), [TerraformRootsPage.id(checkout: main, root: "envs/prod")])
        XCTAssertEqual(TerraformRootsPage.filtered(rows, by: "bump dev").map(\.checkoutName), ["live-bump"], "every word must match")
        XCTAssertEqual(TerraformRootsPage.filtered(rows, by: "  ").count, 3)

        XCTAssertEqual(TerraformRootsPage.sorted(rows, by: ResourceSort(column: "class", ascending: false)).first?.card.path, "envs/prod")
        XCTAssertEqual(TerraformRootsPage.sorted(rows, by: ResourceSort(column: "apply")).first?.checkoutName, "live-bump", "applies going first")
        XCTAssertEqual(TerraformRootsPage.sorted(rows, by: ResourceSort(column: "plan")).first?.cell("plan"), "+1 ~0 -0 · 40 min ago", "stale plans first")
        XCTAssertEqual(TerraformRootsPage.sorted(rows, by: nil).map(\.id), rows.map(\.id))
    }

    /// The registry's runs, as the panel's cards say them: a plan's counts
    /// and age, stale past 30 minutes; a drift check; another checkout's
    /// plan of the same root isn't this one's.
    func testTheRegistrysRuns() throws {
        let registry = TerraformRunRegistry()
        let main = URL(fileURLWithPath: "/acme/live", isDirectory: true)
        let bump = URL(fileURLWithPath: "/acme/live-bump", isDirectory: true)
        let dev = card("envs/dev", in: main)
        let plan = TerraformPlanRun(kind: .plan, checkout: main, card: dev)
        plan.landed(try TerraformPlanReadingTests.record(), at: Date(timeIntervalSince1970: 10_000))
        registry.add(plan)
        let drift = TerraformPlanRun(kind: .plan, checkout: main, card: dev, mode: .refreshOnly)
        drift.landed(try TerraformPlanReadingTests.record(status: 0), at: Date(timeIntervalSince1970: 10_000))
        registry.add(drift)

        let fresh = TerraformRootsPageModel.registryRuns(registry, now: Date(timeIntervalSince1970: 10_000 + 120))
        let said = fresh.plan(main, dev)
        XCTAssertEqual(said?.text.hasSuffix("· 2 min ago"), true, said?.text ?? "none")
        XCTAssertEqual(said?.warns, false)
        XCTAssertNotNil(fresh.drift(main, dev), "the drift check, never counted as the last plan")
        XCTAssertNil(fresh.plan(bump, card("envs/dev", in: bump)), "another checkout's root: not planned there")
        XCTAssertNil(fresh.apply(main, dev))

        let old = TerraformRootsPageModel.registryRuns(registry, now: Date(timeIntervalSince1970: 10_000 + 3_600))
        XCTAssertEqual(old.plan(main, dev)?.warns, true, "past 30 minutes: stale")
        XCTAssertEqual(old.plan(main, dev)?.why, "older than 30 minutes: plan again")
    }

    // MARK: Reads

    private func repository(_ name: String, files: [String: String]) throws -> URL {
        let checkout = folder.appendingPathComponent(name, isDirectory: true)
        for (path, text) in files {
            let url = checkout.appendingPathComponent(path)
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try text.write(to: url, atomically: true, encoding: .utf8)
        }
        let git = URL(fileURLWithPath: "/usr/bin/git")
        _ = try Git.runBlocking(git, ["init", "-q", "-b", "main"], in: checkout, success: [0], timeout: 10)
        _ = try Git.runBlocking(git, ["add", "-A"], in: checkout, success: [0], timeout: 10)
        return checkout
    }

    private func eventually(_ seconds: Double = 10, _ condition: () -> Bool) async -> Bool {
        let deadline = Date().addingTimeInterval(seconds)
        while Date() < deadline {
            if condition() { return true }
            try? await Task.sleep(for: .milliseconds(50))
        }
        return condition()
    }

    /// Hidden, nothing is read; shown, every open checkout is — the shared
    /// backend's root said shared across them; a checkout opened while
    /// hidden waits for the next show.
    func testReadsOnlyWhileShown() async throws {
        Settings.shared.set("terraform.roots", .entries(["envs/prod": ["class": .string("production")]]))
        defer { Settings.shared.set("terraform.roots", nil) }
        let shared = "terraform {\n  backend \"http\" {\n    address = \"http://127.0.0.1:9/state/acme-shared\"\n  }\n}\n"
        let main = try repository(
            "acme-live", files: ["envs/prod/main.tf": "resource \"terraform_data\" \"acme\" {}\n", "envs/shared/main.tf": shared, "README.md": "# acme\n"])
        let bump = try repository("acme-live-bump", files: ["envs/shared/main.tf": shared])
        let empty = try repository("acme-docs", files: ["README.md": "# acme\n"])
        var open = [main, bump]
        let page = TerraformRootsPageModel()
        page.openCheckouts = { open }

        page.checkoutsChanged()
        try await Task.sleep(for: .milliseconds(400))
        XCTAssertEqual(page.reads, 0, "hidden: nothing read")
        XCTAssertTrue(page.checkouts.isEmpty)

        page.visible = true
        let listed = await eventually { !page.reading && page.rows().count == 3 }
        XCTAssertTrue(listed, "\(page.rows().map(\.said))")
        XCTAssertEqual(page.reads, 2)
        let rows = page.rows()
        XCTAssertEqual(rows.map(\.checkoutName), ["acme-live", "acme-live", "acme-live-bump"])
        XCTAssertEqual(rows.first { $0.card.path == "envs/prod" }?.card.rootClass, .production, "classed as the panel classes it")
        XCTAssertEqual(rows.first { $0.card.path == "envs/shared" && $0.checkoutName == "acme-live" }?.sharedWith, ["acme-live-bump"])
        XCTAssertEqual(rows.first { $0.card.path == "envs/prod" }?.sharedWith, [], "a local state is its folder's own")
        XCTAssertEqual(TerraformCheckouts.shared.hasRoots(bump), true, "what the page read, the pane header knows")

        // Its verbs: the panel's, on its own checkout.
        var planned: (String, URL)?
        page.actions.plan = { card, checkout in planned = (card.path, checkout) }
        let id = TerraformRootsPage.id(checkout: bump, root: "envs/shared")
        XCTAssertEqual(page.verbs(for: [id]).map(\.title).prefix(3), ["Show in Panel", "Plan", "Check Drift"])
        XCTAssertTrue(page.verbs(for: []).isEmpty)
        page.selection = [id]
        XCTAssertTrue(page.press("p"))
        XCTAssertEqual(planned?.0, "envs/shared")
        XCTAssertEqual(planned?.1.standardizedFileURL.path, bump.standardizedFileURL.path, "the row's checkout, not the window's")
        XCTAssertFalse(page.press("z"), "a key that is no verb goes on")

        // Hidden: a checkout opened waits; shown again, it is read.
        page.visible = false
        let hiddenReads = page.reads
        open.append(empty)
        page.checkoutsChanged()
        try await Task.sleep(for: .milliseconds(400))
        XCTAssertEqual(page.reads, hiddenReads, "a checkout opened while hidden reads nothing")
        page.visible = true
        let reread = await eventually { !page.reading && page.checkouts.count == 3 }
        XCTAssertTrue(reread, "\(page.checkouts.map(\.name))")
        XCTAssertEqual(page.checkouts.last?.roots, [], "a checkout with no roots is listed, empty")
        XCTAssertEqual(TerraformCheckouts.shared.hasRoots(empty), false)
        page.close()
        XCTAssertFalse(page.visible)
    }
}
