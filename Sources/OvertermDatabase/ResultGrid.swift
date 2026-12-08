import AppKit
import SwiftUI

/// A result's rows in a grid: NSTableView, because a SwiftUI list of a few
/// thousand rows and dozens of columns isn't one that scrolls. Columns are
/// made from the result; a header click sorts; ⌘C copies the selected rows
/// as tab-separated text, the menu in the other formats.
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
        context.coordinator.update(result, editor: editor, edits: edits ?? PendingEdits(), editable: editable)
        context.coordinator.apply(search: search)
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
                table?.reloadData()
            }
        }

        package func show(_ result: QueryResult) {
            guard let table else { return }
            shown = result
            columns = result.columns
            source = result.rows
            sorted = Array(result.rows.indices)
            order = searched(sorted)
            for column in table.tableColumns.reversed() { table.removeTableColumn(column) }
            let font = NSFont.monospacedSystemFont(ofSize: 11.5, weight: .regular)
            for (index, name) in result.columns.enumerated() {
                let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("\(index)"))
                column.title = name
                column.headerToolTip = index < result.types.count ? "\(name) — \(result.types[index])" : name
                column.sortDescriptorPrototype = NSSortDescriptor(key: "\(index)", ascending: true)
                // As wide as its widest of the first rows, within reason.
                let sample = result.rows.prefix(200).map { ($0[safe: index] ?? nil) ?? "NULL" } + [name]
                let widest = sample.map { ($0 as NSString).size(withAttributes: [.font: font]).width }.max() ?? 60
                column.width = min(max(widest + 18, 50), 420)
                table.addTableColumn(column)
            }
            table.reloadData()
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
            guard let descriptor = tableView.sortDescriptors.first, let column = descriptor.key.flatMap(Int.init) else { return }
            sorted = ResultExport.sortedIndexes(source, by: column, ascending: descriptor.ascending)
            order = searched(sorted)
            tableView.reloadData()
        }

        // MARK: Search and selection (DB-G6)

        private func searched(_ indexes: [Int]) -> [Int] {
            guard !search.trimmingCharacters(in: .whitespaces).isEmpty else { return indexes }
            let kept = Set(ResultSearch.matching(source, search))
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

        package func tableViewSelectionDidChange(_ notification: Notification) { report() }

        /// The selected rows as they stand, and the column last clicked — told after this turn.
        private func report() {
            guard let table, let selectionChanged else { return }
            let rows = table.selectedRowIndexes.compactMap { row in place(row).map { place in columns.indices.map { value(place, column: $0)?.text } } }
            let selection = ResultSelection(columns: columns, rows: rows, column: keyColumn)
            Task { @MainActor in selectionChanged(selection) }
        }

        // MARK: Copying

        package func selectedRows() -> [[String?]] {
            guard let table else { return [] }
            let picked = table.selectedRowIndexes.isEmpty ? IndexSet(0..<numberOfRows(in: table)) : table.selectedRowIndexes
            return picked.compactMap { row in place(row).map { place in columns.indices.map { value(place, column: $0)?.text } } }
        }

        package func copy(_ format: ResultExport.Format, header: Bool = true) {
            let style = kind?.insertStyle(types: shown?.types ?? [])
            let text = ResultExport.text(format, columns: columns, rows: selectedRows(), table: tableName, header: header, insert: style)
            // A column named like a password, the one agents get masked:
            // never kept by a clipboard history (`PasteboardMarks`).
            PasteboardMarks.write(text, secret: columns.contains(where: Secrets.isSecretColumn))
        }

        // MARK: The menu

        package func menuNeedsUpdate(_ menu: NSMenu) {
            menu.removeAllItems()
            guard let table else { return }
            let row = table.clickedRow
            let column = table.clickedColumn >= 0 ? Int(table.tableColumns[table.clickedColumn].identifier.rawValue) : nil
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
            report()
        }

        // MARK: Keys (DB-U1)

        /// A key on the grid: ↩ or F2 edits the selected row's cell — the
        /// column last clicked, else its first that can be —, ⌫ marks the
        /// selected rows deleted, ⌘S saves the changes (asked first, as
        /// Save is). False when it can't act here: the key goes on.
        @discardableResult
        package func perform(_ key: GridKey) -> Bool {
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
            }
            return true
        }

        /// The column ↩ edits in `row`: the one last clicked when it can be, else the first that can.
        package func editColumn(row: Int) -> Int? {
            if let keyColumn, canEdit(row: row, column: keyColumn) { return keyColumn }
            return columns.indices.first { canEdit(row: row, column: $0) }
        }

        /// Selects a row and a column, as a click does — the scenarios' way in.
        package func pick(row: Int, column: Int?) {
            table?.selectRowIndexes([row], byExtendingSelection: false)
            keyColumn = column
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

    package init?(keyCode: UInt16, modifiers: NSEvent.ModifierFlags, characters: String?) {
        // fn is ignored: F2 is one.
        let held = modifiers.intersection([.command, .control, .option, .shift])
        if held.isEmpty, [36, 76, 120].contains(keyCode) {
            self = .edit
        } else if held.isEmpty, [51, 117].contains(keyCode) {
            self = .delete
        } else if held == .command, characters?.lowercased() == "s" {
            self = .save
        } else {
            return nil
        }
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
