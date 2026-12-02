import Foundation

/// A rename the plan shows as a delete and a create (TF-N6), and the HCL
/// that says so: a `moved` block for a delete paired with a create of the
/// same type, a `removed` block (`destroy = false`) for a delete whose
/// block is gone. Only suggestions — the pairing is shown, the person
/// presses Write, and the block goes into the checkout's file as one
/// undoable editor edit; nothing here writes, and no agent asks for it.
///
/// Read from the masked model only: values the plan marks sensitive, or
/// doesn't know until apply, are never compared — so a pair whose type and
/// every known value match is "renamed", any other is "probably". Pure.
package enum TerraformMovedBlocks {
    /// A delete and a create taken for one resource renamed.
    package struct Pairing: Equatable, Sendable {
        package enum Confidence: String, Equatable, Sendable {
            /// Same type and provider, and every value both know agrees.
            case matches
            /// The only delete and the only create of their type, but
            /// some known value differs, or there is none to compare.
            case probably
        }

        /// The address that goes: `from`.
        package var from: String
        /// The address that comes: `to`.
        package var to: String
        package var type: String
        package var confidence: Confidence
        /// Attributes both sides know whose values agree, sorted.
        package var agreeing: [String]
        /// Attributes both sides know whose values differ, sorted.
        package var differing: [String]

        /// The row's line: `renamed to aws_s3_bucket.logs — type and values match`.
        package func said(from side: String) -> String {
            let other = side == from ? to : from
            let direction = side == from ? "renamed to" : "renamed from"
            switch confidence {
            case .matches:
                return "\(direction) \(other) — type and \(agreeing.count) value\(agreeing.count == 1 ? "" : "s") match"
            case .probably:
                let why = differing.isEmpty ? "no known value to compare" : "differs in " + differing.prefix(4).joined(separator: ", ")
                return "probably \(direction) \(other) — the only pair of its type; \(why)"
            }
        }
    }

    /// Where a block goes: a file of the checkout, above a line (1-based)
    /// or at the end; and its text.
    package struct Insertion: Equatable, Sendable {
        package var file: String
        package var line: Int?
        package var text: String
    }

    // MARK: Pairing

    /// The plan's delete/create pairs: per type and provider, those whose
    /// known values agree one to one (`matches`); of what is left, a lone
    /// delete and a lone create of the type (`probably`). A delete or a
    /// create two others could claim is left alone, never guessed.
    package static func pairs(_ plan: TerraformPlan) -> [Pairing] {
        let deletes = plan.resourceChanges.filter { $0.mode == "managed" && $0.action == .delete && isWritable($0.address) }
        let creates = plan.resourceChanges.filter { $0.mode == "managed" && $0.action == .create && !$0.isImport && isWritable($0.address) }
        guard !deletes.isEmpty, !creates.isEmpty else { return [] }
        func key(_ change: TerraformPlan.ResourceChange) -> String { change.type + "\u{0}" + change.provider }
        let byKey = Dictionary(grouping: creates, by: key)
        var pairs: [Pairing] = []
        for (group, groupDeletes) in Dictionary(grouping: deletes, by: key).sorted(by: { $0.key < $1.key }) {
            let groupCreates = byKey[group] ?? []
            guard !groupCreates.isEmpty else { continue }
            // Each delete against each create, bounded: a large plan's
            // hundred of one type is not a rename anybody asked about.
            guard groupDeletes.count * groupCreates.count <= 2_500 else { continue }
            var comparisons: [[Comparison]] = []
            for delete in groupDeletes { comparisons.append(groupCreates.map { compare(before: delete.before, after: $0.after) }) }
            var pairedDeletes = Set<Int>()
            var pairedCreates = Set<Int>()
            for (d, row) in comparisons.enumerated() {
                let matching = row.indices.filter { row[$0].matches }
                guard matching.count == 1, let c = matching.first else { continue }
                // One to one: no other delete matches that create.
                guard comparisons.indices.filter({ comparisons[$0][c].matches }).count == 1 else { continue }
                pairedDeletes.insert(d)
                pairedCreates.insert(c)
                pairs.append(pairing(groupDeletes[d], groupCreates[c], row[c], .matches))
            }
            let leftDeletes = groupDeletes.indices.filter { !pairedDeletes.contains($0) }
            let leftCreates = groupCreates.indices.filter { !pairedCreates.contains($0) }
            if leftDeletes.count == 1, leftCreates.count == 1, pairedDeletes.isEmpty, pairedCreates.isEmpty {
                let d = leftDeletes[0]
                let c = leftCreates[0]
                pairs.append(pairing(groupDeletes[d], groupCreates[c], comparisons[d][c], .probably))
            }
        }
        return pairs.sorted { $0.from < $1.from }
    }

    private static func pairing(
        _ delete: TerraformPlan.ResourceChange, _ create: TerraformPlan.ResourceChange, _ comparison: Comparison, _ confidence: Pairing.Confidence
    ) -> Pairing {
        Pairing(
            from: delete.address, to: create.address, type: delete.type, confidence: confidence, agreeing: comparison.agreeing.sorted(),
            differing: comparison.differing.sorted())
    }

    struct Comparison: Equatable {
        var agreeing: [String] = []
        var differing: [String] = []
        var matches: Bool { !agreeing.isEmpty && differing.isEmpty }
    }

    /// The create's known top-level values against the delete's: a value
    /// that is null, sensitive or unknown anywhere inside, on either side,
    /// is not compared.
    static func compare(before: TerraformValue?, after: TerraformValue?) -> Comparison {
        guard case .object(let old) = before, case .object(let new) = after else { return Comparison() }
        var comparison = Comparison()
        for (name, value) in new where isComparable(value) {
            guard let previous = old[name], isComparable(previous) else { continue }
            if previous == value { comparison.agreeing.append(name) } else { comparison.differing.append(name) }
        }
        return comparison
    }

    private static func isComparable(_ value: TerraformValue) -> Bool {
        switch value {
        case .null, .sensitive, .unknown: false
        case .bool, .number, .string: true
        case .list(let items): items.allSatisfy(isComparable)
        case .object(let fields): fields.values.allSatisfy(isComparable)
        }
    }

    /// The deletes a `removed` block can keep in the cloud: a root-module
    /// resource whose block is gone from the configuration, not taken by a
    /// pairing. Its address without instance keys — `removed` takes none.
    package static func removable(_ plan: TerraformPlan, paired: [Pairing] = []) -> [String: String] {
        let taken = Set(paired.map(\.from))
        var removable: [String: String] = [:]
        for change in plan.resourceChanges
        where change.mode == "managed" && change.action == .delete && change.module == nil && change.reason == "delete_because_no_resource_config"
            && !taken.contains(change.address)
        {
            let bare = "\(change.type).\(change.name)"
            guard isWritable(bare) else { continue }
            removable[change.address] = bare
        }
        return removable
    }

    // MARK: The blocks

    /// `moved { from = … to = … }`, addresses local to the module both
    /// live in (written in that module's code), else whole (written in the
    /// root module's).
    package static func movedBlock(_ pairing: Pairing, module: String?) -> String? {
        let from = local(pairing.from, in: module)
        let to = local(pairing.to, in: module)
        guard let from, let to, isWritable(from), isWritable(to) else { return nil }
        return "moved {\n  from = \(from)\n  to   = \(to)\n}\n"
    }

    /// `removed { from = … lifecycle { destroy = false } }` (Terraform 1.7+).
    package static func removedBlock(_ address: String) -> String? {
        guard isWritable(address), !address.contains("[") else { return nil }
        return "removed {\n  from = \(address)\n\n  lifecycle {\n    destroy = false\n  }\n}\n"
    }

    private static func local(_ address: String, in module: String?) -> String? {
        guard let module else { return address }
        guard address.hasPrefix(module + ".") else { return nil }
        return String(address.dropFirst(module.count + 1))
    }

    /// The module both addresses are in, when it is the same one.
    package static func sharedModule(_ pairing: Pairing) -> String?? {
        let from = TerraformPlanRows.module(of: pairing.from)
        let to = TerraformPlanRows.module(of: pairing.to)
        return from == to ? .some(from) : .none
    }

    /// Where a pairing's `moved` block goes: just above the new block, in
    /// the module both share; else in the root module, above the new
    /// block when it is the root's, or above the `module` call it is
    /// under. Nil when that block isn't found among the root's files.
    package static func movedInsertion(_ pairing: Pairing, blocks: [String: TerraformCauseChain.Location]) -> Insertion? {
        func block(_ address: String) -> TerraformCauseChain.Location? {
            blocks[address.replacingOccurrences(of: #"\[[^\]]*\]"#, with: "", options: .regularExpression)]
        }
        if case .some(let module) = sharedModule(pairing) {
            guard let location = block(pairing.to), let text = movedBlock(pairing, module: module) else { return nil }
            return Insertion(file: location.file, line: location.line, text: text + "\n")
        }
        guard let text = movedBlock(pairing, module: nil) else { return nil }
        let anchor: TerraformCauseChain.Location?
        if TerraformPlanRows.module(of: pairing.to) == nil {
            anchor = block(pairing.to)
        } else {
            // `module.a["k"].module.b.x.y`: the root's call is `module.a`.
            let call = pairing.to.split(separator: ".", maxSplits: 2).prefix(2).joined(separator: ".")
            anchor = block(call)
        }
        guard let anchor else { return nil }
        return Insertion(file: anchor.file, line: anchor.line, text: text + "\n")
    }

    /// Where a `removed` block goes: at the end of the root's `main.tf`,
    /// else of its first file a block was read from.
    package static func removedInsertion(_ address: String, root: String, blocks: [String: TerraformCauseChain.Location]) -> Insertion? {
        guard let text = removedBlock(address) else { return nil }
        let prefix = root.isEmpty ? "" : root + "/"
        let files = Set(blocks.values.map(\.file)).filter { file in
            file.hasPrefix(prefix) && !file.dropFirst(prefix.count).contains("/")
        }
        guard let file = files.first(where: { $0.hasSuffix("/main.tf") || $0 == "main.tf" }) ?? files.sorted().first else { return nil }
        return Insertion(file: file, line: nil, text: "\n" + text)
    }

    /// `text` with the insertion made: above its line (the line's own
    /// indentation untouched), or at the end after a newline of its own.
    package static func inserted(_ insertion: Insertion, into text: String) -> (text: String, line: Int) {
        var lines = text.components(separatedBy: "\n")
        if let line = insertion.line, line >= 1, line <= lines.count {
            let block = insertion.text.hasSuffix("\n") ? String(insertion.text.dropLast()) : insertion.text
            lines.insert(contentsOf: block.components(separatedBy: "\n"), at: line - 1)
            return (lines.joined(separator: "\n"), line)
        }
        let base = text.isEmpty || text.hasSuffix("\n") ? text : text + "\n"
        let start = base.components(separatedBy: "\n").count + (insertion.text.hasPrefix("\n") ? 1 : 0)
        return (base + insertion.text, start)
    }

    /// An address safe to write as HCL: names, and indexes that are
    /// numbers or plain quoted strings — no escape, template or newline.
    package static func isWritable(_ address: String) -> Bool {
        guard (3...512).contains(address.count) else { return false }
        var rest = Substring(address)
        var steps = 0
        while !rest.isEmpty {
            guard let first = rest.first, first.isASCII, first.isLetter || first == "_" else { return false }
            let name = rest.prefix { $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "_" || $0 == "-") }
            rest = rest.dropFirst(name.count)
            steps += 1
            if rest.hasPrefix("[") {
                guard let close = rest.firstIndex(of: "]") else { return false }
                let index = rest[rest.index(after: rest.startIndex)..<close]
                if index.hasPrefix("\"") {
                    guard index.count >= 2, index.hasSuffix("\"") else { return false }
                    let inner = index.dropFirst().dropLast()
                    guard !inner.contains(where: { $0 == "\"" || $0 == "\\" || $0.isNewline || ($0.unicodeScalars.first?.properties.generalCategory == .control) }),
                        !inner.contains("${"), !inner.contains("%{")
                    else { return false }
                } else {
                    guard !index.isEmpty, index.allSatisfy({ $0.isASCII && $0.isNumber }) else { return false }
                }
                rest = rest[rest.index(after: close)...]
            }
            if rest.isEmpty { break }
            guard rest.first == "." else { return false }
            rest = rest.dropFirst()
            guard !rest.isEmpty else { return false }
        }
        return steps >= 2
    }
}
