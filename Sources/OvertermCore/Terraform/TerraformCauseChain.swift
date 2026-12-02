import Foundation

/// Why a resource is replaced, down to the line this branch changed
/// (analysis 3.1): `replace_paths` names the forcing attribute;
/// `configuration…expressions.<attr>.references` what it reads; a variable
/// resolves to the var file line that sets it (the last one a run loads
/// wins) or its default, a local to its line; the diff's added lines say
/// which of those this branch changed. Replace and delete rows only — the
/// floor. Pure.
///
/// ```
/// ± random_pet.acme   replaced
///     ← prefix                 (replace_paths)
///     ← var.acme_name          (references)
///     ← envs/acme-prod.tfvars:3   changed in this branch
/// ```
package enum TerraformCauseChain {
    /// A line of a file, relative to the checkout (the diff's spelling).
    package struct Location: Equatable, Hashable, Sendable {
        package var file: String
        package var line: Int
        package var said: String { "\(file):\(line)" }
    }

    /// Where a root's variables and locals get their values, read from its
    /// files by `make`.
    package struct Sources: Equatable, Sendable {
        /// A variable's `default` line (its block's when it has none).
        package var defaults: [String: Location] = [:]
        /// The line of the var file that sets it last, in the run's order.
        package var assignments: [String: Location] = [:]
        package var locals: [String: Location] = [:]
        /// Resources and modules by address: their block's first line.
        package var blocks: [String: Location] = [:]
        /// The same blocks' last lines (their closing brace's): what a lint
        /// finding's line is joined to a resource by (TF-N2).
        package var blockEnds: [String: Int] = [:]

        package init(
            defaults: [String: Location] = [:], assignments: [String: Location] = [:], locals: [String: Location] = [:], blocks: [String: Location] = [:],
            blockEnds: [String: Int] = [:]
        ) {
            self.defaults = defaults
            self.assignments = assignments
            self.locals = locals
            self.blocks = blocks
            self.blockEnds = blockEnds
        }

        /// From the root's `.tf` files and the var files the run loads, in
        /// the order it loads them (`terraform.tfvars`, `*.auto.tfvars`
        /// alphabetically, then each `-var-file`): paths relative to the checkout.
        package static func make(config: [(path: String, text: String)], varFiles: [(path: String, text: String)]) -> Sources {
            var sources = Sources()
            for file in config {
                let text = file.text as NSString
                for block in TerraformBlocks.scan(file.text).blocks {
                    switch block.type {
                    case "variable":
                        guard let name = block.labels.first else { continue }
                        let range = block.attributes.first { $0.name == "default" }?.nameRange ?? block.nameRange
                        sources.defaults[name] = Location(file: file.path, line: line(of: range.location, in: text))
                    case "locals":
                        for attribute in block.attributes {
                            sources.locals[attribute.name] = Location(file: file.path, line: line(of: attribute.nameRange.location, in: text))
                        }
                    default:
                        if let address = TerraformConfigIndex.address(of: block), block.type == "resource" || block.type == "module" || block.type == "data" {
                            sources.blocks[address] = Location(file: file.path, line: line(of: block.range.location, in: text))
                            sources.blockEnds[address] = line(of: max(block.range.location, NSMaxRange(block.range) - 1), in: text)
                        }
                    }
                }
            }
            for file in varFiles where !file.path.hasSuffix(".json") {
                let text = file.text as NSString
                for attribute in TerraformBlocks.scan(file.text).attributes {
                    sources.assignments[attribute.name] = Location(file: file.path, line: line(of: attribute.nameRange.location, in: text))
                }
            }
            return sources
        }

        package static func line(of offset: Int, in text: NSString) -> Int {
            var line = 1
            var index = 0
            let end = min(offset, text.length)
            while index < end {
                if text.character(at: index) == 0x0A { line += 1 }
                index += 1
            }
            return line
        }
    }

    /// One step of a chain.
    package struct Link: Equatable, Sendable {
        package var text: String
        /// What it says comes from: kind of step.
        package var kind: Kind
        package var location: Location?
        /// This branch changed that line.
        package var changed = false

        package enum Kind: String, Sendable { case attribute, reference, line, reason }
    }

    package static let maxPaths = 3
    package static let maxReferences = 3

    /// The chain of `change`: its forcing attributes, what each reads, the
    /// lines those come from, `changed` the diff's added lines by file.
    package static func chain(
        for change: TerraformPlan.ResourceChange, plan: TerraformPlan, sources: Sources, changed: [String: Set<Int>]
    ) -> [Link] {
        guard change.action == .replace || change.action == .delete || change.action == .forget else { return [] }
        var links: [Link] = []
        let address = TerraformPlanText.configAddress(change)
        for path in change.replacePaths.prefix(maxPaths) {
            let attribute = path.first ?? "?"
            links.append(Link(text: path.joined(separator: "."), kind: .attribute))
            for reference in (plan.references[address]?[attribute] ?? []).prefix(maxReferences) {
                links.append(Link(text: reference, kind: .reference))
                if let location = location(of: reference, in: sources) {
                    links.append(Link(text: location.said, kind: .line, location: location, changed: changed[location.file]?.contains(location.line) == true))
                }
            }
        }
        if links.isEmpty, let reason = change.reason, let words = TerraformPlanText.reasonWords[reason] {
            links.append(Link(text: words, kind: .reason))
        }
        return links
    }

    /// Where a reference's value comes from: `var.x` the var file line that
    /// sets it, else its default; `local.x` its line. Others (a resource's
    /// attribute) have none here.
    package static func location(of reference: String, in sources: Sources) -> Location? {
        let parts = reference.split(separator: ".").map(String.init)
        guard parts.count >= 2 else { return nil }
        let name = parts[1].split(separator: "[").first.map(String.init) ?? parts[1]
        switch parts[0] {
        case "var": return sources.assignments[name] ?? sources.defaults[name]
        case "local": return sources.locals[name]
        default: return nil
        }
    }

    /// The chain as one line: `← length ← var.acme_db_length ← envs/prod/prod.tfvars:7  changed in this branch`.
    package static func said(_ links: [Link]) -> String {
        links.map { "← " + $0.text + ($0.changed ? "  changed in this branch" : "") }.joined(separator: " ")
    }

    /// Every replace's, delete's and forget's chain over the whole plan,
    /// by address — whatever the list's filter leaves.
    package static func chains(plan: TerraformPlan, sources: Sources, changed: [String: Set<Int>]) -> [String: [Link]] {
        var chains: [String: [Link]] = [:]
        for change in plan.resourceChanges where change.isRisky {
            let links = chain(for: change, plan: plan, sources: sources, changed: changed)
            if !links.isEmpty { chains[change.address] = links }
        }
        return chains
    }

    // MARK: By file and line (TF-G2)

    /// A plan row a line leads to: the resource and what happens to it.
    package struct Caused: Equatable, Hashable, Sendable {
        package var address: String
        package var action: TerraformPlan.Action
    }

    /// The other way round: each line this branch changed that a chain
    /// ends at, by file and line, and the rows it leads to — what the
    /// changes pane marks its hunks with. Addresses in the plan's order.
    package static func causedByChangedLines(plan: TerraformPlan, chains: [String: [Link]]) -> [String: [Int: [Caused]]] {
        var lines: [String: [Int: [Caused]]] = [:]
        for change in plan.resourceChanges where change.isRisky {
            for link in chains[change.address] ?? [] where link.changed {
                guard let location = link.location else { continue }
                let caused = Caused(address: change.address, action: change.action)
                if lines[location.file]?[location.line]?.contains(caused) != true {
                    lines[location.file, default: [:]][location.line, default: []].append(caused)
                }
            }
        }
        return lines
    }

    /// The filter's `line:` word: `line:<file>`, `line:<file>:<n>` or
    /// `line:<file>:<n>-<m>` — the rows whose chain goes through such a
    /// line, the file a part of the path as the other words are.
    package struct LineQuery: Equatable, Sendable {
        package var file: String
        package var lines: ClosedRange<Int>?

        package init(file: String, lines: ClosedRange<Int>? = nil) {
            self.file = file.lowercased()
            self.lines = lines
        }

        /// From the word's value (after `line:`); nil when there is no file.
        package init?(_ value: String) {
            var file = value
            var lines: ClosedRange<Int>?
            if let colon = value.lastIndex(of: ":") {
                let tail = value[value.index(after: colon)...]
                let ends = tail.split(separator: "-", omittingEmptySubsequences: false).map { Int($0) }
                if ends.count == 1, let line = ends[0] {
                    lines = line...line
                } else if ends.count == 2, let low = ends[0], let high = ends[1], low <= high {
                    lines = low...high
                }
                if lines != nil { file = String(value[..<colon]) }
            }
            guard !file.isEmpty else { return nil }
            self.init(file: file, lines: lines)
        }

        /// What the changes pane's mark puts in the filter.
        package static func word(file: String, lines: ClosedRange<Int>) -> String {
            "line:" + file + ":" + (lines.count == 1 ? "\(lines.lowerBound)" : "\(lines.lowerBound)-\(lines.upperBound)")
        }

        package func matches(_ location: Location) -> Bool {
            guard location.file.lowercased().contains(file) else { return false }
            return lines?.contains(location.line) ?? true
        }

        /// A chain goes through such a line.
        package func matches(_ links: [Link]) -> Bool {
            links.contains { link in link.location.map(matches) ?? false }
        }
    }

    /// Every replace's and delete's chain, said, by address: Copy
    /// summary's, the plan view's and an agent's (`tf_plan_summary`,
    /// `tf_run_status`) alike — over the whole plan, whatever is filtered.
    package static func texts(plan: TerraformPlan, sources: Sources, changed: [String: Set<Int>]) -> [String: String] {
        chains(plan: plan, sources: sources, changed: changed).mapValues(said)
    }
}
