import Foundation

/// One view of a base run over the vault: the files its filters (the
/// base's and the view's, together) keep, sorted, cut to its `limit`,
/// grouped, each row's cells for its `order` — and what couldn't be run,
/// said. Pure.
package struct BaseTable: Equatable, Sendable {
    package struct Column: Equatable, Sendable {
        package var id: String
        package var title: String
    }

    /// A cell's piece: text, and the vault file it opens, if any.
    package struct Part: Equatable, Sendable {
        package var text: String
        package var path: String?
    }

    package enum SortKey: Equatable, Sendable {
        case none
        case number(Double)
        case text(String)
    }

    package enum State: String, Equatable, Sendable { case value, error, unsupported }

    package struct Cell: Equatable, Sendable {
        package var parts: [Part]
        package var sort: SortKey
        package var state: State = .value
        package var text: String { parts.map(\.text).joined(separator: ", ") }
    }

    package struct Cover: Equatable, Sendable {
        /// A vault image's path, a colour (`#rrggbb`), or a remote address (not loaded).
        package var image: String?
        package var color: String?
        package var remote: String?
    }

    package struct Row: Equatable, Sendable {
        package var path: String
        package var cells: [Cell]
        package var cover: Cover?
    }

    package struct Group: Equatable, Sendable {
        /// Nil: the view isn't grouped. "" : the rows without the value.
        package var title: String?
        package var rows: [Row]
    }

    package var name: String
    /// As written (`kanban`), and what is drawn (`table`, `cards`, `list`).
    package var type: String
    package var drawnAs: String
    package var columns: [Column] = []
    package var groups: [Group] = []
    /// Summaries under the columns, by column; nil where none.
    package var summaries: [String?] = []
    /// Files the filters kept, before the limit and the cap.
    package var matched = 0
    /// Why no rows are shown — a filter that can't be read or run.
    package var error: String?
    /// What wasn't run or drawn as written, said once each.
    package var notices: [String] = []
    /// Cards: their width, the cover's fit and height.
    package var cardSize: Double?
    package var imageFit: String?
    package var imageAspectRatio: Double?

    package var rows: [Row] { groups.flatMap(\.rows) }
}

