import AppKit
import SwiftUI

/// A panel that floats over whatever app is in front without making
/// Overterm the active app (Raycast's way), and takes the keyboard while
/// it shows. Keys the list answers are taken in `sendEvent`, before the
/// search field sees them.
final class ClipboardFloatingPanel: NSPanel {
    var keyHandler: (@MainActor (NSEvent) -> Bool)?

    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { false }

    override func sendEvent(_ event: NSEvent) {
        if event.type == .keyDown, keyHandler?(event) == true { return }
        super.sendEvent(event)
    }
}

/// The panel's own state: which list, which row, a secret shown, a
/// snippet's values.
@MainActor
package final class ClipboardPanelState: ObservableObject {
    package enum Mode: String, CaseIterable, Identifiable {
        case history, snippets
        package var id: String { rawValue }
        package var title: String { self == .history ? "History" : "Snippets" }
    }

    @Published package var mode: Mode = .history {
        didSet {
            if mode != oldValue {
                selection = 0
                values = [:]
            }
        }
    }
    @Published package var selection = 0 {
        didSet {
            if selection != oldValue {
                revealed = nil
                values = [:]
            }
        }
    }
    /// The secret item shown, until another row is picked.
    @Published package var revealed: Int64?
    /// A snippet's `{{name}}` values, typed in the detail.
    @Published package var values: [String: String] = [:]

    package init() {}

    package func reset() {
        mode = .history
        selection = 0
        revealed = nil
        values = [:]
    }

    /// The selection moved by `step`, kept inside `count` rows.
    package func move(_ step: Int, count: Int) {
        guard count > 0 else { return }
        selection = min(max(selection + step, 0), count - 1)
    }
}

/// The history's panel: opened by its key over any app, closed by Esc, by
/// a pick, or when it loses the keyboard. Enter pastes into the app that
/// was in front (`ClipboardHistory.paste`).
@MainActor
package final class ClipboardPanelController: NSObject, NSWindowDelegate {
    package let history: ClipboardHistory
    package let state = ClipboardPanelState()
    private var panel: ClipboardFloatingPanel?
    /// Where a pick goes, decided as the panel opened.
    package private(set) var target: ClipboardPasteTarget = .app(nil)

    package init(history: ClipboardHistory = .shared) {
        self.history = history
        super.init()
    }

    package var isShown: Bool { panel?.isVisible == true }

    package func toggle() { isShown ? hide() : show() }

    package func show() {
        guard history.active else { return }
        target = history.pasteTarget()
        history.query = ""
        history.note = nil
        state.reset()
        history.trim()
        history.refreshAccessibility()
        _ = history.snippetStore()
        let panel = self.panel ?? make()
        self.panel = panel
        let screen = NSScreen.screens.first { NSMouseInRect(NSEvent.mouseLocation, $0.frame, false) } ?? NSScreen.main
        if let screen {
            let size = panel.frame.size
            panel.setFrameOrigin(NSPoint(x: screen.visibleFrame.midX - size.width / 2, y: screen.visibleFrame.midY - size.height / 2 + screen.visibleFrame.height * 0.08))
        }
        panel.orderFrontRegardless()
        panel.makeKey()
    }

    package func hide() {
        panel?.orderOut(nil)
    }

    /// The panel itself, for a scenario's checks.
    package var window: NSWindow? { panel }

    package func windowDidResignKey(_ notification: Notification) { hide() }

    private func make() -> ClipboardFloatingPanel {
        let panel = ClipboardFloatingPanel(
            contentRect: NSRect(x: 0, y: 0, width: 780, height: 480), styleMask: [.nonactivatingPanel, .titled, .fullSizeContentView, .resizable],
            backing: .buffered, defer: false)
        panel.titleVisibility = .hidden
        panel.titlebarAppearsTransparent = true
        panel.isMovableByWindowBackground = true
        panel.level = .floating
        panel.hidesOnDeactivate = false
        panel.becomesKeyOnlyIfNeeded = false
        panel.isReleasedWhenClosed = false
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .transient]
        panel.minSize = NSSize(width: 560, height: 320)
        panel.setAccessibilityIdentifier("clipboard.panel")
        panel.contentView = NSHostingView(rootView: ClipboardPanelView(controller: self, history: history, state: state))
        panel.delegate = self
        panel.keyHandler = { [weak self] event in self?.key(event) ?? false }
        return panel
    }

    // MARK: Rows

    package var shownSnippets: [Snippet] {
        guard let store = history.snippets else { return [] }
        return SnippetStore.matching(store.snippets, filter: history.query)
    }

    package var rowCount: Int { state.mode == .history ? history.items.count : shownSnippets.count }

    package var selectedItem: ClipItem? { state.mode == .history ? history.items[safe: state.selection] : nil }
    package var selectedSnippet: Snippet? { state.mode == .snippets ? shownSnippets[safe: state.selection] : nil }

    // MARK: Keys

    /// The list's keys: ↑ ↓ move, Return pastes, Esc closes, Tab switches
    /// the list (but in a snippet's fields), and the panel's own pin and
    /// delete. Anything else is the search field's.
    package func key(_ event: NSEvent) -> Bool {
        let flags = event.modifierFlags.intersection([.command, .control, .option, .shift])
        switch Int(event.keyCode) {
        case 53:
            hide()
        case 125:
            state.move(1, count: rowCount)
        case 126:
            state.move(-1, count: rowCount)
        case 36, 76:
            pasteSelection()
        case 48 where flags.isEmpty || flags == .shift:
            guard selectedSnippet?.placeholders.isEmpty ?? true else { return false }
            state.mode = state.mode == .history ? .snippets : .history
        case 35 where flags == .command:
            guard let item = selectedItem else { return true }
            history.togglePin(item)
        case 51 where flags == .command:
            guard let item = selectedItem else { return true }
            history.delete(item)
        default:
            return false
        }
        return true
    }

    /// The selected row, pasted where the panel was opened over.
    package func pasteSelection() {
        if let item = selectedItem {
            history.paste(item, into: target) { [weak self] in self?.hide() }
        } else if let snippet = selectedSnippet {
            history.paste(text: snippet.filled(with: state.values), into: target) { [weak self] in self?.hide() }
        }
    }
}

