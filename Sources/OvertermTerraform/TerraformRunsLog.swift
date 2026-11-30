import Foundation

/// One line of the session's Runs (TF-N3, TF-U9; analysis 6.4 step 4, "a
/// runs row in memory"): what ran, when, on which root and workspace, who
/// started it, its counts and how it ended. Pure; made from what the app
/// already holds — nothing kept but in memory.
package struct TerraformRunRow: Equatable, Identifiable, Sendable {
    package enum Kind: String, Equatable, Sendable {
        case plan, destroyPlan, drift, initialize, test, apply, unlock, paneWrite

        package var word: String {
            switch self {
            case .plan: "Plan"
            case .destroyPlan: "Destroy plan"
            case .drift: "Drift check"
            case .initialize: "Init"
            case .test: "Test"
            case .apply: "Apply"
            case .unlock: "Force-unlock"
            case .paneWrite: "Terraform in a pane"
            }
        }
    }

    package enum Outcome: Equatable, Sendable {
        case going, done, failed, stopped
    }

    package var id: String
    package var kind: Kind
    package var at: Date
    /// The root as the panel names it.
    package var root: String
    /// The checkout's folder name.
    package var worktree: String
    package var workspace: String?
    /// `you`, or the agent that asked (`claude`).
    package var who: String
    /// `+1 ~0 -2` where there are counts.
    package var counts: String?
    /// How it ended, in words: `planned`, `no changes`, `failed: …`.
    package var result: String
    package var outcome: Outcome
    /// What ↩ opens: a plan, a drift check, an init, an apply, a test — kept.
    package var opens: Bool

    package init(
        id: String, kind: Kind, at: Date, root: String, worktree: String, workspace: String?, who: String, counts: String?, result: String,
        outcome: Outcome, opens: Bool
    ) {
        self.id = id
        self.kind = kind
        self.at = at
        self.root = root
        self.worktree = worktree
        self.workspace = workspace
        self.who = who
        self.counts = counts
        self.result = result
        self.outcome = outcome
        self.opens = opens
    }

    /// Newest first, then by id: the list's and the menu's order.
    package static func ordered(_ rows: [TerraformRunRow]) -> [TerraformRunRow] {
        rows.sorted { $0.at != $1.at ? $0.at > $1.at : $0.id < $1.id }
    }

    /// `14:02 · Plan · envs/dev @default · feature · you · +1 ~0 -0 · planned`.
    package var said: String {
        var parts = [at.formatted(date: .omitted, time: .shortened), kind.word, root + (workspace.map { " @\($0)" } ?? ""), worktree, who]
        if let counts { parts.append(counts) }
        parts.append(result)
        return parts.joined(separator: " · ")
    }
}

/// The session's runs, read from the registry, the test results and the
/// unlocks: what Runs and the slot's Runs menu list.
@MainActor
package enum TerraformRunsLog {
    package static func rows(
        registry: TerraformRunRegistry = .shared, tests: TerraformTestResults = .shared, unlocks: TerraformUnlockModel = .shared
    ) -> [TerraformRunRow] {
        var rows: [TerraformRunRow] = []
        for run in registry.runs {
            let kind: TerraformRunRow.Kind =
                run.kind == .initialize ? .initialize : run.mode.isRefreshOnly ? .drift : run.mode.isDestroy ? .destroyPlan : .plan
            let (result, outcome) = said(run.phase, kind: kind)
            rows.append(
                TerraformRunRow(
                    id: run.id, kind: kind, at: run.started, root: run.card.name, worktree: run.checkout.lastPathComponent, workspace: run.workspace,
                    who: run.agent ?? "you", counts: run.plan?.counts.bar, result: result, outcome: outcome, opens: true))
        }
        for apply in registry.applies {
            let (result, outcome): (String, TerraformRunRow.Outcome) =
                switch apply.phase {
                case .running: ("running", .going)
                case .stopping: ("stopping", .going)
                case .applied(let said): (said.isEmpty ? "applied" : said, .done)
                case .failed(let why): ("failed: " + why, .failed)
                case .stopped(let why): (why.isEmpty ? "stopped" : why, .stopped)
                }
            let counts = apply.summary.map { "+\($0.add) ~\($0.change) -\($0.remove)" }
            rows.append(
                TerraformRunRow(
                    id: apply.id, kind: .apply, at: apply.started, root: apply.marker.name, worktree: apply.worktree, workspace: apply.marker.workspace,
                    who: "you", counts: counts, result: result, outcome: outcome, opens: true))
        }
        for test in tests.runs {
            let (result, outcome): (String, TerraformRunRow.Outcome) =
                switch test.phase {
                case .preparing, .running: ("running", .going)
                case .passed(let said): (said.isEmpty ? "passed" : said, .done)
                case .failed(let why): ("failed: " + why, .failed)
                case .refused(let why): ("refused: " + why, .failed)
                case .stopped: ("stopped", .stopped)
                }
            rows.append(
                TerraformRunRow(
                    id: test.id, kind: .test, at: test.started, root: test.card.name, worktree: test.checkout.lastPathComponent,
                    workspace: test.card.workspace, who: test.agent ?? "you", counts: nil, result: result, outcome: outcome, opens: true))
        }
        for (index, event) in unlocks.log.enumerated() {
            let run = registry.run(id: event.run)
            rows.append(
                TerraformRunRow(
                    id: "unlock-\(index)-\(event.run)", kind: .unlock, at: event.at, root: run?.card.name ?? "a root",
                    worktree: run?.checkout.lastPathComponent ?? "", workspace: run?.workspace, who: "you", counts: nil,
                    result: event.note.text, outcome: event.note.unlocked ? .done : .failed, opens: false))
        }
        for (index, entry) in registry.writeLog.enumerated() {
            rows.append(
                TerraformRunRow(
                    id: "write-\(index)", kind: .paneWrite, at: entry.write.at, root: entry.identity.location, worktree: entry.write.worktree,
                    workspace: nil, who: "a pane", counts: nil, result: "terraform " + entry.write.operation, outcome: .done, opens: false))
        }
        return TerraformRunRow.ordered(rows)
    }

    /// A plan run's phase as the row says it.
    package static func said(_ phase: TerraformPlanRun.Phase, kind: TerraformRunRow.Kind) -> (String, TerraformRunRow.Outcome) {
        switch phase {
        case .preparing, .running: ("running", .going)
        case .waiting(let why): ("waiting: " + why, .going)
        case .planned: (kind == .initialize ? "done" : kind == .drift ? "drifted" : "planned", .done)
        case .noChanges: (kind == .drift ? "no drift" : "no changes", .done)
        case .failed(let why): ("failed: " + why, .failed)
        case .refused(let why): ("refused: " + why, .failed)
        case .stopped: ("stopped", .stopped)
        case .tooLarge: ("planned, too large to show", .done)
        }
    }
}