package enum BaseQuery {
    /// Rows a view shows at most, whatever its limit.
    package static let maxRows = 1_000
    package static let drawn: Set<String> = ["table", "cards", "list"]
    /// The summaries Obsidian offers on a column.
    package static let summaryNames: Set<String> = [
        "Average", "Min", "Max", "Sum", "Range", "Median", "Stddev", "Earliest", "Latest", "Checked", "Unchecked", "Empty", "Filled", "Unique",
    ]

    /// `view` of `base` over `index`. `this` is the file the base shows in;
    /// `shows`, which files may be rows or named (an agent's open folders).
    package static func run(
        _ base: BaseFile, view: BaseFile.View, index: NotesIndex, this: String?, now: Date = Date(),
        shows: @escaping (String) -> Bool = { _ in true }, rowCap: Int = maxRows
    ) -> BaseTable {
        let evaluator = BaseEvaluator(index: index, this: this, now: now, formulas: base.formulas, shows: shows)
        var table = BaseTable(name: view.name, type: view.type, drawnAs: drawn.contains(view.type) ? view.type : "table")
        if table.drawnAs != view.type {
            table.notices.append("\(view.type.prefix(1).uppercased() + view.type.dropFirst()) views aren't drawn here: its rows are shown as a table.")
        }
        table.cardSize = view.cardSize
        table.imageFit = view.imageFit
        table.imageAspectRatio = view.imageAspectRatio
        let order = view.order.isEmpty ? ["file.name"] : view.order
        table.columns = order.map { BaseTable.Column(id: $0, title: title(of: $0, in: base)) }

        // A statement that can't be read: nothing shown, rather than every file.
        let filters = [base.filters, view.filters].compactMap { $0 }
        if let problem = filters.lazy.compactMap(invalid).first {
            table.error = problem
            return table
        }

        var kept: [String] = []
        var rowErrors: [String: Int] = [:]
        let files = index.resolver.files.sorted { $0.localizedStandardCompare($1) == .orderedAscending }
        for path in files where shows(path) {
            let verdict = Result { () throws(BaseFailure) -> Bool in
                for filter in filters where !(try matches(filter, evaluator, path)) { return false }
                return true
            }
            switch verdict {
            case .success(true): kept.append(path)
            case .success(false): break
            case .failure(.unsupported(let name)):
                table.error = "This view's filter uses \(name), which isn't supported here — no rows are shown rather than wrong ones."
                return table
            case .failure(.invalid(let message)):
                rowErrors[message, default: 0] += 1
            }
        }
        for (message, count) in rowErrors.sorted(by: { $0.key < $1.key }) {
            table.notices.append("The filter couldn't be run on \(count) \(count == 1 ? "file" : "files"), left out: \(message)")
        }
        table.matched = kept.count

        func value(_ id: String, _ path: String) -> Result<BaseValue, BaseFailure> {
            Result { () throws(BaseFailure) -> BaseValue in try cellValue(id, path, evaluator) }
        }
        func sortValue(_ id: String, _ path: String) -> BaseValue { (try? value(id, path).get()) ?? .null }

        if !view.sort.isEmpty {
            // Each key read once a row.
            var keys: [String: [BaseValue]] = [:]
            for path in kept { keys[path] = view.sort.map { sortValue($0.property, path) } }
            kept.sort { a, b in
                for (i, sort) in view.sort.enumerated() {
                    let x = keys[a]![i]
                    let y = keys[b]![i]
                    if x.isEmpty != y.isEmpty { return y.isEmpty }
                    let order = evaluator.sortOrder(x, y)
                    if order == .orderedSame { continue }
                    return sort.direction == .ascending ? order == .orderedAscending : order == .orderedDescending
                }
                return a.localizedStandardCompare(b) == .orderedAscending
            }
        }
        let limit = min(view.limit ?? Int.max, rowCap)
        if kept.count > limit {
            if view.limit == nil || view.limit! > rowCap {
                table.notices.append("The first \(rowCap) of \(kept.count) are shown.")
            }
            kept = Array(kept.prefix(limit))
        }

        var rows: [BaseTable.Row] = []
        for path in kept {
            var cells: [BaseTable.Cell] = []
            for column in table.columns {
                var made = cell(value(column.id, path), evaluator)
                // A file's name is the file, to open — as Obsidian's column is.
                if ["file.name", "file.basename", "file.path"].contains(column.id), made.state == .value {
                    made.parts = made.parts.map { BaseTable.Part(text: $0.text, path: path) }
                }
                cells.append(made)
            }
            var row = BaseTable.Row(path: path, cells: cells)
            if table.drawnAs == "cards", let image = view.image {
                row.cover = cover(sortValue(image, path), from: path, index: index, shows: shows)
            }
            rows.append(row)
        }

        if let group = view.groupBy {
            var keyed: [(BaseValue, BaseTable.Row)] = rows.map { (sortValue(group.property, $0.path), $0) }
            // Stable: within a group the rows keep the view's sort.
            keyed = keyed.enumerated().sorted { a, b in
                let (x, y) = (a.element.0, b.element.0)
                if x.isEmpty != y.isEmpty { return y.isEmpty }
                let order = evaluator.sortOrder(x, y)
                if order == .orderedSame || x.isEmpty { return a.offset < b.offset }
                return group.direction == .ascending ? order == .orderedAscending : order == .orderedDescending
            }.map(\.element)
            for (key, row) in keyed {
                let title = key.display
                if let last = table.groups.last, last.title == title {
                    table.groups[table.groups.count - 1].rows.append(row)
                } else {
                    table.groups.append(BaseTable.Group(title: title, rows: [row]))
                }
            }
        } else {
            table.groups = [BaseTable.Group(title: nil, rows: rows)]
        }

        if !view.summaries.isEmpty {
            let wanted = Dictionary(view.summaries.map { (BaseFile.canonical($0.key), $0.value) }, uniquingKeysWith: { first, _ in first })
            table.summaries = table.columns.map { column in
                guard let name = wanted[BaseFile.canonical(column.id)] else { return nil }
                guard summaryNames.contains(name) else {
                    table.notices.append("The summary “\(name)” isn't supported here.")
                    return "not supported here"
                }
                return summary(name, kept.map { sortValue(column.id, $0) }, evaluator)
            }
        }
        if !evaluator.unsupported.isEmpty {
            table.notices.append("Not supported here: \(evaluator.unsupported.sorted().joined(separator: ", ")) — the cells that use it say so.")
        }
        return table
    }

    /// Every view of `base`.
    package static func runAll(
        _ base: BaseFile, index: NotesIndex, this: String?, now: Date = Date(), shows: @escaping (String) -> Bool = { _ in true }
    ) -> [BaseTable] {
        base.views.map { run(base, view: $0, index: index, this: this, now: now, shows: shows) }
    }

    /// A column's heading: the base's display name, else the id as Obsidian
    /// writes it — a note property without `note.`.
    package static func title(of id: String, in base: BaseFile) -> String {
        if let name = base.displayNames[BaseFile.canonical(id)] { return name }
        if id.hasPrefix("note.") { return String(id.dropFirst(5)) }
        if id.hasPrefix("formula.") { return String(id.dropFirst(8)) }
        return id
    }

    private static func invalid(_ filter: BaseFile.Filter) -> String? {
        switch filter {
        case .expression: return nil
        case .invalid(let source, let problem): return "The filter “\(source)” can't be read: \(problem)"
        case .and(let all), .or(let all), .not(let all): return all.lazy.compactMap(invalid).first
        }
    }

    private static func matches(_ filter: BaseFile.Filter, _ evaluator: BaseEvaluator, _ path: String) throws(BaseFailure) -> Bool {
        switch filter {
        case .expression(_, let expression): return try evaluator.evaluate(expression, .init(path: path)).isTruthy
        case .invalid(_, let problem): throw .invalid(problem)
        case .and(let all):
            for item in all where !(try matches(item, evaluator, path)) { return false }
            return true
        case .or(let any):
            for item in any where try matches(item, evaluator, path) { return true }
            return false
        case .not(let none):
            for item in none where try matches(item, evaluator, path) { return false }
            return true
        }
    }

    /// A property id's value for a row: `file.x`, `formula.x`, `note.x`, `x`.
    private static func cellValue(_ id: String, _ path: String, _ evaluator: BaseEvaluator) throws(BaseFailure) -> BaseValue {
        let scope = BaseEvaluator.Scope(path: path)
        if id.hasPrefix("file.") { return evaluator.field(String(id.dropFirst(5)), of: path) }
        if id.hasPrefix("formula.") { return try evaluator.formula(String(id.dropFirst(8)), scope) }
        if id.hasPrefix("note.") { return evaluator.property(String(id.dropFirst(5)), of: path) }
        if id.hasPrefix("this."), let this = evaluator.this { return evaluator.field(String(id.dropFirst(5)), of: this) }
        return evaluator.property(id, of: path)
    }

    private static func cell(_ result: Result<BaseValue, BaseFailure>, _ evaluator: BaseEvaluator) -> BaseTable.Cell {
        switch result {
        case .failure(.unsupported(let name)):
            return BaseTable.Cell(parts: [.init(text: "not supported here: \(name)")], sort: .none, state: .unsupported)
        case .failure(.invalid(let message)):
            return BaseTable.Cell(parts: [.init(text: "Error: \(message)")], sort: .none, state: .error)
        case .success(let value):
            return BaseTable.Cell(parts: parts(value), sort: sortKey(value))
        }
    }

    private static func parts(_ value: BaseValue) -> [BaseTable.Part] {
        switch value {
        case .null: return []
        case .link(let path, _, _): return [.init(text: value.display, path: path)]
        case .file(let path): return [.init(text: value.display, path: path)]
        case .list(let items): return items.flatMap(parts)
        default: return [.init(text: value.display)]
        }
    }

    private static func sortKey(_ value: BaseValue) -> BaseTable.SortKey {
        switch value {
        case .null: return .none
        case .number(let n): return .number(n)
        case .bool(let b): return .number(b ? 1 : 0)
        case .date(let date, _): return .number(date.timeIntervalSince1970)
        case .duration(let months, let seconds): return .number(Double(months) * 2_629_746 + seconds)
        case .list(let items) where items.isEmpty: return .none
        case .string(let s) where s.isEmpty: return .none
        default: return .text(value.display)
        }
    }

    /// A card's cover: a vault image a link or path names, a colour, or a
    /// remote address — shown as one, never loaded.
    private static func cover(_ value: BaseValue, from path: String, index: NotesIndex, shows: (String) -> Bool) -> BaseTable.Cover? {
        func image(_ resolved: String?) -> BaseTable.Cover? {
            guard let resolved, shows(resolved), NoteItem.Kind(URL(fileURLWithPath: resolved)) == .image else { return nil }
            return BaseTable.Cover(image: resolved)
        }
        switch value {
        case .link(let resolved, _, _): return image(resolved)
        case .file(let resolved): return image(resolved)
        case .list(let items): return items.first.flatMap { cover($0, from: path, index: index, shows: shows) }
        case .string(let text):
            let text = text.trimmingCharacters(in: .whitespaces)
            if let color = CanvasFile.color(text), color.hasPrefix("#") { return BaseTable.Cover(color: color) }
            if text.lowercased().hasPrefix("http://") || text.lowercased().hasPrefix("https://") { return BaseTable.Cover(remote: text) }
            var inner = text
            if inner.hasPrefix("![["), inner.hasSuffix("]]") { inner = String(inner.dropFirst(3).dropLast(2)) }
            if inner.hasPrefix("[["), inner.hasSuffix("]]") { inner = String(inner.dropFirst(2).dropLast(2)) }
            if let bar = inner.firstIndex(of: "|") { inner = String(inner[..<bar]) }
            return image(index.resolver.resolve(inner, from: path))
        default: return nil
        }
    }

    private static func summary(_ name: String, _ values: [BaseValue], _ evaluator: BaseEvaluator) -> String {
        let numbers = values.compactMap { value -> Double? in if case .number(let n) = value { return n } else { return nil } }
        let dates = values.compactMap { value -> Date? in if case .date(let d, _) = value { return d } else { return nil } }
        func show(_ n: Double?) -> String { n.map(BaseValue.number) ?? "" }
        func day(_ d: Date?) -> String { d.map { BaseValue.date($0, time: true).display } ?? "" }
        switch name {
        case "Sum": return show(numbers.isEmpty ? nil : numbers.reduce(0, +))
        case "Average": return show(numbers.isEmpty ? nil : (numbers.reduce(0, +) / Double(numbers.count) * 1000).rounded() / 1000)
        case "Min": return show(numbers.min())
        case "Max": return show(numbers.max())
        case "Range":
            if !dates.isEmpty, let first = dates.min(), let last = dates.max() {
                return BaseValue.duration(months: 0, seconds: last.timeIntervalSince(first)).display
            }
            return show(numbers.isEmpty ? nil : numbers.max()! - numbers.min()!)
        case "Median":
            let sorted = numbers.sorted()
            guard !sorted.isEmpty else { return "" }
            let middle = sorted.count / 2
            return show(sorted.count % 2 == 1 ? sorted[middle] : (sorted[middle - 1] + sorted[middle]) / 2)
        case "Stddev":
            guard numbers.count > 1 else { return "" }
            let mean = numbers.reduce(0, +) / Double(numbers.count)
            let variance = numbers.map { ($0 - mean) * ($0 - mean) }.reduce(0, +) / Double(numbers.count)
            return show((variance.squareRoot() * 1000).rounded() / 1000)
        case "Earliest": return day(dates.min())
        case "Latest": return day(dates.max())
        case "Checked": return "\(values.filter { $0 == .bool(true) }.count)"
        case "Unchecked": return "\(values.filter { $0 == .bool(false) }.count)"
        case "Empty": return "\(values.filter(\.isEmpty).count)"
        case "Filled": return "\(values.filter { !$0.isEmpty }.count)"
        default:
            var unique: [BaseValue] = []
            for value in values where !value.isEmpty && !unique.contains(where: { evaluator.equal($0, value) }) { unique.append(value) }
            return "\(unique.count)"
        }
    }

    // MARK: Text

    /// A view as an agent reads it: its name, columns, then a line a row —
    /// `path | column: value…` — every value masked as a note's words are.
    package static func text(_ table: BaseTable, base path: String) -> String {
        var out = "# \(path) — \(table.name) (\(table.type))\n"
        if let error = table.error { return out + "\n" + error }
        let shown = table.rows.count
        out += "\(shown) of \(table.matched) \(table.matched == 1 ? "file" : "files") shown. Columns: \(table.columns.map(\.title).joined(separator: ", "))\n"
        for notice in table.notices { out += "Note: \(notice)\n" }
        for group in table.groups {
            if let title = group.title { out += "\n## \(title.isEmpty ? "(none)" : title)\n" }
            for row in group.rows {
                let cells = zip(table.columns, row.cells).map { "\($0.title): \($1.text)" }
                out += "- \(row.path) | " + NoteAddition.masked(cells.joined(separator: " | ")) + "\n"
            }
        }
        return out
    }
}