/// Signalbox's list and detail: the history (pinned first) or Overterm's
/// snippets on the left, the selection's preview on the right.
struct ClipboardPanelView: View {
    let controller: ClipboardPanelController
    @ObservedObject var history: ClipboardHistory
    @ObservedObject var state: ClipboardPanelState
    @FocusState private var searching: Bool

    var body: some View {
        VStack(spacing: 0) {
            top
            Divider()
            if history.needsAccessibility { accessibilityBanner }
            if let note = history.note, !history.needsAccessibility { noteBanner(note) }
            HStack(spacing: 0) {
                list.frame(width: 300)
                Divider()
                detail.frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            Divider()
            footer
        }
        .background(.regularMaterial)
        .onAppear { searching = true }
    }

    private var top: some View {
        HStack(spacing: 8) {
            Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
            TextField(state.mode == .history ? "Search the clipboard history" : "Search snippets", text: $history.query)
                .textFieldStyle(.plain)
                .font(.system(size: 15))
                .focused($searching)
                .accessibilityIdentifier("clipboard.search")
            Picker("List", selection: $state.mode) {
                ForEach(ClipboardPanelState.Mode.allCases) { Text($0.title).tag($0) }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .frame(width: 180)
            .accessibilityIdentifier("clipboard.mode")
        }
        .padding(.horizontal, 14)
        .padding(.top, 14)
        .padding(.bottom, 10)
    }

    private var accessibilityBanner: some View {
        HStack(spacing: 10) {
            Image(systemName: "hand.raised.fill").foregroundStyle(.orange)
            VStack(alignment: .leading, spacing: 1) {
                Text("Copied to the clipboard — paste it where you were").font(.callout.weight(.semibold))
                Text("Pasting it for you needs Accessibility: Overterm presses the paste key in the app you were in, which only an app you allow may do.")
                    .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
            Spacer()
            Button("Enable…") { history.requestAccessibility() }
                .accessibilityIdentifier("clipboard.enableAccessibility")
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 8)
        .background(Color.orange.opacity(0.12))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("clipboard.accessibility")
    }

    private func noteBanner(_ note: String) -> some View {
        HStack(spacing: 6) {
            Image(systemName: "hand.raised")
            Text(verbatim: note).fixedSize(horizontal: false, vertical: true)
            Spacer()
            Button("Dismiss") { history.note = nil }.buttonStyle(.borderless)
        }
        .font(.caption)
        .foregroundStyle(.secondary)
        .padding(.horizontal, 14)
        .padding(.vertical, 6)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("clipboard.note")
    }

    // MARK: The list

    @ViewBuilder private var list: some View {
        switch state.mode {
        case .history:
            if history.items.isEmpty {
                empty(history.query.isEmpty ? "Nothing copied yet. What you copy from now on shows here." : "Nothing kept matches.")
            } else {
                rows(count: history.items.count) { index in historyRow(history.items[index], index: index) }
            }
        case .snippets:
            let snippets = controller.shownSnippets
            if snippets.isEmpty {
                empty(history.query.isEmpty ? "No snippets yet. Overterm's Snippets panel makes them." : "No snippet matches.")
            } else {
                rows(count: snippets.count) { index in snippetRow(snippets[index], index: index) }
            }
        }
    }

    private func rows<Row: View>(count: Int, @ViewBuilder row: @escaping (Int) -> Row) -> some View {
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 1) {
                    ForEach(0..<count, id: \.self) { index in row(index).id(index) }
                }
                .padding(6)
            }
            .onChange(of: state.selection) { _, selection in proxy.scrollTo(selection) }
        }
    }

