import Combine
import Foundation

/// What a console's results are browsed with: each one's filter bar and the
/// sort its header asked for, and how a table's columns are laid out —
/// hidden, moved, widened — kept for that table while the console is open.
/// Nothing of it is on disk; the statement in the console is what is kept.
@MainActor
package final class ResultBrowse: ObservableObject {
    /// One result's bar.
    package struct Bar: Equatable {
        /// Asked for, though its statement has no WHERE.
        package var open = false
        /// What is typed and not run; nil: the statement's own.
        package var draft: String?
        /// Why the filter or the sort wasn't run, or the server's error.
        package var error: String?
        /// The column a header click put first in ORDER BY: the next click's to replace.
        var headerSort: String?
        /// The statement's earlier forms, newest first: Undo may have put one back.
        var earlier: [String] = []
    }

    /// Where the keyboard is asked to go; the view that has it answers.
    package enum Focus: Equatable { case filter, record, grid, search }

    @Published package internal(set) var bars: [UUID: Bar] = [:]
    /// The columns hidden, by table (`key`).
    @Published package private(set) var hidden: [String: Set<String>] = [:]
    /// The selected row beside the grid, as a record.
    @Published package var inspecting = false
    @Published package var listingColumns = false
    /// Asked and not answered yet.
    @Published package private(set) var focus: Focus?
    /// The column the record's ↩ goes to in the grid.
    @Published package private(set) var reveal: Int?
    /// Why the last key did nothing, until the next one.
    @Published package var said: String?
    /// The columns' widths and order. Not published: the grid that shows them made them.
    private var widths: [String: [String: Double]] = [:]
    private var orders: [String: [String]] = [:]
    private var parsed: [UUID: (statement: String, browse: TableBrowse?)] = [:]

    package init() {}

    package func ask(_ place: Focus) { focus = place }

    package func go(to column: Int) {
        reveal = column
        focus = .grid
    }

    /// Whether `place` was asked for — answered once, after this turn: a
    /// view asks while it is drawn, and drawing publishes nothing.
    func takes(_ place: Focus) -> Bool {
        guard focus == place else { return false }
        Task { @MainActor in
            if self.focus == place { self.focus = nil }
            if place == .grid { self.reveal = nil }
        }
        return true
    }

    /// The run's statement read, once for each form of it.
    func read(_ run: SQLConsole.Run, dialect: SQLDialect) -> TableBrowse? {
        let statement = run.written ?? run.sql
        if let known = parsed[run.id], known.statement == statement { return known.browse }
        let browse = TableBrowse.parse(statement, dialect: dialect)
        parsed[run.id] = (statement, browse)
        return browse
    }

    func forget(_ run: UUID) {
        bars[run] = nil
        parsed[run] = nil
        let key = run.uuidString
        if hidden[key] != nil { hidden[key] = nil }
        widths[key] = nil
        orders[key] = nil
    }

    // MARK: Columns

    /// A result's columns by a name each: a second `id` is `id#2`. Pure.
    package nonisolated static func names(_ columns: [String]) -> [String] {
        var seen: [String: Int] = [:]
        return columns.map { column in
            seen[column, default: 0] += 1
            return seen[column] == 1 ? column : "\(column)#\(seen[column] ?? 0)"
        }
    }

    /// The columns on screen, as indexes into the result's own, in the
    /// order they are shown in. Never none: a grid of nothing says nothing.
    package func shown(_ columns: [String], key: String) -> [Int] {
        let names = Self.names(columns)
        let hidden = hidden[key] ?? []
        let ordered = order(columns, key: key)
        let shown = ordered.filter { !hidden.contains(names[$0]) }
        return shown.isEmpty ? ordered : shown
    }

    /// Every column in the order shown, those not placed yet after the placed ones.
    func order(_ columns: [String], key: String) -> [Int] {
        guard let kept = orders[key] else { return Array(columns.indices) }
        let names = Self.names(columns)
        let placed = kept.compactMap { names.firstIndex(of: $0) }
        return placed + columns.indices.filter { !placed.contains($0) }
    }

    /// Hides or shows a column — the last one showing stays. False when it can't.
    @discardableResult
    package func setHidden(_ hide: Bool, _ index: Int, of columns: [String], key: String) -> Bool {
        guard let name = Self.names(columns)[safe: index] else { return false }
        if hide {
            let shown = shown(columns, key: key)
            guard shown.count > 1 || !shown.contains(index) else {
                said = "The last column stays."
                return false
            }
            hidden[key, default: []].insert(name)
        } else {
            hidden[key]?.remove(name)
            if hidden[key]?.isEmpty == true { hidden[key] = nil }
        }
        return true
    }

    package func showAll(key: String) { hidden[key] = nil }

    func width(_ name: String, key: String) -> Double? { widths[key]?[name] }
    func keep(width: Double, of name: String, key: String) { widths[key, default: [:]][name] = width }
    func keep(order: [String], key: String) { orders[key] = order }
}

extension QueryResult {
    /// Only these columns, in this order, each with its type — what is
    /// copied, saved and handed to an agent is what is shown. Pure.
    package func only(_ indexes: [Int]) -> QueryResult {
        guard indexes != Array(columns.indices) else { return self }
        var out = self
        out.columns = indexes.map { columns[$0] }
        if types.count == columns.count { out.types = indexes.map { types[$0] } }
        out.rows = rows.map { row in indexes.map { row[safe: $0] ?? nil } }
        return out
    }
}
