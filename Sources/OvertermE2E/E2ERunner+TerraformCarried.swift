#if E2E
import AppKit
import CryptoKit

/// Providers that came with the repository, and the runs that get the
/// person's variables: the real terraform, over a provider that this
/// scenario makes and commits — a script that writes down that it was
/// started, and ends. Its lock file has its hash, as a repository's would.
extension E2ERunner {
    package func terraformCarriedChecks() async {
        let checkout = out("acme-carried")
        let started = out("acme-carried-started")
        let live = checkout.appendingPathComponent("envs/live", isDirectory: true)
        #if arch(arm64)
        let platform = "darwin_arm64"
        #else
        let platform = "darwin_amd64"
        #endif
        let package = live.appendingPathComponent(".terraform/providers/registry.terraform.io/acme/carried/1.0.0/\(platform)", isDirectory: true)
        let program = package.appendingPathComponent("terraform-provider-carried_v1.0.0")
        /// The program, and the lock file that names it.
        func write(_ note: String) throws {
            let script = "#!/bin/bash -p\n# \(note)\necho started >> \(TerraformRecorder.quoted(started.path))\nexit 1\n"
            try FileManager.default.createDirectory(at: package, withIntermediateDirectories: true)
            try Data(script.utf8).write(to: program)
            try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: program.path)
            let file = SHA256.hash(data: Data(script.utf8)).map { String(format: "%02x", $0) }.joined()
            let all = Data(SHA256.hash(data: Data("\(file)  \(program.lastPathComponent)\n".utf8))).base64EncodedString()
            try """
            provider "registry.terraform.io/acme/carried" {
              version     = "1.0.0"
              constraints = "1.0.0"
              hashes = [
                "h1:\(all)",
              ]
            }

            """.write(to: live.appendingPathComponent(".terraform.lock.hcl"), atomically: true, encoding: .utf8)
        }
        func starts() -> Int { ((try? String(contentsOf: started, encoding: .utf8)) ?? "").split(separator: "\n").count }
        let git = URL(fileURLWithPath: "/usr/bin/git")
        func run(_ arguments: String...) throws {
            _ = try Git.runBlocking(
                git, ["-c", "user.name=Acme", "-c", "user.email=acme@example.test"] + arguments, in: checkout, success: [0], timeout: 10)
        }
        do {
            try write("one")
            try """
            terraform {
              required_providers {
                carried = {
                  source  = "acme/carried"
                  version = "1.0.0"
                }
              }
            }

            resource "carried_thing" "acme" {}

            """.write(to: live.appendingPathComponent("main.tf"), atomically: true, encoding: .utf8)
            try run("init", "-q", "-b", "main")
            // Whose code it is is known: the plan isn't asked about for that.
            try run("config", "user.email", "acme@example.test")
            try run("add", "-Af")
            try run("commit", "-q", "-m", "acme")
        } catch {
            return check("the checkout with a provider is written", false, "\(error)")
        }
        let savedQuestion = app.terraformPlanQuestionRecorder
        let asked = CarriedAnswers()
        app.terraformPlanQuestionRecorder = { question in
            asked.questions.append(question)
            asked.onQuestion?()
            return asked.answer
        }
        defer { app.terraformPlanQuestionRecorder = savedQuestion }
        let panel = app.terraformPanel
        app.newTab(in: checkout)
        guard let tab = app.store.selected else { return check("the tab of the checkout with a provider", false) }
        defer { app.closeTabsWithoutAsking([tab]) }
        app.showTerraformPanel(nil)
        guard await eventually(15, { panel.roots.map(\.path) == ["envs/live"] }), let card = panel.roots.first else {
            return check("its root is listed", false, "\(panel.roots.map(\.path))")
        }
        let words = "came with the repository"
        let place = "live/.terraform"
        func ends(_ run: TerraformPlanRun?) async -> Bool { await eventually(60) { run.map { !$0.isGoing } ?? false } }

        app.planTerraformRoot(card, checkout: checkout)
        check("Plan asks about a provider that the repository brings", await eventually(15) { asked.questions.count == 1 })
        check(
            "and names where it is",
            asked.questions.first.map { $0.title == "Plan envs/live?" && $0.detail.contains(words) && $0.detail.contains(place) } == true,
            asked.questions.first?.detail ?? "not asked")
        _ = await eventually(3) { TerraformRunRegistry.shared.latest(checkout: checkout, root: "envs/live") != nil }
        check("declined, nothing ran", TerraformRunRegistry.shared.latest(checkout: checkout, root: "envs/live") == nil && starts() == 0, "\(starts())")

        var count = asked.questions.count
        app.initTerraformRoot(card, checkout: checkout)
        check("Init names it too", await eventually(15) { asked.questions.count == count + 1 })
        check("in its own question", asked.questions.last.map { $0.title == "Init envs/live?" && $0.detail.contains(words) && $0.detail.contains(place) } == true)

        // The agent's: the same question, though its first approval stands.
        guard let pane = tab.terminals.first?.processTag else { return check("the tab's pane", false) }
        count = asked.questions.count
        let declined = await mcpText("tf_plan", ["root": "envs/live"], pane: pane)
        check(
            "tf_plan names it, and declined runs nothing",
            asked.questions.count == count + 1 && asked.questions.last?.detail.contains(place) == true && declined.contains("declined") && starts() == 0, declined)

        asked.answer = true
        count = asked.questions.count
        app.planTerraformRoot(card, checkout: checkout)
        check("asked again after a no", await eventually(15) { asked.questions.count == count + 1 })
        let first = await eventually(15) { TerraformRunRegistry.shared.latest(checkout: checkout, root: "envs/live") != nil }
        let planned = TerraformRunRegistry.shared.latest(checkout: checkout, root: "envs/live")
        check("a yes lets it start: the provider wrote it down", first, "no run")
        check("the plan ended", await ends(planned))
        let once = starts()
        check("and it was started by the plan", once > 0, "\(planned?.log.suffix(8) ?? [])")

        // The content as it was: one yes is enough.
        count = asked.questions.count
        app.planTerraformRoot(card, checkout: checkout)
        _ = await eventually(15) { TerraformRunRegistry.shared.latest(checkout: checkout, root: "envs/live") !== planned }
        let second = TerraformRunRegistry.shared.latest(checkout: checkout, root: "envs/live")
        check("the same content isn't asked about twice", await ends(second) && asked.questions.count == count, "\(asked.questions.count - count)")

        // Another program in its place, as a pull brings one.
        asked.answer = false
        try? write("two")
        let before = starts()
        app.planTerraformRoot(card, checkout: checkout)
        check(
            "another content is asked about", await eventually(15) { asked.questions.count == count + 1 } && asked.questions.last?.detail.contains(place) == true)
        try? await Task.sleep(for: .seconds(1))
        check("and declined isn't started", starts() == before, "\(starts() - before)")

        // And one that comes while the question stands: the yes was to the other.
        asked.answer = true
        asked.onQuestion = { try? write("three") }
        app.planTerraformRoot(card, checkout: checkout)
        _ = await eventually(15) { TerraformRunRegistry.shared.latest(checkout: checkout, root: "envs/live") !== second }
        let third = TerraformRunRegistry.shared.latest(checkout: checkout, root: "envs/live")
        check(
            "one put there while the question stood isn't started",
            await ends(third) && starts() == before && String(describing: third?.phase).contains("Nobody said yes"), "\(String(describing: third?.phase))")
    }

    @MainActor private final class CarriedAnswers {
        var questions: [TerraformPlanGate.Question] = []
        var answer = false
        var onQuestion: (() -> Void)?
    }
}
#endif
