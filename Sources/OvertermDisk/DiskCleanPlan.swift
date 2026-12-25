import Foundation

/// Clean Selected (Disk ▸ Tools, several rows): what each selected row's
/// Clean would do, grouped for one question (`WriteConfirmation`) — the
/// tools' own commands typed into one new tab and left for Return (D-7),
/// each row's next step as its own Clean would take it (its dry run
/// first, where the tool has one); folders to the Trash, through
/// `DiskReclaim` as a single row's go; Docker's rows not cleaned here
/// (their Clean is the Docker page's, with its engine's guards); the rest
/// skipped, and said. Nothing in bulk is asked more weakly than alone.
/// Pure.
package struct DiskCleanPlan: Equatable, Sendable {
    /// A command typed: the tool's own, or its dry run.
    package struct Typed: Equatable, Sendable {
        package var id: String
        package var name: String
        package var line: String
        /// The tool's dry run: lists what would go, removes nothing.
        package var dryRun: Bool
        /// What the command frees at most; nil: not known, or a dry run.
        package var frees: Int64?
        /// The tool keeps part (`pnpm store prune`): said "up to".
        package var partly: Bool
        package var note: String
    }

    /// A row's folders moved to the Trash.
    package struct Moved: Equatable, Sendable {
        package var id: String
        package var name: String
        package var paths: [String]
        /// What they hold; nil: not all of it was read.
        package var bytes: Int64?
        package var note: String
    }

    /// A row not cleaned here: Docker's, or one with nothing to clean.
    package struct Passed: Equatable, Sendable {
        package var id: String
        package var name: String
        package var why: String
        package var bytes: Int64?
    }

    package var typed: [Typed] = []
    package var moved: [Moved] = []
    package var docker: [Passed] = []
    package var skipped: [Passed] = []

    package init(typed: [Typed] = [], moved: [Moved] = [], docker: [Passed] = [], skipped: [Passed] = []) {
        self.typed = typed
        self.moved = moved
        self.docker = docker
        self.skipped = skipped
    }

    /// The rows in the list's order, each as its own Clean would take it.
    /// `refused`: a feature's Trash row that may not go now (its source's
    /// `busy`), by row id, with why.
    package static func make(_ rows: [DiskCacheRow], refused: [String: String] = [:]) -> DiskCleanPlan {
        var plan = DiskCleanPlan()
        for row in rows {
            let entry = row.entry
            let measured: Int64? = row.state == .measured ? row.bytes : nil
            switch entry.clean {
            case .none(let why):
                plan.skipped.append(Passed(id: row.id, name: entry.name, why: why, bytes: measured))
                continue
            case .look:
                plan.skipped.append(Passed(id: row.id, name: entry.name, why: "not read yet — Look in Downloads first", bytes: nil))
                continue
            case .docker:
                plan.docker.append(Passed(id: row.id, name: entry.name, why: "Clean Up on the Docker page", bytes: measured))
                continue
            case .command, .trash:
                break
            }
            switch row.state {
            case .measuring:
                plan.skipped.append(Passed(id: row.id, name: entry.name, why: "still measuring", bytes: nil))
                continue
            case .unreadable(let why):
                plan.skipped.append(Passed(id: row.id, name: entry.name, why: why, bytes: nil))
                continue
            case .measured, .ranInTab:
                break
            }
            switch entry.clean {
            case .command(let command):
                let dry = row.dryRunTyped ? nil : entry.dryRun
                plan.typed.append(
                    Typed(
                        id: row.id, name: entry.name, line: dry ?? command, dryRun: dry != nil, frees: dry == nil ? row.reclaimable : nil, partly: !entry.removesWhole,
                        note: entry.note))
            case .trash(let paths):
                if let why = refused[row.id] {
                    plan.skipped.append(Passed(id: row.id, name: entry.name, why: why, bytes: measured))
                } else {
                    let whole = !row.partial && row.unreadable == 0
                    plan.moved.append(Moved(id: row.id, name: entry.name, paths: paths, bytes: whole ? measured : nil, note: entry.note))
                }
            default:
                break
            }
        }
        return plan
    }

    /// How many rows it was made of.
    package var count: Int { typed.count + moved.count + docker.count + skipped.count }

    /// Something is done here: a command typed or a folder moved.
    package var acts: Bool { !typed.isEmpty || !moved.isEmpty }

    /// The one line typed into the new tab: each command as shown, `; `
    /// between them — each runs whether the one before it failed or not,
    /// its own output under it; never `&&`, never hidden. Nil: none.
    package var line: String? { typed.isEmpty ? nil : typed.map(\.line).joined(separator: "; ") }

    /// What could go: the commands' (not their dry runs') and the folders'.
    package var total: Int64 {
        typed.compactMap(\.frees).reduce(0, +) + moved.compactMap(\.bytes).reduce(0, +)
    }

    /// What the Trash's folders hold together; nil: one wasn't all read.
    package var trashTotal: Int64? {
        moved.contains { $0.bytes == nil } ? nil : moved.compactMap(\.bytes).reduce(0, +)
    }

    /// "up to 4.2 GB" where a command keeps part, "at least" where a size
    /// wasn't all read; nil when nothing measured could go.
    package var totalText: String? {
        guard total > 0 else { return nil }
        if typed.contains(where: { !$0.dryRun && $0.partly }) { return "up to " + DiskBytes.text(total) }
        let unknown = moved.contains { $0.bytes == nil } || typed.contains { !$0.dryRun && $0.frees == nil }
        return (unknown ? "at least " : "") + DiskBytes.text(total)
    }

    /// The menu's item: "Clean Selected (3) — up to 4.2 GB…".
    package var menuTitle: String {
        "Clean Selected (\(count))" + (totalText.map { " — \($0)" } ?? "") + "…"
    }

    /// Why Clean Selected is greyed; nil when it acts.
    package var unavailable: String? {
        guard !acts else { return nil }
        if !docker.isEmpty, skipped.isEmpty { return "Docker's are cleaned on the Docker page: Clean Up on the Docker Page…" }
        if skipped.count == 1, docker.isEmpty, let only = skipped.first { return "Nothing to clean: \(only.name) — \(only.why)" }
        return "Nothing to clean here: " + (docker.isEmpty ? "" : "Docker's are cleaned on the Docker page; ") + "the rest have nothing Overterm cleans"
    }

    /// The question's title.
    package var title: String { "Clean \(count) selected tool\(count == 1 ? "" : "s")?" }

    /// The question's button, saying what it does.
    package var button: String {
        switch (typed.isEmpty, moved.isEmpty) {
        case (false, false): "Type and Move to Trash"
        case (false, true): "Type in a New Tab"
        default: "Move to Trash"
        }
    }

    /// The plan with the paths the never-list or what runs refused just
    /// now taken out of the Trash's part: a row left with none is skipped,
    /// with why; one left with some is no longer measured whole.
    package func excluding(_ refused: [String: String]) -> DiskCleanPlan {
        guard !refused.isEmpty else { return self }
        var plan = self
        plan.moved = []
        for row in moved {
            let left = row.paths.filter { refused[$0] == nil }
            if left.isEmpty {
                plan.skipped.append(Passed(id: row.id, name: row.name, why: row.paths.compactMap { refused[$0] }.first ?? "refused", bytes: row.bytes))
            } else if left.count < row.paths.count {
                plan.moved.append(Moved(id: row.id, name: row.name, paths: left, bytes: nil, note: row.note))
            } else {
                plan.moved.append(row)
            }
        }
        return plan
    }

    /// The question's words: every row with its size and exactly what
    /// happens to it, grouped — typed, to the Trash, Docker's, skipped —,
    /// the total that could go, and what was left out just now. Pure.
    package func detail(home: String, leftOut: [String] = []) -> String {
        var parts: [String] = []
        if let line {
            var words =
                "Typed into one new tab in your home folder, not run — press Return there to run them one after another, as shown; each runs whether the one before it failed or not, its own output under it:\n\n\(line)\n"
            for step in typed {
                var said = "\n• \(step.name)"
                if step.dryRun {
                    said += " — its dry run: lists what would go, removes nothing; Clean again types the command itself"
                } else {
                    if let frees = step.frees { said += " — " + (step.partly ? "up to " : "") + DiskBytes.text(frees) }
                    if !step.note.isEmpty { said += " — then: \(step.note)" }
                }
                words += said
            }
            parts.append(words)
        }
        if !moved.isEmpty {
            var words = "Moved to the Trash — the space comes back once it is emptied, and they can be dragged back out until then:"
            for row in moved {
                words += "\n• \(row.name) — " + (row.bytes.map(DiskBytes.text) ?? "size not all read")
                for path in row.paths.prefix(5) { words += "\n    " + DiskBytes.tilde(path, home: home) }
                if row.paths.count > 5 { words += "\n    …and \(row.paths.count - 5) more" }
                if !row.note.isEmpty { words += "\n    then: \(row.note)" }
            }
            parts.append(words)
        }
        if !docker.isEmpty {
            var words = "Not cleaned here — Docker's go through Clean Up on the Docker page, which lists what goes and names the engine first:"
            for row in docker { words += "\n• \(row.name)" + (row.bytes.map { " — " + DiskBytes.text($0) } ?? "") }
            parts.append(words)
        }
        if !skipped.isEmpty {
            var words = "Skipped — nothing to clean:"
            for row in skipped { words += "\n• \(row.name) — \(row.why)" }
            parts.append(words)
        }
        var end = totalText.map { "Together \($0) could go." } ?? "Nothing measured could go."
        end += " Nothing is deleted here."
        parts.append(end)
        if !leftOut.isEmpty { parts.append("Left out, read just now:\n" + leftOut.prefix(10).joined(separator: "\n")) }
        return parts.joined(separator: "\n\n")
    }

    /// Copy Command: the rows' own commands (never their dry runs), a line
    /// each, in the list's order; nil when none has one.
    package static func commands(_ rows: [DiskCacheRow]) -> String? {
        let lines = rows.compactMap { row -> String? in
            if case .command(let command) = row.entry.clean { return command }
            return nil
        }
        return lines.isEmpty ? nil : lines.joined(separator: "\n")
    }

    /// What the window's sentence says once it is typed.
    package var typedSaid: String? {
        guard !typed.isEmpty else { return nil }
        let dry = typed.filter(\.dryRun).count
        var words = "\(typed.count) command\(typed.count == 1 ? "" : "s") typed in a new tab, not run — press Return there, then Measure Again."
        if dry > 0 { words += " \(dry == 1 ? "One is a dry run" : "\(dry) are dry runs"): Clean again types the command itself." }
        return words
    }
}
