import Foundation

/// Two plans of one root and workspace set side by side (TF-N1): by
/// address, what the newer plan does that the older didn't — a change
/// that appeared, one gone, one whose action changed (update → replace),
/// one whose planned values changed — and the outputs likewise. Read only
/// from the masked models: a sensitive value is never a value here, and
/// two sensitive values are never said equal or different. Pure.
package struct TerraformPlanDiff: Equatable, Sendable {
    package enum Change: String, Equatable, Sendable {
        /// Planned now, not before (or a no-op then).
        case appeared
        /// Planned before, not now.
        case gone
        /// Planned in both, with another action.
        case action
        /// Same action, other planned values or paths.
        case values
    }

    /// One planned value that differs: its path, as each plan has it.
    package struct Value: Equatable, Sendable {
        package var path: String
        /// nil where that plan has no such path.
        package var older: String?
        package var newer: String?
    }

    package struct Row: Equatable, Sendable, Identifiable {
        package var address: String
        package var change: Change
        package var older: TerraformPlan.Action?
        package var newer: TerraformPlan.Action?
        package var values: [Value] = []
        /// Paths sensitive in both plans: not compared.
        package var sensitive: [String] = []
        package var id: String { address }
        /// Replace, delete or forget in the newer plan where the older didn't.
        package var isRiskier: Bool {
            guard let newer else { return false }
            let risky: Set<TerraformPlan.Action> = [.replace, .delete, .forget]
            return risky.contains(newer) && !(older.map(risky.contains) ?? false)
        }
    }

    package struct Output: Equatable, Sendable {
        package var name: String
        package var change: Change
        /// Its value in each, only where neither marks it sensitive.
        package var older: String?
        package var newer: String?
    }

    package var rows: [Row] = []
    package var outputs: [Output] = []
    /// Planned in both, the same.
    package var unchanged = 0
    /// The values compared, cut at `valueLimit` a row.
    package static let valueLimit = 40

    package var isEmpty: Bool { rows.isEmpty && outputs.isEmpty }

    /// Plain counts: `2 appeared, 1 gone, 1 action changed, 3 values changed`.
    package var said: String {
        guard !isEmpty else { return "The same changes" + (unchanged > 0 ? " (\(unchanged) planned in both)" : "") }
        var parts: [String] = []
        func count(_ change: Change, _ word: String) {
            let n = rows.filter { $0.change == change }.count
            if n > 0 { parts.append("\(n) \(word)") }
        }
        count(.appeared, "appeared")
        count(.gone, "gone")
        count(.action, "action changed")
        count(.values, "values changed")
        if !outputs.isEmpty { parts.append("\(outputs.count) output\(outputs.count == 1 ? "" : "s") changed") }
        return parts.joined(separator: ", ")
    }

    /// `older` against `newer`, both masked models of one root and workspace.
    package static func between(_ older: TerraformPlan, _ newer: TerraformPlan) -> TerraformPlanDiff {
        func planned(_ plan: TerraformPlan) -> [String: TerraformPlan.ResourceChange] {
            var found: [String: TerraformPlan.ResourceChange] = [:]
            for change in plan.resourceChanges where change.action != .noop { found[change.address] = change }
            return found
        }
        let before = planned(older)
        let after = planned(newer)
        var diff = TerraformPlanDiff()
        for address in Set(before.keys).union(after.keys) {
            switch (before[address], after[address]) {
            case (nil, let now?):
                diff.rows.append(Row(address: address, change: .appeared, older: nil, newer: now.action))
            case (let then?, nil):
                diff.rows.append(Row(address: address, change: .gone, older: then.action, newer: nil))
            case (let then?, let now?):
                let (values, sensitive) = compare(then.after, now.after)
                let pathsMoved = Set(then.changedPaths) != Set(now.changedPaths)
                if then.action != now.action {
                    diff.rows.append(Row(address: address, change: .action, older: then.action, newer: now.action, values: values, sensitive: sensitive))
                } else if !values.isEmpty || pathsMoved {
                    var row = Row(address: address, change: .values, older: then.action, newer: now.action, values: values, sensitive: sensitive)
                    if values.isEmpty {
                        // Values unknown or masked alike: the paths that change, then and now.
                        row.values = [Value(path: "(changes)", older: then.changedPaths.joined(separator: ", "), newer: now.changedPaths.joined(separator: ", "))]
                    }
                    diff.rows.append(row)
                } else {
                    diff.unchanged += 1
                }
            case (nil, nil):
                continue
            }
        }
        diff.rows.sort(by: ordered)
        let thenOutputs = Dictionary(older.outputs.filter { $0.actions != ["no-op"] }.map { ($0.name, $0) }, uniquingKeysWith: { a, _ in a })
        let nowOutputs = Dictionary(newer.outputs.filter { $0.actions != ["no-op"] }.map { ($0.name, $0) }, uniquingKeysWith: { a, _ in a })
        for name in Set(thenOutputs.keys).union(nowOutputs.keys).sorted() {
            let then = thenOutputs[name]
            let now = nowOutputs[name]
            func shown(_ output: TerraformPlan.OutputChange?) -> String? {
                guard let output else { return nil }
                return output.sensitive ? "(sensitive)" : output.after.map { $0.said(cut: 120) } ?? "(known after apply)"
            }
            switch (then, now) {
            case (nil, _?): diff.outputs.append(Output(name: name, change: .appeared, older: nil, newer: shown(now)))
            case (_?, nil): diff.outputs.append(Output(name: name, change: .gone, older: shown(then), newer: nil))
            case (let a?, let b?):
                if a.sensitive && b.sensitive { continue }
                if a.actions != b.actions || shown(a) != shown(b) {
                    diff.outputs.append(Output(name: name, change: a.actions != b.actions ? .action : .values, older: shown(a), newer: shown(b)))
                }
            case (nil, nil): continue
            }
        }
        return diff
    }

    /// What the newer plan does that is riskier first, then what appeared,
    /// the actions changed, the values, what went; by address within.
    private static func ordered(_ a: Row, _ b: Row) -> Bool {
        if a.isRiskier != b.isRiskier { return a.isRiskier }
        let rank: [Change: Int] = [.appeared: 0, .action: 1, .values: 2, .gone: 3]
        if a.change != b.change { return rank[a.change, default: 9] < rank[b.change, default: 9] }
        return a.address < b.address
    }

    /// The planned values of one change in each plan, leaf by leaf: those
    /// that differ, and the paths sensitive in both (never compared).
    package static func compare(_ older: TerraformValue?, _ newer: TerraformValue?) -> (values: [Value], sensitive: [String]) {
        var a: [String: TerraformValue] = [:]
        var b: [String: TerraformValue] = [:]
        if let older { flatten(older, "", into: &a) }
        if let newer { flatten(newer, "", into: &b) }
        var values: [Value] = []
        var sensitive: [String] = []
        for path in Set(a.keys).union(b.keys).sorted() {
            let then = a[path]
            let now = b[path]
            if then == .sensitive && now == .sensitive {
                sensitive.append(path)
                continue
            }
            // Unknown both times says nothing either way.
            if then == .unknown && now == .unknown { continue }
            guard then != now else { continue }
            values.append(Value(path: path, older: then.map { $0.said(cut: 120) }, newer: now.map { $0.said(cut: 120) }))
            if values.count >= valueLimit { break }
        }
        return (values, sensitive)
    }

    private static func flatten(_ value: TerraformValue, _ path: String, into found: inout [String: TerraformValue], depth: Int = 0) {
        switch value {
        case .object(let fields) where depth < 8:
            if fields.isEmpty { found[path.isEmpty ? "(value)" : path] = value }
            for (key, field) in fields { flatten(field, path.isEmpty ? key : "\(path).\(key)", into: &found, depth: depth + 1) }
        case .list(let items) where depth < 8:
            if items.isEmpty { found[path.isEmpty ? "(value)" : path] = value }
            for (index, item) in items.enumerated() { flatten(item, "\(path)[\(index)]", into: &found, depth: depth + 1) }
        default:
            found[path.isEmpty ? "(value)" : path] = value
        }
    }

    // MARK: As text (Copy, agents)

    /// The diff as lines: a heading naming both plans, then a line a row,
    /// its values indented. Built from the masked models only.
    package func text(older: String, newer: String, limit: Int = 200) -> String {
        var lines = ["Plan diff — \(older) → \(newer): \(said)."]
        for row in rows.prefix(limit) {
            let then = row.older.map(\.rawValue) ?? "—"
            let now = row.newer.map(\.rawValue) ?? "—"
            var line = "\(row.change.rawValue) \(row.address): \(then) → \(now)"
            if row.isRiskier { line += " (riskier)" }
            lines.append(line)
            for value in row.values.prefix(12) { lines.append("    \(value.path): \(value.older ?? "—") → \(value.newer ?? "—")") }
            if row.values.count > 12 { lines.append("    … \(row.values.count - 12) more values") }
            if !row.sensitive.isEmpty { lines.append("    sensitive in both, not compared: " + row.sensitive.prefix(8).joined(separator: ", ")) }
        }
        if rows.count > limit { lines.append("… \(rows.count - limit) more rows") }
        for output in outputs { lines.append("output \(output.name) \(output.change.rawValue): \(output.older ?? "—") → \(output.newer ?? "—")") }
        return lines.joined(separator: "\n")
    }
}
