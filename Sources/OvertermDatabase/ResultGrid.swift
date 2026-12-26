import AppKit
import SwiftUI

/// A result's rows in a grid: NSTableView, because a SwiftUI list of a few
/// thousand rows and dozens of columns isn't one that scrolls. Columns are
/// made from the result; a header click sorts — on the server where the
/// console can write its statement again (`SQLConsole.browsed`), else the
/// rows fetched; ⌘C copies the selected rows as tab-separated text, the menu
/// in the other formats — the columns shown, in their order on screen.
///
/// With an editor whose rows can be edited (`ResultEditor`), a cell is
/// edited in place (a double-click; a value of several lines in a sheet),
/// rows are added, duplicated, deleted — each change marked until it is
/// saved or discarded: an edited cell tinted, a deleted row struck through,
/// a new row green, its unset cells DEFAULT.
package struct ResultGrid: NSViewRepresentable {
    package let result: QueryResult
    package let theme: ChromeTheme
    /// Where INSERT statements are written into, for Copy as INSERT.
    package let table: String
    /// The rows' editor; nil, or not editable: the grid only reads.
    package var editor: ResultEditor? = nil
    /// The editor's pending changes and state, so a change redraws the grid.
    package var edits: PendingEdits? = nil
    package var editable: EditableResult? = nil
    /// Whose SQL Copy as INSERT writes (DB-U8); nil: plain names.
    package var kind: DatabaseKind? = nil
    /// Words the fetched rows are searched for (DB-G6): only matching rows show.
    package var search = ""
    /// The selection as it changes: the status bar's count and sum, the inspector's row.
    package var selectionChanged: ((ResultSelection) -> Void)? = nil
    /// Its table's foreign keys both ways (DB-N4), and what runs a read
    /// they make in a result tab of its own.
    package var relations: ResultRelations? = nil
    package var open: ((String) -> Void)? = nil
    /// The console it is a result of, and which: a header click sorts on its
    /// server, a cell filters, columns hide. Nil (a file's rows): none of it.
    package var console: SQLConsole? = nil
    package var run: SQLConsole.Run? = nil
    /// The columns shown, so hiding one redraws the grid.
    package var shown: [Int]? = nil
    /// The fetched rows sorted here, not on the server: said by the status bar.
    package var sortedHere: ((GridSort?) -> Void)? = nil

    package func makeCoordinator() -> Coordinator { Coordinator() }

    package func makeNSView(context: Context) -> NSScrollView {
        let table = GridTableView()
        table.coordinator = context.coordinator
        table.usesAlternatingRowBackgroundColors = true
        table.allowsMultipleSelection = true
        table.allowsColumnReordering = true
        table.allowsColumnResizing = true
        table.columnAutoresizingStyle = .noColumnAutoresizing
        table.rowHeight = 20
        table.intercellSpacing = NSSize(width: 8, height: 2)
        table.gridStyleMask = [.solidVerticalGridLineMask]
        table.style = .plain
        table.dataSource = context.coordinator
        table.delegate = context.coordinator
        table.target = context.coordinator
        table.action = #selector(Coordinator.clicked(_:))
        table.doubleAction = #selector(Coordinator.doubleClicked(_:))
        let menu = NSMenu()
        menu.delegate = context.coordinator
        table.menu = menu
        let header = GridHeaderView()
        header.coordinator = context.coordinator
        header.frame.size.height = table.headerView?.frame.height ?? 24
        table.headerView = header
        table.setAccessibilityIdentifier("resultGrid")
        let scroll = NSScrollView()
        scroll.documentView = table
        scroll.hasVerticalScroller = true
        scroll.hasHorizontalScroller = true
        scroll.autohidesScrollers = true
        scroll.drawsBackground = false
        context.coordinator.table = table
        return scroll
    }

    package func updateNSView(_ scroll: NSScrollView, context: Context) {
        context.coordinator.theme = theme
        context.coordinator.tableName = table
        context.coordinator.kind = kind
        context.coordinator.selectionChanged = selectionChanged
        context.coordinator.relations = relations
        context.coordinator.open = open
        context.coordinator.console = console
        context.coordinator.run = run
        context.coordinator.sortedHere = sortedHere
        context.coordinator.update(result, editor: editor, edits: edits ?? PendingEdits(), editable: editable)
        context.coordinator.layOut(shown: shown)
        context.coordinator.apply(search: search)
        if let browse = console?.browse {
            let reveal = browse.reveal
            if browse.takes(.grid) {
                if let reveal { context.coordinator.pick(column: reveal) }
                context.coordinator.takeKeyboard()
            }
        }
    }

    @MainActor
    package final class Coordinator: NSObject, NSTableViewDataSource, NSTableViewDelegate, NSMenuDelegate, NSTextFieldDelegate {
        package weak var table: NSTableView?
        package var theme: ChromeTheme?
        package var tableName = "table_name"
        package var kind: DatabaseKind?
        private var shown: QueryResult?
        package private(set) var columns: [String] = []
        /// The result's rows, as read.
        package private(set) var source: [[String?]] = []
        /// The rows' order on screen: indexes into `source`, those the search keeps.
        package private(set) var order: [Int] = []
        /// The rows' order, sorted, before the search.
        private var sorted: [Int] = []
        package weak var console: SQLConsole?
        package var run: SQLConsole.Run?
        package var sortedHere: ((GridSort?) -> Void)?
        /// The columns' names, told apart (`ResultBrowse.names`).
        private var names: [String] = []
        /// Whose layout the columns were made with.
        private var laidOut: String?
        /// The columns being made: their moves and widths aren't the person's.
        private var laying = false
        package private(set) var search = ""
        package var selectionChanged: ((ResultSelection) -> Void)?
        package var relations: ResultRelations?
        package var open: ((String) -> Void)?
        private weak var editor: ResultEditor?
        package private(set) var edits = PendingEdits()
        package private(set) var editable: EditableResult?
        /// The cell being edited in place, and its text when editing began.
        private var editing: (row: Int, column: Int, start: String)?
        /// The column last clicked: what ↩ and F2 edit in the selected row.
        package private(set) var keyColumn: Int?

        /// A row on screen: one read, or one added.
        package enum Place: Equatable {
            case read(Int)
            case added(Int)
        }

        package func update(_ result: QueryResult, editor: ResultEditor?, edits: PendingEdits, editable: EditableResult?) {
            self.editor = editor
            let changed = edits != self.edits || editable != self.editable
            self.edits = edits
            self.editable = editable
            if result != shown {
                show(result)
            } else if changed, editing == nil {
                reload()
            }
        }

        /// The rows drawn again, those selected still selected: a reload alone may drop them, and tells nobody.
        private func reload() {
            guard let table else { return }
            let selected = table.selectedRowIndexes
            table.reloadData()
            let kept = selected.filteredIndexSet { $0 < numberOfRows(in: table) }
            if table.selectedRowIndexes != kept { table.selectRowIndexes(kept, byExtendingSelection: false) }
        }

        package func show(_ result: QueryResult) {
            guard let table else { return }
            let layout = layoutKey
            // The same table's columns: only its rows changed, the columns stay as they were laid out.
            let same = result.columns == columns && result.types == shown?.types && layout == laidOut && !table.tableColumns.isEmpty
            // More rows of the same read keep the selection; other rows, their first is picked.
            let selected = table.selectedRowIndexes
            let grown = source.count <= result.rows.count && source.first == result.rows.first && source.last == result.rows[safe: source.count - 1]
            shown = result
            columns = result.columns
            source = result.rows
            names = ResultBrowse.names(result.columns)
            laidOut = layout
            if same {
                resort()
                markSort()
                table.reloadData()
                let kept = grown ? selected.filteredIndexSet { $0 < order.count } : selected.isEmpty || order.isEmpty ? [] : [0]
                table.selectRowIndexes(kept, byExtendingSelection: false)
                if !grown { table.scrollRowToVisible(0) }
                report()
                return
            }
            keyColumn = nil
            laying = true
            defer { laying = false }
            table.sortDescriptors = []
            sorted = Array(result.rows.indices)
            tellSort(nil)
            order = searched(sorted)
            for column in table.tableColumns.reversed() { table.removeTableColumn(column) }
            let hidden = layout.map { key in Set(result.columns.indices).subtracting(console?.browse.shown(result.columns, key: key) ?? []) } ?? []
            for index in layout.flatMap({ console?.browse.order(result.columns, key: $0) }) ?? Array(result.columns.indices) {
                let name = result.columns[index]
                let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("\(index)"))
                column.title = name
                column.headerToolTip = index < result.types.count ? "\(name) — \(result.types[index])" : name
                column.width = layout.flatMap { console?.browse.width(names[index], key: $0) }.map { CGFloat($0) } ?? fitting(index, rows: 200, most: 420)
                column.isHidden = hidden.contains(index)
                table.addTableColumn(column)
            }
            markSort()
            table.reloadData()
        }

        // MARK: Columns

        /// As wide as its widest of the first `rows`, within reason.
        private func fitting(_ index: Int, rows: Int, most: CGFloat) -> CGFloat {
            let font = NSFont.monospacedSystemFont(ofSize: 11.5, weight: .regular)
            // A cell shows one line of a value: past a few hundred letters it is wider than `most`.
            let sample = source.prefix(rows).map { String((($0[safe: index] ?? nil) ?? "NULL").prefix(400)) }
            let widest = sample.map { ($0 as NSString).size(withAttributes: [.font: font]).width }.max() ?? 0
            // The header's name, with room for its arrow.
            let title = ((columns[safe: index] ?? "") as NSString).size(withAttributes: [.font: NSFont.systemFont(ofSize: NSFont.smallSystemFontSize)]).width + 16
            return min(max(widest, title) + 18, most).rounded(.up)
        }

        private var layoutKey: String? {
            guard let console, let run else { return nil }
            return console.layoutKey(run)
        }

        /// A column's index in the result, from the table's own column.
        private func index(of column: NSTableColumn) -> Int? { Int(column.identifier.rawValue) }

        private func column(_ index: Int) -> NSTableColumn? { table?.tableColumns.first { $0.identifier.rawValue == "\(index)" } }

        /// The columns on screen, as indexes into the result's own.
        package var visible: [Int] { table?.tableColumns.filter { !$0.isHidden }.compactMap(index(of:)) ?? Array(columns.indices) }

        /// The columns hidden elsewhere (the list, another result of the table) follow here.
        package func layOut(shown: [Int]?) {
            guard let table, let shown else { return }
            var changed = false
            for column in table.tableColumns {
                guard let index = index(of: column) else { continue }
                let hide = !shown.contains(index)
                if column.isHidden != hide {
                    column.isHidden = hide
                    changed = true
                }
            }
            markSort()
            guard changed else { return }
            if let keyColumn, !shown.contains(keyColumn) { self.keyColumn = nil }
            if !search.isEmpty {
                order = searched(sorted)
                reload()
            }
            markKeyColumn()
            report()
        }

        package func tableViewColumnDidMove(_ notification: Notification) {
            guard !laying, let table, let layoutKey else { return }
            console?.browse.keep(order: table.tableColumns.compactMap(index(of:)).compactMap { names[safe: $0] }, key: layoutKey)
        }

        package func tableViewColumnDidResize(_ notification: Notification) {
            guard !laying, let column = notification.userInfo?["NSTableColumn"] as? NSTableColumn, !column.isHidden, let layoutKey, let index = index(of: column),
                let name = names[safe: index]
            else { return }
            console?.browse.keep(width: column.width, of: name, key: layoutKey)
        }

        /// Fit to Content: one column, or every one shown.
        package func fit(_ picked: Int?) {
            for index in picked.map({ [$0] }) ?? visible { column(index)?.width = fitting(index, rows: 5000, most: 900) }
        }

        package func hide(_ index: Int) {
            guard let console, let layoutKey else { return }
            let next = visible.firstIndex(of: index).flatMap { at in visible[safe: at + 1] ?? (at > 0 ? visible[at - 1] : nil) }
            guard console.browse.setHidden(true, index, of: columns, key: layoutKey) else { return }
            layOut(shown: console.browse.shown(columns, key: layoutKey))
            pick(column: next)
        }

        /// The keyboard to the rows, the first picked when none is.
        func takeKeyboard() {
            Task { @MainActor [weak table] in
                guard let table, let window = table.window else { return }
                if table.selectedRow < 0, table.numberOfRows > 0 { table.selectRowIndexes([0], byExtendingSelection: false) }
                window.makeFirstResponder(table)
            }
        }

        /// The column the keys act on, shown: brought into view, its cell in the selected row framed.
        package func pick(column: Int?) {
            keyColumn = column
            if let table, let column, let at = table.tableColumns.firstIndex(where: { $0.identifier.rawValue == "\(column)" }) { table.scrollColumnToVisible(at) }
            markKeyColumn()
            report()
        }

        /// Frames the current cell of the first selected row.
        private func markKeyColumn() {
            guard let table else { return }
            let row = table.selectedRowIndexes.first
            table.enumerateAvailableRowViews { [weak self] rowView, at in
                for position in 0..<rowView.numberOfColumns {
                    guard let self, let cell = rowView.view(atColumn: position) as? GridCell else { continue }
                    cell.isCurrent = at == row && self.keyColumn != nil && table.tableColumns[safe: position].flatMap(self.index(of:)) == self.keyColumn
                }
            }
        }

        // MARK: Sorting

        /// The statement's WHERE and ORDER BY, when the server can sort these rows.
        private var browsed: TableBrowse? { currentRun.flatMap { console?.browsed($0) } }

        /// The run as the console has it now: a second click may come before the grid is drawn again.
        private var currentRun: SQLConsole.Run? { run.flatMap { run in console?.runs.first { $0.id == run.id } ?? run } }

        /// The header's arrows: the server's in the accent colour; the
        /// fetched rows' are the system's own.
        private func markSort() {
            guard let table else { return }
            let read = browsed
            let onServer = read != nil
            if onServer, !table.sortDescriptors.isEmpty {
                table.sortDescriptors = []
                resort()
            }
            for column in table.tableColumns {
                guard let index = index(of: column), let name = columns[safe: index] else { continue }
                let type = shown?.types[safe: index].map { $0.isEmpty ? "" : " — \($0)" } ?? ""
                if let read {
                    column.sortDescriptorPrototype = nil
                    let at = read.sortIndex(of: name)
                    let ascending = at.map { read.sort[$0].ascending }
                    table.setIndicatorImage(ascending.flatMap { Self.arrow(ascending: $0, color: NSColor(theme?.accentText ?? .accentColor)) }, in: column)
                    let now = ascending.map { ", sorted \($0 ? "ascending" : "descending") by the server\((at ?? 0) > 0 ? ", after \(at ?? 0) other\(at == 1 ? "" : "s")" : "")" } ?? ""
                    column.headerToolTip = "\(name)\(type)\(now)\nA click sorts on the server, over the whole table"
                } else {
                    if column.sortDescriptorPrototype == nil { column.sortDescriptorPrototype = NSSortDescriptor(key: "\(index)", ascending: true) }
                    if table.sortDescriptors.isEmpty { table.setIndicatorImage(nil, in: column) }
                    column.headerToolTip = "\(name)\(type)\nA click sorts the rows fetched here; the database isn't asked"
                }
            }
        }

        private static func arrow(ascending: Bool, color: NSColor) -> NSImage? {
            NSImage(systemSymbolName: ascending ? "arrow.up" : "arrow.down", accessibilityDescription: ascending ? "Sorted ascending by the server" : "Sorted descending by the server")?
                .withSymbolConfiguration(.init(pointSize: 9, weight: .bold).applying(.init(paletteColors: [color])))
        }

        /// The rows in the order the header asked for here — none: as the server gave them.
        private func resort() {
            let descriptor = table?.sortDescriptors.first
            if let descriptor, let column = descriptor.key.flatMap(Int.init), columns.indices.contains(column) {
                sorted = ResultExport.sortedIndexes(source, by: column, ascending: descriptor.ascending)
                tellSort(GridSort(column: columns[column], ascending: descriptor.ascending))
            } else {
                sorted = Array(source.indices)
                tellSort(nil)
            }
            order = searched(sorted)
        }

        private func tellSort(_ sort: GridSort?) {
            guard let sortedHere else { return }
            Task { @MainActor in sortedHere(sort) }
        }

        /// A header clicked: the server sorts where it can; `sortDescriptorsDidChange` otherwise.
        package func tableView(_ tableView: NSTableView, didClick tableColumn: NSTableColumn) {
            guard let index = index(of: tableColumn) else { return }
            keyColumn = index
            markKeyColumn()
            guard browsed != nil else { return }
            sort(index)
        }

        /// The next of ascending, descending, none — or the one named.
        package func sort(_ index: Int, _ direction: TableBrowse.Direction? = nil) {
            guard let table, let name = columns[safe: index] else { return }
            if let read = browsed, let console, let run {
                Task { await console.sort(run.id, column: name, direction ?? read.nextDirection(of: name)) }
                return
            }
            let current = table.sortDescriptors.first.flatMap { $0.key == "\(index)" ? $0.ascending : nil }
            let next = direction ?? (current == nil ? .ascending : current == true ? .descending : .none)
            table.sortDescriptors = next == .none ? [] : [NSSortDescriptor(key: "\(index)", ascending: next == .ascending)]
        }

        /// The header's right-click: its sort, said where it happens, and its columns.
        package func headerMenu(_ index: Int?) -> NSMenu {
            let menu = NSMenu()
            menu.autoenablesItems = false
            let place = browsed != nil ? "on the Server" : "the Fetched Rows"
            if let index, let name = columns[safe: index] {
                let words = { (direction: String) in self.browsed != nil ? "Sort \(direction) \(place)" : "Sort \(place) \(direction)" }
                menu.addItem(ClosureMenuItem(words("Ascending")) { [weak self] in self?.sort(index, .ascending) })
                menu.addItem(ClosureMenuItem(words("Descending")) { [weak self] in self?.sort(index, .descending) })
                let sorted = browsed.map { $0.sortIndex(of: name) != nil } ?? (table?.sortDescriptors.first?.key == "\(index)")
                menu.addItem(ClosureMenuItem("Don't Sort by “\(name)”", enabled: sorted) { [weak self] in self?.sort(index, TableBrowse.Direction.none) })
                menu.addItem(.separator())
                if console != nil { menu.addItem(ClosureMenuItem("Hide “\(name)”", enabled: visible.count > 1) { [weak self] in self?.hide(index) }) }
            }
            if let console {
                menu.addItem(ClosureMenuItem("Columns…") { console.browse.listingColumns = true })
                let hidden = columns.count - visible.count
                menu.addItem(
                    ClosureMenuItem(hidden > 0 ? "Show All (\(hidden) Hidden)" : "Show All", enabled: hidden > 0) { [weak self] in
                        if let key = self?.layoutKey { console.browse.showAll(key: key) }
                    })
                menu.addItem(.separator())
            }
            if let index { menu.addItem(ClosureMenuItem("Fit to Content") { [weak self] in self?.fit(index) }) }
            menu.addItem(ClosureMenuItem("Fit All Columns to Content") { [weak self] in self?.fit(nil) })
            return menu
        }

        // MARK: Rows

        package func place(_ row: Int) -> Place? {
            if order.indices.contains(row) { return .read(order[row]) }
            let added = row - order.count
            return edits.inserted.indices.contains(added) ? .added(added) : nil
        }

        /// A cell's value as it stands — edited, or as read; nil for an added
        /// row's column left to its default.
        package func value(_ place: Place, column: Int) -> CellValue? {
            switch place {
            case .read(let row): edits.value(row: row, column: column) ?? CellValue(source[safe: row]?[safe: column] ?? nil)
            case .added(let index): edits.inserted[safe: index]?[column]
            }
        }

        package func numberOfRows(in tableView: NSTableView) -> Int { order.count + edits.inserted.count }

        package func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
            guard let tableColumn, let index = Int(tableColumn.identifier.rawValue), let place = place(row) else { return nil }
            let id = NSUserInterfaceItemIdentifier("cell")
            let cell = (tableView.makeView(withIdentifier: id, owner: nil) as? GridCell) ?? GridCell(identifier: id)
            cell.textField?.delegate = self
            cell.show(value(place, column: index), marking: marking(place, column: index))
            cell.isCurrent = index == keyColumn && row == tableView.selectedRowIndexes.first
            return cell
        }

        private func marking(_ place: Place, column: Int) -> GridCell.Marking {
            switch place {
            case .read(let row):
                if edits.deleted.contains(row) { return .deleted }
                return edits.isEdited(row: row, column: column) ? .edited : .none
            case .added(let index): return edits.inserted[safe: index]?[column] == nil ? .addedDefault : .added
            }
        }

        package func tableView(_ tableView: NSTableView, sortDescriptorsDidChange oldDescriptors: [NSSortDescriptor]) {
            guard !laying else { return }
            resort()
            reload()
            report()
        }

        // MARK: Search and selection (DB-G6)

        private func searched(_ indexes: [Int]) -> [Int] {
            guard !search.trimmingCharacters(in: .whitespaces).isEmpty else { return indexes }
            let kept = Set(ResultSearch.matching(source, search, columns: visible))
            return indexes.filter(kept.contains)
        }

        /// Only the rows holding `text` shown; the selection goes with a change.
        package func apply(search text: String) {
            guard text != search, editing == nil else { return }
            search = text
            order = searched(sorted)
            table?.deselectAll(nil)
            table?.reloadData()
            report()
        }

        package func tableViewSelectionDidChange(_ notification: Notification) {
            markKeyColumn()
            report()
        }

        /// The selected rows as they stand, and the column last clicked — told after this turn.
        private func report() {
            guard let table, let selectionChanged else { return }
            let rows = table.selectedRowIndexes.compactMap { row in place(row).map { place in columns.indices.map { value(place, column: $0)?.text } } }
            let first = table.selectedRowIndexes.first
            let record = first.flatMap(place).map { place in columns.indices.map { value(place, column: $0) } } ?? []
            let selection = ResultSelection(columns: columns, rows: rows, column: keyColumn, record: record, place: first)
            Task { @MainActor in selectionChanged(selection) }
        }

        // MARK: Copying

        package func selectedRows() -> [[String?]] {
            guard let table else { return [] }
            let picked = table.selectedRowIndexes.isEmpty ? IndexSet(0..<numberOfRows(in: table)) : table.selectedRowIndexes
            return picked.compactMap { row in place(row).map { place in columns.indices.map { value(place, column: $0)?.text } } }
        }

        package func copy(_ format: ResultExport.Format, header: Bool = true) {
            let picked = QueryResult(columns: columns, types: shown?.types ?? [], rows: selectedRows()).only(visible)
            let style = kind?.insertStyle(types: picked.types)
            let text = ResultExport.text(format, columns: picked.columns, rows: picked.rows, table: tableName, header: header, insert: style)
            // A column named like a password, the one agents get masked:
            // never kept by a clipboard history (`PasteboardMarks`).
            PasteboardMarks.write(text, secret: picked.columns.contains(where: Secrets.isSecretColumn))
        }

        // MARK: The menu

        package func menuNeedsUpdate(_ menu: NSMenu) {
            menu.removeAllItems()
            guard let table else { return }
            let row = table.clickedRow
            let column = table.clickedColumn >= 0 ? Int(table.tableColumns[table.clickedColumn].identifier.rawValue) : nil
            if visible.count < columns.count {
                // What is copied is what is shown: said over the copies.
                menu.addItem(ClosureMenuItem("Copies \(visible.count) of \(columns.count) Columns, Those Shown", enabled: false) {})
            }
            menu.addItem(ClosureMenuItem("Copy") { [weak self] in self?.copy(.tsv, header: false) })
            menu.addItem(ClosureMenuItem("Copy with Column Names") { [weak self] in self?.copy(.tsv) })
            menu.addItem(
                ClosureMenuItem("Copy Value") { [weak self] in
                    guard let self, let column, let place = self.place(row) else { return }
                    let secret = self.columns[safe: column].map(Secrets.isSecretColumn) ?? false
                    PasteboardMarks.write(self.value(place, column: column)?.text ?? "", secret: secret)
                })
            menu.addItem(.separator())
            for format in [ResultExport.Format.csv, .json, .markdown, .insert] {
                menu.addItem(ClosureMenuItem("Copy as \(format.title)") { [weak self] in self?.copy(format) })
            }
            addFilters(to: menu, row: row, column: column)
            addRelations(to: menu, row: row, column: column)
            guard let editable, editor != nil else { return }
            menu.addItem(.separator())
            let rows = targetRows(clicked: row)
            if let column, let place = place(row) {
                let canEdit = Self.writable(editable, place, column) && marking(place, column: column) != .deleted
                menu.addItem(ClosureMenuItem("Edit Value…", enabled: canEdit) { [weak self] in self?.editInSheet(row: row, column: column) })
                menu.addItem(ClosureMenuItem("Set to NULL", enabled: canEdit) { [weak self] in self?.set(row: row, column: column, to: .null) })
                menu.addItem(ClosureMenuItem("Set to Empty String", enabled: canEdit) { [weak self] in self?.set(row: row, column: column, to: .text("")) })
                if case .added = place {
                    let title = editable.removesFields ? "Leave Unset" : "Set to DEFAULT"
                    menu.addItem(ClosureMenuItem(title, enabled: canEdit) { [weak self] in self?.set(row: row, column: column, to: nil) })
                } else if editable.removesFields {
                    menu.addItem(ClosureMenuItem("Remove Field", enabled: canEdit) { [weak self] in self?.set(row: row, column: column, to: .absent) })
                }
                menu.addItem(.separator())
            }
            menu.addItem(ClosureMenuItem("Add Row") { [weak self] in self?.editor?.addRow() })
            let read = rows.compactMap { if case .read(let index)? = place($0) { index } else { nil } }
            let added = rows.compactMap { if case .added(let index)? = place($0) { index } else { nil } }
            menu.addItem(
                ClosureMenuItem(read.count > 1 ? "Duplicate \(read.count) Rows" : "Duplicate Row", enabled: !read.isEmpty) { [weak self] in
                    self?.editor?.duplicate(read)
                })
            let count = read.count + added.count
            menu.addItem(
                ClosureMenuItem(count > 1 ? "Delete \(count) Rows" : "Delete Row", enabled: count > 0) { [weak self] in
                    self?.editor?.delete(read, new: added)
                })
            let changed = read.filter { edits.deleted.contains($0) || edits.updates[$0] != nil }
            menu.addItem(
                ClosureMenuItem("Revert", enabled: !changed.isEmpty || !added.isEmpty) { [weak self] in self?.editor?.revert(changed, new: added) }
            )
        }

        /// Filter by This Value and Exclude This Value, on the server — the
        /// value as it was read, not as it is edited; greyed with why.
        private func addFilters(to menu: NSMenu, row: Int, column: Int?) {
            guard browsed != nil, let column, let name = columns[safe: column] else { return }
            let why = filterRefusal(row: row, column: column)
            menu.addItem(.separator())
            for (title, excluding) in [("Filter by This Value", false), ("Exclude This Value", true)] {
                let item = ClosureMenuItem(title, enabled: why == nil) { [weak self] in self?.filter(row: row, column: column, excluding: excluding) }
                item.toolTip = why ?? "\(name)\(excluding ? " isn't" : " is") this value: added to the statement's WHERE and run on the server"
                menu.addItem(item)
            }
        }

        /// Why this cell's value isn't filtered by; nil when it can be.
        private func filterRefusal(row: Int, column: Int) -> String? {
            guard browsed != nil, let console, let name = columns[safe: column] else { return Self.notOneTable }
            guard case .read(let index)? = place(row) else { return "A row not saved yet isn't on the server to filter by." }
            return console.refusal(column: name, value: source[safe: index]?[safe: column] ?? nil, type: shown?.types[safe: column] ?? "")
        }

        static let notOneTable = "Only one table's rows are filtered on the server: this statement isn't one table's, or can't be written again safely."

        /// The cell's value as a condition, run. False when it can't be, said.
        @discardableResult
        package func filter(row: Int, column: Int, excluding: Bool) -> Bool {
            if let why = filterRefusal(row: row, column: column) {
                console?.browse.said = why
                return false
            }
            guard let console, let run, case .read(let index)? = place(row), let name = columns[safe: column] else { return false }
            let value = source[safe: index]?[safe: column] ?? nil
            let type = shown?.types[safe: column] ?? ""
            Task { await console.filter(run.id, column: name, value: value, type: type, excluding: excluding) }
            return true
        }

        /// Go to Referenced Row on a foreign key's cell, and Rows Referencing
        /// This for the tables pointing at the row (DB-N4) — the row as read.
        private func addRelations(to menu: NSMenu, row: Int, column: Int?) {
            guard let relations, !relations.isEmpty, let open, case .read(let index)? = place(row), let values = source[safe: index] else { return }
            var items: [NSMenuItem] = []
            if let column, let name = columns[safe: column], let target = relations.parents[name] {
                let sql = relations.referencedRow(column: name, value: values[safe: column] ?? nil)
                items.append(ClosureMenuItem("Go to Referenced Row in \(target.table)", enabled: sql != nil) { if let sql { open(sql) } })
            }
            if !relations.children.isEmpty {
                let submenu = NSMenu()
                for child in relations.children {
                    let value = columns.firstIndex(of: child.referenced).flatMap { values[safe: $0] ?? nil }
                    let sql = relations.referencingRows(child, value: value)
                    submenu.addItem(ClosureMenuItem(child.title, enabled: sql != nil) { if let sql { open(sql) } })
                }
                let item = NSMenuItem(title: "Rows Referencing This", action: nil, keyEquivalent: "")
                item.submenu = submenu
                items.append(item)
            }
            guard !items.isEmpty else { return }
            menu.addItem(.separator())
            for item in items { menu.addItem(item) }
        }

        /// The selection when the clicked row is in it, else the clicked row.
        private func targetRows(clicked: Int) -> [Int] {
            guard let table, clicked >= 0 else { return [] }
            return table.selectedRowIndexes.contains(clicked) ? Array(table.selectedRowIndexes) : [clicked]
        }

        // MARK: Editing

        private func set(row: Int, column: Int, to value: CellValue?) {
            switch place(row) {
            case .read(let index)?: editor?.set(row: index, column: column, to: value ?? .null)
            case .added(let index)?: editor?.set(new: index, column: column, to: value)
            case nil: break
            }
        }

        private func canEdit(row: Int, column: Int) -> Bool {
            guard let editable, editor != nil, let place = place(row) else { return false }
            return Self.writable(editable, place, column) && marking(place, column: column) != .deleted
        }

        /// A read row's cell is written by an UPDATE, a new row's by its INSERT.
        private static func writable(_ editable: EditableResult, _ place: Place, _ column: Int) -> Bool {
            if case .read = place { return editable.isUpdatable(column) }
            return editable.isEditable(column)
        }

        /// A click: its column is the one the keys edit.
        @objc package func clicked(_ sender: Any?) {
            guard let table, table.clickedColumn >= 0 else { return }
            keyColumn = Int(table.tableColumns[table.clickedColumn].identifier.rawValue)
            markKeyColumn()
            report()
        }

        // MARK: Keys (DB-U1)

        /// A key on the grid: ↩ or F2 edits the selected row's cell — the
        /// column last clicked, else its first that can be —, ⌫ marks the
        /// selected rows deleted, ⌘S saves the changes (asked first, as
        /// Save is). False when it can't act here: the key goes on.
        @discardableResult
        package func perform(_ key: GridKey) -> Bool {
            if key.browses { return browse(key) }
            guard let table, let editor, editable != nil else { return false }
            switch key {
            case .edit:
                guard let row = table.selectedRowIndexes.first, let column = editColumn(row: row) else { return false }
                beginEditing(row: row, column: column)
            case .delete:
                let rows = Array(table.selectedRowIndexes)
                let read = rows.compactMap { if case .read(let index)? = place($0) { index } else { nil } }
                let added = rows.compactMap { if case .added(let index)? = place($0) { index } else { nil } }
                guard !read.isEmpty || !added.isEmpty else { return false }
                editor.delete(read, new: added)
            case .save:
                guard !edits.isEmpty, !editor.saving else { return false }
                Task { await editor.save() }
            default: return false
            }
            return true
        }

        /// The browsing keys: what one can't do is said in the status bar, never a silent nothing.
        private func browse(_ key: GridKey) -> Bool {
            guard let table, let console, run != nil else { return false }
            console.browse.said = nil
            func current(_ act: (Int) -> Void) {
                guard let column = keyColumn ?? visible.first else { return }
                act(column)
            }
            switch key {
            case .filter:
                console.openFilter()
            case .sort: current { sort($0) }
            case .only, .exclude:
                guard let row = table.selectedRowIndexes.first, let keyColumn else {
                    console.browse.said = "Pick a cell first: a row, then ← or → to its column."
                    return true
                }
                filter(row: row, column: keyColumn, excluding: key == .exclude)
            case .left, .right:
                let shown = visible
                let at = keyColumn.flatMap(shown.firstIndex(of:))
                let next = at.map { key == .left ? max(0, $0 - 1) : min(shown.count - 1, $0 + 1) } ?? 0
                pick(column: shown[safe: next])
            case .hide: current(hide)
            case .columns: console.browse.listingColumns = true
            case .fit: current { fit($0) }
            case .fitAll: fit(nil)
            case .record:
                if table.selectedRow < 0, table.numberOfRows > 0 { table.selectRowIndexes([0], byExtendingSelection: false) }
                console.browse.inspecting.toggle()
            case .toRecord:
                guard console.browse.inspecting else { return false }
                console.browse.ask(.record)
            case .close:
                guard console.browse.inspecting else { return false }
                console.browse.inspecting = false
            default: return false
            }
            return true
        }

        /// The column ↩ edits in `row`: the one last clicked when it can be, else the first that can.
        package func editColumn(row: Int) -> Int? {
            let visible = visible
            if let keyColumn, visible.contains(keyColumn), canEdit(row: row, column: keyColumn) { return keyColumn }
            return visible.first { canEdit(row: row, column: $0) }
        }

        /// Selects a row and a column, as a click does — the scenarios' way in.
        package func pick(row: Int, column: Int?) {
            table?.selectRowIndexes([row], byExtendingSelection: false)
            pick(column: column)
        }

        /// A double-click edits the cell in place — or, a value of several
        /// lines, in a sheet.
        @objc package func doubleClicked(_ sender: Any?) {
            guard let table, table.clickedRow >= 0, table.clickedColumn >= 0,
                let column = Int(table.tableColumns[table.clickedColumn].identifier.rawValue)
            else { return }
            beginEditing(row: table.clickedRow, column: column)
        }

        package func beginEditing(row: Int, column: Int) {
            guard let table, canEdit(row: row, column: column), let place = place(row),
                let at = table.tableColumns.firstIndex(where: { $0.identifier.rawValue == "\(column)" })
            else { return }
            let text = value(place, column: column)?.text ?? ""
            if text.contains(where: \.isNewline) { return editInSheet(row: row, column: column) }
            guard let cell = table.view(atColumn: at, row: row, makeIfNecessary: true) as? GridCell, let field = cell.textField else { return }
            editing = (row, column, text)
            field.isEditable = true
            field.stringValue = text
            field.textColor = .labelColor
            table.editColumn(at, row: row, with: nil, select: true)
        }

        package func controlTextDidEndEditing(_ notification: Notification) {
            guard let field = notification.object as? NSTextField, let editing else { return }
            self.editing = nil
            field.isEditable = false
            if field.stringValue != editing.start { set(row: editing.row, column: editing.column, to: .text(field.stringValue)) }
            table?.reloadData(forRowIndexes: [editing.row], columnIndexes: IndexSet(integersIn: 0..<(table?.numberOfColumns ?? 0)))
        }

        /// Esc: the edit is dropped, the cell as it was.
        package func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
            guard selector == #selector(NSResponder.cancelOperation(_:)), let field = control as? NSTextField, let editing else { return false }
            self.editing = nil
            field.abortEditing()
            field.isEditable = false
            table?.reloadData(forRowIndexes: [editing.row], columnIndexes: IndexSet(integersIn: 0..<(table?.numberOfColumns ?? 0)))
            return true
        }

        /// A value in a sheet of its own: several lines, or NULL.
        package func editInSheet(row: Int, column: Int) {
            guard let window = table?.window, canEdit(row: row, column: column), let place = place(row) else { return }
            let alert = NSAlert()
            alert.messageText = columns[safe: column] ?? "Value"
            alert.informativeText = "Set writes the text as it is; NULL is no value at all."
            alert.addButton(withTitle: "Set")
            alert.addButton(withTitle: "Cancel")
            alert.addButton(withTitle: "Set to NULL")
            let scroll = NSTextView.scrollableTextView()
            scroll.frame = NSRect(x: 0, y: 0, width: 420, height: 180)
            let text = scroll.documentView as? NSTextView
            text?.string = value(place, column: column)?.text ?? ""
            text?.font = .monospacedSystemFont(ofSize: 11.5, weight: .regular)
            text?.isAutomaticQuoteSubstitutionEnabled = false
            text?.isAutomaticDashSubstitutionEnabled = false
            text?.isAutomaticTextReplacementEnabled = false
            alert.accessoryView = scroll
            alert.window.initialFirstResponder = text
            alert.beginSheetModal(for: window) { [weak self] response in
                let typed = text?.string ?? ""
                MainActor.assumeIsolated {
                    switch response {
                    case .alertFirstButtonReturn: self?.set(row: row, column: column, to: .text(typed))
                    case .alertThirdButtonReturn: self?.set(row: row, column: column, to: .null)
                    default: break
                    }
                }
            }
        }
    }
}

