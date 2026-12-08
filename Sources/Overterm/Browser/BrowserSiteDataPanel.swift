import AppKit
import OvertermCore

/// The console area's Storage tab (BROW-N7): the showing page's cookies,
/// localStorage and sessionStorage as a table — each value masked until
/// its row's Show is pressed —, a row's Delete and the origin's Clear,
/// both asked first by the browser. It holds what it shows only while it
/// shows: `forget` drops every value when another tab takes the area.
@MainActor
package final class BrowserSiteDataPanel: NSView, NSTableViewDataSource, NSTableViewDelegate, NSMenuDelegate {
    private let theme: EditorTheme
    private let table = NSTableView()
    private let scroll = NSScrollView()
    private let summary = NSTextField(labelWithString: "")
    private let message = NSTextField(wrappingLabelWithString: "")
    private let clearButton = NSButton(title: "Clear", target: nil, action: nil)
    /// What was read last; nil before a read and for a page with no origin.
    package private(set) var snapshot: BrowserSiteData.Snapshot?
    /// The rows whose value shows, by id.
    package private(set) var revealed: Set<String> = []
    /// Read again; a row's Delete; the origin's Clear.
    package var onRefresh: (() -> Void)?
    package var onDelete: ((BrowserSiteData.Row) -> Void)?
    package var onClear: (() -> Void)?

    package init(theme: EditorTheme) {
        self.theme = theme
        super.init(frame: .zero)
        build()
    }

    package required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    package var rows: [BrowserSiteData.Row] { snapshot?.rows ?? [] }
    /// The line over the rows, and what stands in for them — the scenario's.
    package var summaryText: String { summary.stringValue }
    package var messageText: String { message.isHidden ? "" : message.stringValue }

    private func build() {
        wantsLayer = true
        layer?.backgroundColor = theme.background.cgColor
        clipsToBounds = true
        setAccessibilityIdentifier("browserSiteDataPanel")
        summary.font = .monospacedDigitSystemFont(ofSize: 10, weight: .regular)
        summary.textColor = theme.text.withAlphaComponent(0.6)
        summary.lineBreakMode = .byTruncatingTail
        summary.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        message.font = .systemFont(ofSize: 11)
        message.textColor = theme.text.withAlphaComponent(0.6)
        let refresh = NSButton()
        EditorHeaderView.style(refresh, "arrow.clockwise", tip: "Read the Cookies and Storage Again", color: theme.text, target: self, action: #selector(refreshPressed), size: 10)
        refresh.identifier = NSUserInterfaceItemIdentifier("browserSiteDataRefresh")
        clearButton.bezelStyle = .recessed
        clearButton.controlSize = .mini
        clearButton.font = .systemFont(ofSize: 10)
        clearButton.target = self
        clearButton.action = #selector(clearPressed)
        clearButton.identifier = NSUserInterfaceItemIdentifier("browserSiteDataClear")
        clearButton.toolTip = "Remove this site's cookies and everything in its localStorage and sessionStorage — asked first"

        let columns: [(String, String, CGFloat)] = [("store", "Store", 96), ("name", "Name", 160), ("value", "Value", 220), ("details", "Details", 220), ("actions", "", 52)]
        for (id, title, width) in columns {
            let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier(id))
            column.title = title
            column.width = width
            column.minWidth = id == "actions" ? 52 : 40
            if id == "actions" { column.maxWidth = 52 }
            table.addTableColumn(column)
        }
        table.columnAutoresizingStyle = .uniformColumnAutoresizingStyle
        table.rowHeight = 18
        table.intercellSpacing = NSSize(width: 6, height: 1)
        table.backgroundColor = theme.background
        table.usesAlternatingRowBackgroundColors = false
        table.dataSource = self
        table.delegate = self
        table.identifier = NSUserInterfaceItemIdentifier("browserSiteDataTable")
        table.setAccessibilityLabel("Cookies and storage")
        let menu = NSMenu()
        menu.delegate = self
        table.menu = menu
        scroll.documentView = table
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.drawsBackground = false

        for view in [summary, refresh, clearButton, scroll, message] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
        }
        NSLayoutConstraint.activate([
            summary.topAnchor.constraint(equalTo: topAnchor, constant: 6),
            summary.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 10),
            summary.trailingAnchor.constraint(lessThanOrEqualTo: refresh.leadingAnchor, constant: -8),
            refresh.trailingAnchor.constraint(equalTo: clearButton.leadingAnchor, constant: -8),
            refresh.centerYAnchor.constraint(equalTo: summary.centerYAnchor),
            clearButton.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -10),
            clearButton.centerYAnchor.constraint(equalTo: summary.centerYAnchor),
            scroll.topAnchor.constraint(equalTo: summary.bottomAnchor, constant: 6),
            scroll.leadingAnchor.constraint(equalTo: leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: trailingAnchor),
            scroll.bottomAnchor.constraint(equalTo: bottomAnchor),
            message.topAnchor.constraint(equalTo: summary.bottomAnchor, constant: 30),
            message.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 12),
            message.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -12),
        ])
        show(nil, hasPage: false)
    }

    // MARK: What shows

    /// A read's answer: nil for a page with no web origin (`hasPage` false:
    /// no page at all). Another origin's rows start masked again.
    package func show(_ snapshot: BrowserSiteData.Snapshot?, hasPage: Bool = true) {
        if snapshot?.origin != self.snapshot?.origin { revealed = [] }
        self.snapshot = snapshot
        revealed.formIntersection(Set(rows.map(\.id)))
        summary.stringValue = snapshot.map(BrowserSiteData.summary) ?? ""
        clearButton.isEnabled = snapshot != nil
        var said: [String] = []
        if let snapshot {
            if snapshot.rows.isEmpty { said.append("No cookies or stored values for \(snapshot.origin).") }
            said += snapshot.notes
        } else {
            said.append(hasPage ? BrowserSiteData.noOrigin : "No page.")
        }
        message.stringValue = said.joined(separator: "\n")
        message.isHidden = said.isEmpty
        table.reloadData()
    }

    /// Every value dropped: the tab no longer shows.
    package func forget() {
        snapshot = nil
        revealed = []
        summary.stringValue = ""
        message.isHidden = true
        table.reloadData()
    }

    /// A row's value as its cell draws it.
    package func shownValue(_ row: BrowserSiteData.Row) -> String {
        BrowserSiteData.shownValue(row, revealed: revealed.contains(row.id))
    }

    /// Show, or Hide again: one row's value.
    package func toggleShown(_ row: BrowserSiteData.Row) {
        if revealed.contains(row.id) { revealed.remove(row.id) } else { revealed.insert(row.id) }
        table.reloadData()
    }

    @objc private func refreshPressed() { onRefresh?() }
    @objc private func clearPressed() { onClear?() }

    @objc private func showPressed(_ sender: NSControl) {
        guard rows.indices.contains(sender.tag) else { return }
        toggleShown(rows[sender.tag])
    }

    @objc private func deletePressed(_ sender: NSControl) {
        guard rows.indices.contains(sender.tag) else { return }
        onDelete?(rows[sender.tag])
    }

    @objc private func showItem(_ sender: NSMenuItem) {
        guard rows.indices.contains(sender.tag) else { return }
        toggleShown(rows[sender.tag])
    }

    @objc private func deleteItem(_ sender: NSMenuItem) {
        guard rows.indices.contains(sender.tag) else { return }
        onDelete?(rows[sender.tag])
    }

    /// A row's menu, as it opens — the scenario's too.
    package func menuTitles(forRow row: Int) -> [String] {
        guard rows.indices.contains(row) else { return [] }
        return [revealed.contains(rows[row].id) ? "Hide Value" : "Show Value", "Delete…"]
    }

    package func menuNeedsUpdate(_ menu: NSMenu) {
        menu.removeAllItems()
        let row = table.clickedRow >= 0 ? table.clickedRow : table.selectedRow
        let titles = menuTitles(forRow: row)
        guard titles.count == 2 else { return }
        for (title, action) in zip(titles, [#selector(showItem(_:)), #selector(deleteItem(_:))]) {
            let item = NSMenuItem(title: title, action: action, keyEquivalent: "")
            item.target = self
            item.tag = row
            menu.addItem(item)
        }
    }

    // MARK: The table

    package func numberOfRows(in tableView: NSTableView) -> Int { rows.count }

    package func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row index: Int) -> NSView? {
        guard let column = tableColumn, rows.indices.contains(index) else { return nil }
        let row = rows[index]
        let id = column.identifier
        let shows = revealed.contains(row.id)
        if id.rawValue == "actions" {
            let cell = tableView.makeView(withIdentifier: id, owner: self) as? BrowserSiteDataActions ?? BrowserSiteDataActions(identifier: id)
            EditorHeaderView.style(
                cell.show, shows ? "eye.slash" : "eye", tip: shows ? "Hide the Value" : "Show the Value", color: theme.text, target: self, action: #selector(showPressed(_:)),
                size: 10)
            EditorHeaderView.style(cell.delete, "trash", tip: "Delete — asked first", color: theme.text, target: self, action: #selector(deletePressed(_:)), size: 10)
            cell.show.tag = index
            cell.delete.tag = index
            cell.show.setAccessibilityLabel(shows ? "Hide the value of \(row.name)" : "Show the value of \(row.name)")
            cell.delete.setAccessibilityLabel("Delete \(row.name)")
            return cell
        }
        let cell =
            tableView.makeView(withIdentifier: id, owner: self) as? NSTextField
            ?? {
                let field = NSTextField(labelWithString: "")
                field.identifier = id
                field.lineBreakMode = .byTruncatingTail
                return field
            }()
        cell.font = .monospacedDigitSystemFont(ofSize: 11, weight: .regular)
        cell.textColor = theme.text.withAlphaComponent(0.85)
        cell.toolTip = nil
        switch id.rawValue {
        case "store": cell.stringValue = row.store.title
        case "name":
            cell.stringValue = row.name
            cell.toolTip = row.name
        case "value":
            cell.stringValue = shownValue(row)
            cell.textColor = theme.text.withAlphaComponent(shows ? 0.85 : 0.5)
        default:
            cell.stringValue = BrowserSiteData.details(row)
            cell.toolTip = cell.stringValue
        }
        return cell
    }
}

/// A Storage row's two buttons: Show and Delete.
@MainActor
final class BrowserSiteDataActions: NSView {
    let show = NSButton()
    let delete = NSButton()

    init(identifier: NSUserInterfaceItemIdentifier) {
        super.init(frame: .zero)
        self.identifier = identifier
        for button in [show, delete] {
            button.translatesAutoresizingMaskIntoConstraints = false
            addSubview(button)
        }
        NSLayoutConstraint.activate([
            show.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 2),
            show.centerYAnchor.constraint(equalTo: centerYAnchor),
            delete.leadingAnchor.constraint(equalTo: show.trailingAnchor, constant: 10),
            delete.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }
}