    private func empty(_ text: String) -> some View {
        Text(verbatim: text).font(.callout).foregroundStyle(.secondary).multilineTextAlignment(.center).padding(24)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func select(_ index: Int, paste: Bool) {
        state.selection = index
        if paste { controller.pasteSelection() }
    }

    private func historyRow(_ item: ClipItem, index: Int) -> some View {
        let pinnedEnd = item.pinned && !(history.items[safe: index + 1]?.pinned ?? true)
        return VStack(spacing: 0) {
            HStack(spacing: 8) {
                Image(systemName: item.secret ? "lock.fill" : item.kind.symbol).foregroundStyle(.secondary).frame(width: 18)
                VStack(alignment: .leading, spacing: 1) {
                    Text(verbatim: item.secret ? ClipboardFormat.hidden : ClipboardFormat.line(item.text)).lineLimit(1).truncationMode(.tail)
                    Text(verbatim: ClipboardPanelView.byline(item)).font(.caption2).foregroundStyle(.secondary).lineLimit(1)
                }
                Spacer(minLength: 4)
                if item.pinned { Image(systemName: "pin.fill").font(.caption2).foregroundStyle(.orange) }
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 5)
            .background(RoundedRectangle(cornerRadius: 6).fill(index == state.selection ? Color.primary.opacity(0.12) : .clear))
            .contentShape(Rectangle())
            .onTapGesture(count: 2) { select(index, paste: true) }
            .onTapGesture { select(index, paste: false) }
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(index == state.selection ? .isSelected : [])
            .accessibilityIdentifier("clipboard.row.\(index)")
            if pinnedEnd { Divider().padding(.vertical, 4) }
        }
    }

    private func snippetRow(_ snippet: Snippet, index: Int) -> some View {
        HStack(spacing: 8) {
            Image(systemName: "text.badge.star").foregroundStyle(.secondary).frame(width: 18)
            VStack(alignment: .leading, spacing: 1) {
                Text(verbatim: snippet.name).lineLimit(1)
                Text(verbatim: ClipboardFormat.line(snippet.command)).font(.caption2).foregroundStyle(.secondary).lineLimit(1)
            }
            Spacer(minLength: 4)
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 5)
        .background(RoundedRectangle(cornerRadius: 6).fill(index == state.selection ? Color.primary.opacity(0.12) : .clear))
        .contentShape(Rectangle())
        .onTapGesture(count: 2) { select(index, paste: true) }
        .onTapGesture { select(index, paste: false) }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("clipboard.snippet.\(index)")
    }

    /// "Safari · 3 min. ago".
    static func byline(_ item: ClipItem) -> String {
        let formatter = RelativeDateTimeFormatter()
        formatter.unitsStyle = .abbreviated
        let when = formatter.localizedString(for: item.createdAt, relativeTo: Date())
        return item.appName.isEmpty ? when : "\(item.appName) · \(when)"
    }

    // MARK: The detail

    @ViewBuilder private var detail: some View {
        if let item = controller.selectedItem {
            itemDetail(item)
        } else if let snippet = controller.selectedSnippet {
            snippetDetail(snippet)
        } else {
            empty("Nothing selected")
        }
    }

    private func itemDetail(_ item: ClipItem) -> some View {
        let hidden = item.secret && state.revealed != item.id
        return VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 6) {
                Image(systemName: item.kind.symbol)
                Text(verbatim: item.kind.label).font(.headline)
                if item.secret {
                    Label("Looks like a password or a token", systemImage: "lock.fill").font(.caption).foregroundStyle(.secondary)
                }
                Spacer()
                if item.secret {
                    Button(hidden ? "Show" : "Hide") { state.revealed = hidden ? item.id : nil }
                        .accessibilityIdentifier("clipboard.reveal")
                }
            }
            Divider()
            if hidden {
                Text(verbatim: ClipboardFormat.hidden).font(.system(.body, design: .monospaced)).foregroundStyle(.secondary)
                    .accessibilityIdentifier("clipboard.detail.hidden")
            } else {
                content(item)
            }
            Spacer(minLength: 0)
            Divider()
            VStack(alignment: .leading, spacing: 2) {
                if !item.appName.isEmpty { fact("Copied in", item.appName) }
                fact("When", item.createdAt.formatted(date: .abbreviated, time: .shortened))
                if item.kind != .image && !hidden { fact("Size", "\(item.text.count) characters · \(ClipboardFormat.bytes(item.text.utf8.count))") }
            }
        }
        .padding(14)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }

    @ViewBuilder private func content(_ item: ClipItem) -> some View {
        switch item.kind {
        case .image:
            if let data = history.image(for: item), let image = NSImage(data: data) {
                Image(nsImage: image).resizable().scaledToFit().frame(maxWidth: .infinity, maxHeight: 260).clipShape(RoundedRectangle(cornerRadius: 6))
            } else {
                Text(verbatim: item.text).foregroundStyle(.secondary)
            }
        case .color:
            HStack(spacing: 12) {
                RoundedRectangle(cornerRadius: 8)
                    .fill(ClipKind.components(item.text).map { Color(.sRGB, red: $0.red, green: $0.green, blue: $0.blue, opacity: $0.alpha) } ?? .gray)
                    .frame(width: 72, height: 72)
                    .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(Color.primary.opacity(0.15)))
                Text(verbatim: item.text).font(.system(.body, design: .monospaced)).textSelection(.enabled)
            }
        case .link:
            VStack(alignment: .leading, spacing: 6) {
                Text(verbatim: item.text).font(.system(.body, design: .monospaced)).textSelection(.enabled).lineLimit(6).truncationMode(.middle)
                if let url = URL(string: item.text.trimmingCharacters(in: .whitespacesAndNewlines)), url.scheme != nil {
                    Button("Open Link") { NSWorkspace.shared.open(url) }.buttonStyle(.link).font(.caption)
                }
            }
        case .text, .file:
            ScrollView {
                Text(verbatim: item.text)
                    .font(.system(.body, design: item.kind == .file ? .monospaced : .default))
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
    }

    private func snippetDetail(_ snippet: Snippet) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 6) {
                Image(systemName: "text.badge.star")
                Text(verbatim: snippet.name).font(.headline)
                Spacer()
            }
            Divider()
            ForEach(snippet.placeholders, id: \.self) { name in
                HStack {
                    Text(verbatim: name).font(.caption).foregroundStyle(.secondary).frame(width: 90, alignment: .leading)
                    TextField(name, text: Binding(get: { state.values[name] ?? "" }, set: { state.values[name] = $0 }))
                        .textFieldStyle(.roundedBorder)
                        .accessibilityIdentifier("clipboard.snippet.value.\(name)")
                }
            }
            ScrollView {
                Text(verbatim: snippet.filled(with: state.values)).font(.system(.body, design: .monospaced)).textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            Spacer(minLength: 0)
        }
        .padding(14)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }

    private func fact(_ label: String, _ value: String) -> some View {
        HStack {
            Text(verbatim: label).foregroundStyle(.secondary)
            Spacer()
            Text(verbatim: value).lineLimit(1).truncationMode(.middle)
        }
        .font(.caption2)
    }

    private var footer: some View {
        HStack(spacing: 14) {
            Text(verbatim: ClipboardPanelView.destination(controller.target)).lineLimit(1).truncationMode(.middle)
            Spacer()
            Text(verbatim: state.mode == .history ? "↩ Paste · ⌘P Pin · ⌘⌫ Delete · ⇥ Snippets · ⎋ Close" : "↩ Paste · ⇥ History · ⎋ Close")
        }
        .font(.caption)
        .foregroundStyle(.secondary)
        .padding(.horizontal, 14)
        .padding(.vertical, 7)
    }

    /// Where Return pastes: "Pastes into Safari", "into the terminal pane".
    static func destination(_ target: ClipboardPasteTarget) -> String {
        switch target {
        case .terminal: "Pastes into the terminal pane you were in"
        case .overterm: "Pastes into Overterm"
        case .app(let app): app?.localizedName.map { "Pastes into \($0)" } ?? "Copies to the clipboard"
        }
    }
}