/// One cell: its text field, the value's look (NULL grey, DEFAULT grey and
/// italic) and the change's tint.
package final class GridCell: NSTableCellView {
    package enum Marking { case none, edited, deleted, added, addedDefault }

    /// The cell the grid's keys act on: framed.
    package var isCurrent = false {
        didSet {
            guard isCurrent != oldValue else { return }
            wantsLayer = true
            layer?.borderWidth = isCurrent ? 1 : 0
            layer?.borderColor = NSColor.controlAccentColor.cgColor
        }
    }

    package convenience init(identifier: NSUserInterfaceItemIdentifier) {
        self.init(frame: .zero)
        self.identifier = identifier
        let field = NSTextField(labelWithString: "")
        field.lineBreakMode = .byTruncatingTail
        field.font = .monospacedSystemFont(ofSize: 11.5, weight: .regular)
        field.drawsBackground = true
        field.backgroundColor = .clear
        field.isEditable = false
        field.translatesAutoresizingMaskIntoConstraints = false
        addSubview(field)
        NSLayoutConstraint.activate([
            field.leadingAnchor.constraint(equalTo: leadingAnchor),
            field.trailingAnchor.constraint(equalTo: trailingAnchor),
            field.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
        textField = field
    }

    package static let editedTint = NSColor.systemOrange.withAlphaComponent(0.28)
    package static let deletedTint = NSColor.systemRed.withAlphaComponent(0.22)
    package static let addedTint = NSColor.systemGreen.withAlphaComponent(0.22)

    package func show(_ value: CellValue?, marking: Marking) {
        guard let field = textField else { return }
        field.isEditable = false
        let text: String
        var color = NSColor.labelColor
        var font = NSFont.monospacedSystemFont(ofSize: 11.5, weight: .regular)
        switch value {
        case .text(let string)?: text = string.replacingOccurrences(of: "\n", with: "⏎ ")
        case .null?:
            text = "NULL"
            color = .tertiaryLabelColor
        case nil:
            text = "DEFAULT"
            color = .tertiaryLabelColor
            font = NSFontManager.shared.convert(font, toHaveTrait: .italicFontMask)
        case .absent?:
            text = "(removed)"
            color = .tertiaryLabelColor
            font = NSFontManager.shared.convert(font, toHaveTrait: .italicFontMask)
        }
        field.font = font
        field.textColor = color
        field.toolTip = value?.text.flatMap { $0.count > 60 ? String($0.prefix(2000)) : nil }
        switch marking {
        case .none:
            field.backgroundColor = .clear
            field.attributedStringValue = NSAttributedString(string: text, attributes: [.font: font, .foregroundColor: color])
        case .edited:
            field.backgroundColor = Self.editedTint
            field.attributedStringValue = NSAttributedString(string: text, attributes: [.font: font, .foregroundColor: color])
        case .deleted:
            field.backgroundColor = Self.deletedTint
            field.attributedStringValue = NSAttributedString(
                string: text, attributes: [.font: font, .foregroundColor: NSColor.secondaryLabelColor, .strikethroughStyle: NSUnderlineStyle.single.rawValue])
        case .added, .addedDefault:
            field.backgroundColor = Self.addedTint
            field.attributedStringValue = NSAttributedString(string: text, attributes: [.font: font, .foregroundColor: color])
        }
        // Its change said beyond its tint, to VoiceOver (DB-U12).
        field.setAccessibilityLabel(Self.word(marking))
    }

    /// A cell's change in words; nil for none. Pure.
    package static func word(_ marking: Marking) -> String? {
        switch marking {
        case .none: nil
        case .edited: "Edited, not saved"
        case .deleted: "Deleted on Save"
        case .added: "New row, not saved"
        case .addedDefault: "New row, its default"
        }
    }
}

/// The grid's own keys (DB-U1). Pure over the key code, the modifiers
/// held and the characters.
package enum GridKey: Equatable {
    /// ↩ or F2: the selected cell edited in place.
    case edit
    /// ⌫ or ⌦: the selected rows marked deleted.
    case delete
    /// ⌘S: the changes saved, asked first.
    case save
    /// `/` the filter bar; `s` sorts by the current column; `=` filters by its cell, `!` leaves its value out.
    case filter, sort, only, exclude
    /// ← → the current column; `h` hides it, `c` lists them, `w` fits it and `W` every one.
    case left, right, hide, columns, fit, fitAll
    /// Space: the row as a record, shown or hidden; ⇥ goes into it, Esc closes it.
    case record, toRecord, close

    /// Not an edit: looking at the rows.
    package var browses: Bool {
        switch self {
        case .edit, .delete, .save: false
        default: true
        }
    }

    package init?(keyCode: UInt16, modifiers: NSEvent.ModifierFlags, characters: String?) {
        // fn is ignored: F2 is one.
        let held = modifiers.intersection([.command, .control, .option, .shift])
        if held.isEmpty, [36, 76, 120].contains(keyCode) {
            self = .edit
        } else if held.isEmpty, [51, 117].contains(keyCode) {
            self = .delete
        } else if held == .command, characters?.lowercased() == "s" {
            self = .save
        } else if held.isEmpty, let key = [123: Self.left, 124: .right, 49: .record, 48: .toRecord, 53: .close][keyCode] {
            self = key
        } else if held.isEmpty || held == .shift,
            let key = ["/": Self.filter, "s": .sort, "=": .only, "!": .exclude, "h": .hide, "c": .columns, "w": .fit, "W": .fitAll][characters ?? ""]
        {
            self = key
        } else {
            return nil
        }
    }
}

/// The fetched rows sorted by a column here, the server not asked.
package struct GridSort: Equatable, Sendable {
    package var column: String
    package var ascending: Bool
}

/// The header: its right-click is its column's menu.
final class GridHeaderView: NSTableHeaderView {
    weak var coordinator: ResultGrid.Coordinator?

    override func menu(for event: NSEvent) -> NSMenu? {
        guard let coordinator, let tableView else { return nil }
        let at = column(at: convert(event.locationInWindow, from: nil))
        return coordinator.headerMenu(tableView.tableColumns[safe: at].flatMap { Int($0.identifier.rawValue) })
    }
}

/// ⌘C in the grid: the selected rows, tab-separated; and its keys.
package final class GridTableView: NSTableView {
    package weak var coordinator: ResultGrid.Coordinator?

    @objc package func copy(_ sender: Any?) {
        coordinator?.copy(.tsv, header: false)
    }

    override package func keyDown(with event: NSEvent) {
        if let key = GridKey(keyCode: event.keyCode, modifiers: event.modifierFlags, characters: event.charactersIgnoringModifiers), key != .save,
            coordinator?.perform(key) == true
        {
            return
        }
        super.keyDown(with: event)
    }

    /// ⌘S before the menu's Save, only while the grid has the keyboard and
    /// has changes: the file's Save stays the menu's otherwise.
    override package func performKeyEquivalent(with event: NSEvent) -> Bool {
        if window?.firstResponder === self,
            GridKey(keyCode: event.keyCode, modifiers: event.modifierFlags, characters: event.charactersIgnoringModifiers) == .save,
            coordinator?.perform(.save) == true
        {
            return true
        }
        return super.performKeyEquivalent(with: event)
    }
}
