import Foundation

/// An Obsidian base: a `.base` file — or a ```base block — in Bases' YAML
/// (Obsidian 1.9+; help.obsidian.md/bases/syntax): `filters`, `formulas`,
/// `properties` (display names), `summaries` and `views`, each view with
/// its own `type`, `name`, `filters`, `order`, `sort`, `groupBy`, `limit`
/// and, for cards, `image`, `imageFit`, `imageAspectRatio`, `cardSize`.
/// Read only: Overterm never writes one. Pure — read through `YAMLReader`;
/// what isn't Bases' is left out, a filter that can't be read is kept as
/// its problem rather than guessed.
package struct BaseFile: Equatable, Sendable {
    /// A filter: a statement, or `and`/`or`/`not` over a list of them.
    package indirect enum Filter: Equatable, Sendable {
        case expression(source: String, BaseExpr)
        /// A statement that couldn't be read: the view says so and shows nothing.
        case invalid(source: String, problem: String)
        case and([Filter])
        case or([Filter])
        /// None of them true.
        case not([Filter])
    }

    package enum Direction: String, Equatable, Sendable {
        case ascending = "ASC", descending = "DESC"

        init(_ value: Any?) {
            self = (value as? String)?.uppercased().hasPrefix("DESC") == true ? .descending : .ascending
        }
    }

    package struct Sort: Equatable, Sendable {
        package var property: String
        package var direction: Direction
    }

    package struct View: Equatable, Sendable {
        /// `table`, `cards`, `list`, or another (`kanban`, `map`, a plugin's).
        package var type: String
        package var name: String
        package var filters: Filter?
        /// Property ids (`file.name`, `note.status`, `formula.x`), as written.
        package var order: [String] = []
        package var sort: [Sort] = []
        package var groupBy: Sort?
        package var limit: Int?
        /// Property id → a summary's name (`Average`, `Sum`…).
        package var summaries: [String: String] = [:]
        /// Cards: the property whose value is the cover.
        package var image: String?
        package var imageFit: String?
        package var imageAspectRatio: Double?
        package var cardSize: Double?
    }

    package var filters: Filter?
    /// Name → its expression's text, and the expression read (or why not).
    package var formulas: [String: String] = [:]
    /// Property id → its display name.
    package var displayNames: [String: String] = [:]
    /// The base's own summary formulas, by name.
    package var customSummaries: [String: String] = [:]
    package var views: [View] = []

    /// A base bigger than this isn't read.
    package static let readLimit = 1 << 20
    /// Views past this many aren't read.
    package static let viewLimit = 32

    package struct Problem: LocalizedError, Equatable {
        package let message: String
        package var errorDescription: String? { message }
    }

    package init() {}

    /// The file's text read. An empty file is a base of the vault's files in
    /// one table, as Obsidian makes a new one.
    package static func parse(_ text: String) throws -> BaseFile {
        guard text.utf8.count <= readLimit else { throw Problem(message: "The base is too big to read.") }
        var base = BaseFile()
        // Only comments and blank lines is an empty file, as a new base is.
        let meaningful = text.split(whereSeparator: \.isNewline).contains {
            let line = $0.trimmingCharacters(in: .whitespaces)
            return !line.isEmpty && !line.hasPrefix("#")
        }
        if meaningful {
            guard let parsed = YAMLReader.parse(text) else { throw Problem(message: "The base isn't YAML that can be read.") }
            if parsed is NSNull {
                // Comments only.
            } else {
                guard let root = parsed as? [String: Any] else { throw Problem(message: "A base is a YAML mapping: filters, formulas, properties, views.") }
                base.filters = root["filters"].map(filter)
                for (name, value) in root["formulas"] as? [String: Any] ?? [:] { base.formulas[name] = scalar(value) }
                for (key, value) in root["properties"] as? [String: Any] ?? [:] {
                    if let name = (value as? [String: Any])?["displayName"].map(scalar), !name.isEmpty {
                        base.displayNames[canonical(key)] = name
                    }
                }
                for (name, value) in root["summaries"] as? [String: Any] ?? [:] { base.customSummaries[name] = scalar(value) }
                for raw in (root["views"] as? [Any] ?? []).prefix(viewLimit) {
                    guard let raw = raw as? [String: Any] else { continue }
                    base.views.append(view(raw, index: base.views.count))
                }
            }
        }
        if base.views.isEmpty { base.views = [View(type: "table", name: "Table")] }
        return base
    }

    /// The view `name` names — Obsidian's `![[x.base#View]]` — else the first.
    package func view(named name: String?) -> View? {
        guard let name, !name.isEmpty else { return views.first }
        return views.first { $0.name == name } ?? views.first { $0.name.caseInsensitiveCompare(name) == .orderedSame }
    }

    /// `status` and `note.status` are one property; `file.`, `formula.` and
    /// `this.` keep their prefix.
    package static func canonical(_ id: String) -> String {
        let id = id.trimmingCharacters(in: .whitespaces)
        for prefix in ["note.", "file.", "formula.", "this."] where id.hasPrefix(prefix) { return id }
        return "note." + id
    }

    private static func scalar(_ value: Any) -> String {
        switch value {
        case let string as String: string
        case let number as NSNumber where CFGetTypeID(number) == CFBooleanGetTypeID(): number.boolValue ? "true" : "false"
        case let number as NSNumber: BaseValue.number(number.doubleValue)
        case is NSNull: ""
        default: "\(value)"
        }
    }

    private static func filter(_ value: Any) -> Filter {
        if let object = value as? [String: Any] {
            // One key of and, or, not; anything else isn't a filter.
            func items(_ key: String) -> [Filter]? {
                guard let raw = object[key] else { return nil }
                return (raw as? [Any] ?? [raw]).map(filter)
            }
            if let all = items("and") { return .and(all) }
            if let any = items("or") { return .or(any) }
            if let none = items("not") { return .not(none) }
            return .invalid(source: object.keys.sorted().joined(separator: ", "), problem: "A filter is a statement, or and/or/not over a list.")
        }
        let source: String
        switch value {
        case let string as String: source = string
        case let number as NSNumber where CFGetTypeID(number) == CFBooleanGetTypeID(): source = number.boolValue ? "true" : "false"
        default: return .invalid(source: "\(value)", problem: "A filter is a statement in quotes.")
        }
        do {
            return .expression(source: source, try BaseExpr.parse(source))
        } catch {
            return .invalid(source: source, problem: error.localizedDescription)
        }
    }

    private static func view(_ raw: [String: Any], index: Int) -> View {
        let type = (raw["type"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? "table"
        let fallback = type.prefix(1).uppercased() + type.dropFirst() + (index == 0 ? "" : " \(index + 1)")
        var view = View(type: type, name: (raw["name"]).map(scalar).flatMap { $0.isEmpty ? nil : $0 } ?? fallback)
        view.filters = raw["filters"].map(filter)
        view.order = (raw["order"] as? [Any] ?? []).map(scalar).filter { !$0.isEmpty }
        // Obsidian writes a view's sorts as `sort: [{property, direction}]`.
        for entry in raw["sort"] as? [Any] ?? [] {
            if let entry = entry as? [String: Any], let property = entry["property"].map(scalar), !property.isEmpty {
                view.sort.append(Sort(property: property, direction: Direction(entry["direction"])))
            } else if let property = entry as? String, !property.isEmpty {
                view.sort.append(Sort(property: property, direction: .ascending))
            }
        }
        if let group = raw["groupBy"] as? [String: Any], let property = group["property"].map(scalar), !property.isEmpty {
            view.groupBy = Sort(property: property, direction: Direction(group["direction"]))
        } else if let property = raw["groupBy"] as? String, !property.isEmpty {
            view.groupBy = Sort(property: property, direction: .ascending)
        }
        if let limit = raw["limit"] as? NSNumber, limit.doubleValue.isFinite, limit.doubleValue >= 0 {
            view.limit = limit.doubleValue >= 1e9 ? 1_000_000_000 : limit.intValue
        }
        for (key, value) in raw["summaries"] as? [String: Any] ?? [:] { view.summaries[key] = scalar(value) }
        view.image = (raw["image"] as? String).flatMap { $0.isEmpty ? nil : $0 }
        view.imageFit = (raw["imageFit"] as? String).flatMap { ["cover", "contain"].contains($0) ? $0 : nil }
        if let ratio = raw["imageAspectRatio"] as? NSNumber, ratio.doubleValue.isFinite, ratio.doubleValue > 0 {
            view.imageAspectRatio = min(ratio.doubleValue, 10)
        }
        if let size = raw["cardSize"] as? NSNumber, size.doubleValue.isFinite, size.doubleValue > 0 {
            view.cardSize = min(max(size.doubleValue, 80), 1_000)
        }
        return view
    }

    // MARK: Blocks in a note

    /// The ```base fences of a note's body: each one's line (zero-based, in
    /// `body`) and its text — another fence skipped whole.
    package static func blocks(in body: String) -> [(line: Int, source: String)] {
        let lines = body.components(separatedBy: "\n")
        var found: [(line: Int, source: String)] = []
        var index = 0
        while index < lines.count {
            let trimmed = lines[index].trimmingCharacters(in: .whitespaces)
            let fence = trimmed.prefix { $0 == "`" || $0 == "~" }
            guard fence.count >= 3, Set(fence).count == 1 else {
                index += 1
                continue
            }
            // Closed by a line of the same character, at least as long, and nothing else.
            func closes(_ line: String) -> Bool {
                let line = line.trimmingCharacters(in: .whitespaces)
                return line.count >= fence.count && line.allSatisfy { $0 == fence.first }
            }
            var end = index + 1
            while end < lines.count, !closes(lines[end]) { end += 1 }
            let info = trimmed.dropFirst(fence.count).trimmingCharacters(in: .whitespaces).lowercased()
            if info == "base" { found.append((index, lines[(index + 1)..<min(end, lines.count)].joined(separator: "\n"))) }
            index = end + 1
        }
        return found
    }
}
