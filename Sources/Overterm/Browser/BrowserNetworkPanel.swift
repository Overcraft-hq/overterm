import AppKit

/// The console area's Network tab (Stage 6): the page's requests as a
/// table — status, method, address, type, time — failed ones in the error
/// colour, a filter and a Failed chip over it, the selected request's
/// detail beside it (headers and the request's body, whole: the person is
/// the one looking), and Copy as cURL — masked, or with its credentials
/// once asked.
@MainActor
package final class BrowserNetworkPanel: NSView, NSTableViewDataSource, NSTableViewDelegate, NSSearchFieldDelegate, NSMenuDelegate {
    private let theme: EditorTheme
    private let table = NSTableView()
    private let scroll = NSScrollView()
    private let detail = NSTextView()
    private let detailScroll = NSScrollView()
    private var detailWidth: NSLayoutConstraint!
    private let filterField = NSSearchField()
    private let failedChip = NSButton(title: "Failed", target: nil, action: nil)
    private let summary = NSTextField(labelWithString: "")
    private let unavailable = NSTextField(wrappingLabelWithString: BrowserNetworkRecorder.unavailableText)
    package private(set) var filter = BrowserNetworkFilter()
    private var log = BrowserNetworkLog()
    /// The rows shown, in order — the scenario's.
    package private(set) var rows: [BrowserNetworkLog.Request] = []
    package var onClear: (() -> Void)?
    /// Open in API Client (Stage 8 (b)): the request, and whether with
    /// its credentials (asked first, `confirmAPICredentials`).
    package var onOpenInAPI: ((BrowserNetworkLog.Request, Bool) -> Void)?
    /// Ask Why on a failed request (Stage 8 (c)).
    package var onAskWhy: ((BrowserNetworkLog.Request) -> Void)?

    /// How Open in API Client with Credentials is asked: a modal alert; a
    /// scenario's stand-in.
    package static var confirmAPICredentials: @MainActor (BrowserNetworkLog.Request) -> Bool = { request in
        let alert = NSAlert()
        alert.messageText = "Open this request in the API client with its credentials?"
        alert.informativeText =
            "\(request.method) \(request.url.host ?? "")'s Authorization, cookies and tokens go into the keychain as secrets of the environment picked in the API panel; the request file names them and never holds them. With no environment picked, they are left out."
        alert.addButton(withTitle: "Open with Credentials")
        alert.addButton(withTitle: "Cancel")
        return alert.runModal() == .alertFirstButtonReturn
    }

    /// How Copy with Credentials is asked: a modal alert; a scenario's
    /// stand-in.
    package static var confirmCredentials: @MainActor (BrowserNetworkLog.Request) -> Bool = { request in
        let alert = NSAlert()
        alert.messageText = "Copy this request with its credentials?"
        alert.informativeText =
            "The command will hold \(request.method) \(request.url.host ?? "")'s Authorization, cookies and tokens in plain text on the clipboard, where any app can read them."
        alert.addButton(withTitle: "Copy with Credentials")
        alert.addButton(withTitle: "Cancel")
        return alert.runModal() == .alertFirstButtonReturn
    }

    package init(theme: EditorTheme) {
        self.theme = theme
        super.init(frame: .zero)
        build()
    }

    package required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    private func build() {
        wantsLayer = true
        layer?.backgroundColor = theme.background.cgColor
        clipsToBounds = true
        setAccessibilityIdentifier("browserNetworkPanel")
        filterField.placeholderString = "Filter requests"
        filterField.controlSize = .mini
        filterField.font = .systemFont(ofSize: 10)
        filterField.delegate = self
        filterField.identifier = NSUserInterfaceItemIdentifier("browserNetworkFilter")
        filterField.setAccessibilityLabel("Filter the requests")
        failedChip.setButtonType(.pushOnPushOff)
        failedChip.bezelStyle = .recessed
        failedChip.controlSize = .mini
        failedChip.font = .systemFont(ofSize: 10)
        failedChip.target = self
        failedChip.action = #selector(toggleFailed)
        failedChip.identifier = NSUserInterfaceItemIdentifier("browserNetworkFailed")
        failedChip.toolTip = "Only the requests that failed: an error, or a 4xx or 5xx"
        summary.font = .monospacedDigitSystemFont(ofSize: 10, weight: .regular)
        summary.textColor = theme.text.withAlphaComponent(0.5)
        let clear = NSButton()
        EditorHeaderView.style(clear, "trash", tip: "Clear the Network Log", color: theme.text, target: self, action: #selector(clearLog), size: 10)
        unavailable.font = .systemFont(ofSize: 11)
        unavailable.textColor = theme.text.withAlphaComponent(0.6)
        unavailable.isHidden = true

        let columns: [(String, String, CGFloat)] = [("status", "Status", 56), ("method", "Method", 54), ("name", "Address", 260), ("type", "Type", 70), ("time", "Time", 64)]
        for (id, title, width) in columns {
            let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier(id))
            column.title = title
            column.width = width
            column.minWidth = 36
            if id == "name" { column.resizingMask = .autoresizingMask }
            table.addTableColumn(column)
        }
        table.columnAutoresizingStyle = .lastColumnOnlyAutoresizingStyle
        table.rowHeight = 18
        table.intercellSpacing = NSSize(width: 6, height: 1)
        table.backgroundColor = theme.background
        table.usesAlternatingRowBackgroundColors = false
        table.dataSource = self
        table.delegate = self
        table.identifier = NSUserInterfaceItemIdentifier("browserNetworkTable")
        table.setAccessibilityLabel("Network requests")
        let menu = NSMenu()
        menu.delegate = self
        table.menu = menu
        scroll.documentView = table
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.drawsBackground = false
        detail.isEditable = false
        detail.drawsBackground = true
        detail.backgroundColor = theme.background
        detail.textContainerInset = NSSize(width: 8, height: 6)
        detail.isVerticallyResizable = true
        detail.autoresizingMask = [.width]
        detail.textContainer?.widthTracksTextView = true
        detail.setAccessibilityIdentifier("browserNetworkDetail")
        detailScroll.documentView = detail
        detailScroll.hasVerticalScroller = true
        detailScroll.autohidesScrollers = true

        for view in [filterField, failedChip, summary, clear, scroll, detailScroll, unavailable] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
        }
        detailWidth = detailScroll.widthAnchor.constraint(equalToConstant: 0)
        NSLayoutConstraint.activate([
            filterField.topAnchor.constraint(equalTo: topAnchor, constant: 4),
            filterField.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 8),
            filterField.widthAnchor.constraint(equalToConstant: 160),
            failedChip.leadingAnchor.constraint(equalTo: filterField.trailingAnchor, constant: 6),
            failedChip.centerYAnchor.constraint(equalTo: filterField.centerYAnchor),
            summary.leadingAnchor.constraint(equalTo: failedChip.trailingAnchor, constant: 10),
            summary.centerYAnchor.constraint(equalTo: filterField.centerYAnchor),
            summary.trailingAnchor.constraint(lessThanOrEqualTo: clear.leadingAnchor, constant: -8),
            clear.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -10),
            clear.centerYAnchor.constraint(equalTo: filterField.centerYAnchor),
            scroll.topAnchor.constraint(equalTo: filterField.bottomAnchor, constant: 4),
            scroll.leadingAnchor.constraint(equalTo: leadingAnchor),
            scroll.bottomAnchor.constraint(equalTo: bottomAnchor),
            scroll.trailingAnchor.constraint(equalTo: detailScroll.leadingAnchor),
            detailScroll.topAnchor.constraint(equalTo: scroll.topAnchor),
            detailScroll.bottomAnchor.constraint(equalTo: bottomAnchor),
            detailScroll.trailingAnchor.constraint(equalTo: trailingAnchor),
            detailWidth,
            unavailable.topAnchor.constraint(equalTo: filterField.bottomAnchor, constant: 10),
            unavailable.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 12),
            unavailable.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -12),
        ])
    }

    // MARK: What shows

    /// Whether the page's log comes from the fallback's scripts: said
    /// beside the count, what it can't see in its tooltip.
    package var byScript = false
    /// The count beside the filter, as drawn — the scenario's.
    package var summaryText: String { summary.stringValue }

    /// The page's log now; `available` false says why there is none.
    package func update(_ log: BrowserNetworkLog, available: Bool) {
        self.log = log
        unavailable.isHidden = available
        scroll.isHidden = !available
        let selected = selectedRequest?.id
        rows = filter.shown(log)
        table.reloadData()
        if let selected, let row = rows.firstIndex(where: { $0.id == selected }) {
            table.selectRowIndexes([row], byExtendingSelection: false)
        } else {
            table.deselectAll(nil)
        }
        summary.stringValue =
            available
            ? "\(log.requests.count) request\(log.requests.count == 1 ? "" : "s")" + (log.failedCount > 0 ? " · \(log.failedCount) failed" : "")
                + (byScript ? " · by script" : "") : ""
        summary.toolTip = byScript ? BrowserNetworkRecorder.scriptNote : nil
        showDetail()
    }

    package func setFilter(_ filter: BrowserNetworkFilter) {
        self.filter = filter
        if filterField.stringValue != filter.text { filterField.stringValue = filter.text }
        failedChip.state = filter.failedOnly ? .on : .off
        update(log, available: unavailable.isHidden)
    }

    package var selectedRequest: BrowserNetworkLog.Request? {
        rows.indices.contains(table.selectedRow) ? rows[table.selectedRow] : nil
    }

    package func select(id: Int) {
        guard let row = rows.firstIndex(where: { $0.id == id }) else { return }
        table.selectRowIndexes([row], byExtendingSelection: false)
        showDetail()
    }

    /// What the detail shows — the scenario's.
    package var detailText: String { detail.string }

    private func showDetail() {
        guard let request = selectedRequest else {
            detailWidth.constant = 0
            detail.string = ""
            return
        }
        detailWidth.constant = max(220, bounds.width * 0.45)
        detail.textStorage?.setAttributedString(Self.detail(request, theme: theme))
    }

    /// One request whole, for the person.
    private static func detail(_ request: BrowserNetworkLog.Request, theme: EditorTheme) -> NSAttributedString {
        let out = NSMutableAttributedString()
        let mono = NSFont.monospacedSystemFont(ofSize: 11, weight: .regular)
        let bold = NSFont.monospacedSystemFont(ofSize: 11, weight: .semibold)
        func add(_ text: String, _ font: NSFont = mono, _ color: NSColor = theme.text.withAlphaComponent(0.85)) {
            out.append(NSAttributedString(string: text, attributes: [.font: font, .foregroundColor: color]))
        }
        add("\(request.method) \(request.url.absoluteString)\n", bold)
        add("Status: \(BrowserNetworkText.status(request))", mono, request.isFailed ? theme.error : theme.text.withAlphaComponent(0.85))
        add("  ·  \(request.kind.rawValue)  ·  \(BrowserNetworkText.duration(request))\(request.fromCache ? "  ·  from cache" : "")\n")
        if let error = request.error { add("Error: \(error)\n", mono, theme.error) }
        if let to = request.redirectedTo { add("Redirected to \(to.absoluteString)\n") }
        func block(_ title: String, _ headers: [BrowserNetworkLog.Header]) {
            add("\n\(title)\n", bold)
            if headers.isEmpty { add("  none seen\n") }
            for header in headers { add("  \(header.name): \(header.value)\n") }
        }
        block("Request Headers", request.requestHeaders)
        if request.bodySize != 0 {
            add("\nRequest Body\n", bold)
            if request.bodySize < 0 {
                add("  sent as a stream WebKit doesn't show\n")
            } else if let body = request.body {
                let text = String(data: body, encoding: .utf8) ?? "(\(body.count) bytes, not text)"
                add(text + (body.count < request.bodySize ? "\n  … \(request.bodySize) bytes in all" : "") + "\n")
            } else {
                add("  \(request.bodySize) bytes, no longer kept\n")
            }
        }
        block("Response Headers", request.responseHeaders)
        return out
    }

    // MARK: Copy

    /// Copies `request` as a curl command: masked, or — asked first — with
    /// its credentials. False when the question was declined.
    @discardableResult
    package func copyCurl(_ request: BrowserNetworkLog.Request, withCredentials: Bool) -> Bool {
        if withCredentials, !Self.confirmCredentials(request) { return false }
        let board = ImagePaste.pasteboard
        board.clearContents()
        board.setString(BrowserNetworkText.curl(request, withCredentials: withCredentials), forType: .string)
        return true
    }

    package func menuNeedsUpdate(_ menu: NSMenu) {
        menu.removeAllItems()
        let row = table.clickedRow >= 0 ? table.clickedRow : table.selectedRow
        guard rows.indices.contains(row) else { return }
        func item(_ title: String, _ action: Selector, _ id: String) {
            let item = NSMenuItem(title: title, action: action, keyEquivalent: "")
            item.target = self
            item.tag = row
            item.identifier = NSUserInterfaceItemIdentifier(id)
            menu.addItem(item)
        }
        item("Copy as cURL", #selector(copyMasked(_:)), "browserNetworkCopyCurl")
        item("Copy as cURL with Credentials…", #selector(copyWithCredentials(_:)), "browserNetworkCopyCurlCredentials")
        item("Copy Address", #selector(copyAddress(_:)), "browserNetworkCopyAddress")
        if onOpenInAPI != nil {
            menu.addItem(.separator())
            item("Open in API Client", #selector(openInAPI(_:)), "browserNetworkOpenInAPI")
            item("Open in API Client with Credentials…", #selector(openInAPIWithCredentials(_:)), "browserNetworkOpenInAPICredentials")
        }
        if onAskWhy != nil, rows[row].isFailed {
            menu.addItem(.separator())
            item("Ask Why", #selector(askWhy(_:)), "browserNetworkAskWhy")
            menu.items.last?.image = NSImage(systemSymbolName: "sparkles", accessibilityDescription: nil)
        }
    }

    /// Opens `request` in the API client as a new, unsaved request:
    /// masked, or — asked first — with its credentials kept as secrets.
    /// False when the question was declined.
    @discardableResult
    package func openInAPI(_ request: BrowserNetworkLog.Request, withCredentials: Bool) -> Bool {
        if withCredentials, !Self.confirmAPICredentials(request) { return false }
        onOpenInAPI?(request, withCredentials)
        return true
    }

    @objc private func openInAPI(_ sender: NSMenuItem) {
        guard rows.indices.contains(sender.tag) else { return }
        openInAPI(rows[sender.tag], withCredentials: false)
    }

    @objc private func openInAPIWithCredentials(_ sender: NSMenuItem) {
        guard rows.indices.contains(sender.tag) else { return }
        openInAPI(rows[sender.tag], withCredentials: true)
    }

    @objc private func askWhy(_ sender: NSMenuItem) {
        guard rows.indices.contains(sender.tag) else { return }
        onAskWhy?(rows[sender.tag])
    }

    @objc private func copyMasked(_ sender: NSMenuItem) {
        guard rows.indices.contains(sender.tag) else { return }
        copyCurl(rows[sender.tag], withCredentials: false)
    }

    @objc private func copyWithCredentials(_ sender: NSMenuItem) {
        guard rows.indices.contains(sender.tag) else { return }
        copyCurl(rows[sender.tag], withCredentials: true)
    }

    @objc private func copyAddress(_ sender: NSMenuItem) {
        guard rows.indices.contains(sender.tag) else { return }
        let board = ImagePaste.pasteboard
        board.clearContents()
        board.setString(rows[sender.tag].url.absoluteString, forType: .string)
    }

    @objc private func toggleFailed() {
        var next = filter
        next.failedOnly = failedChip.state == .on
        setFilter(next)
    }

    @objc private func clearLog() { onClear?() }

    package func controlTextDidChange(_ notification: Notification) {
        var next = filter
        next.text = filterField.stringValue
        setFilter(next)
    }

    // MARK: The table

    package func numberOfRows(in tableView: NSTableView) -> Int { rows.count }

    package func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        guard let column = tableColumn, rows.indices.contains(row) else { return nil }
        let request = rows[row]
        let id = column.identifier
        let cell =
            tableView.makeView(withIdentifier: id, owner: self) as? NSTextField
            ?? {
                let field = NSTextField(labelWithString: "")
                field.identifier = id
                field.lineBreakMode = id.rawValue == "name" ? .byTruncatingMiddle : .byTruncatingTail
                return field
            }()
        cell.font = .monospacedDigitSystemFont(ofSize: 11, weight: .regular)
        cell.textColor = request.isFailed ? theme.error : theme.text.withAlphaComponent(request.isFinished ? 0.85 : 0.5)
        switch id.rawValue {
        case "status": cell.stringValue = BrowserNetworkText.status(request)
        case "method": cell.stringValue = request.method
        case "name":
            let name = request.url.lastPathComponent.isEmpty || request.url.path == "/" ? (request.url.host ?? request.url.absoluteString) : request.url.lastPathComponent
            cell.stringValue = name + (request.url.query.map { "?" + $0 } ?? "")
            cell.toolTip = request.url.absoluteString
        case "type": cell.stringValue = request.kind.rawValue
        default: cell.stringValue = BrowserNetworkText.duration(request)
        }
        return cell
    }

    package func tableViewSelectionDidChange(_ notification: Notification) { showDetail() }
}
