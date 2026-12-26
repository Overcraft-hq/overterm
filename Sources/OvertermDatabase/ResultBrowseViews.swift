import AppKit
import SwiftUI

/// The bar over one table's rows: the statement's WHERE, typed here and run
/// on the server by ↩, and its ORDER BY. What it won't run and what the
/// server said are under it; the rows before stay.
struct ResultFilterBar: View {
    @ObservedObject var console: SQLConsole
    @ObservedObject var browse: ResultBrowse
    @ObservedObject var theme: ChromeTheme
    let run: SQLConsole.Run
    let read: TableBrowse

    private var draft: String { browse.bars[run.id]?.draft ?? read.filter }
    private var changed: Bool { draft.trimmingCharacters(in: .whitespaces) != read.filter }

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 6) {
                Text(verbatim: "WHERE").font(.system(size: ChromeText.supporting.size, weight: .semibold, design: .monospaced)).foregroundStyle(theme.text3).fixedSize()
                BrowseField(
                    text: Binding(get: { draft }, set: { browse.bars[run.id, default: .init()].draft = $0 }),
                    placeholder: "a condition, like total > 100 — ↩ runs it on the server", theme: theme, wantsKeyboard: { browse.takes(.filter) },
                    complete: { before in
                        TableBrowse.completion(before: before, columns: run.result?.columns ?? [], dialect: read.dialect).map { found in
                            (
                                found.typed,
                                found.columns.map { name in
                                    let at = run.result?.columns.firstIndex(of: name)
                                    return .init(
                                        label: name, insert: read.dialect.plainReference(name), kind: .column,
                                        detail: at.flatMap { run.result?.types[safe: $0] } ?? "")
                                }
                            )
                        }
                    },
                    onSubmit: { Task { await console.filter(run.id, by: draft) } }, onCancel: { console.closeFilter(run.id) },
                    onMove: { if $0 > 0 { browse.ask(.grid) } }
                )
                .accessibilityLabel("Filter")
                .accessibilityIdentifier("consoleFilterField")
                if console.isBrowsing(run) {
                    ProgressView().controlSize(.mini)
                } else if changed {
                    Text(verbatim: "not run").font(.system(size: ChromeText.supporting.size)).foregroundStyle(theme.orangeText).fixedSize()
                        .help("What is typed isn't the statement's yet: ↩ runs it, Esc drops it")
                }
                if !draft.isEmpty || !read.filter.isEmpty {
                    clear("Clear Filter", "Run the statement with no WHERE", id: "consoleFilterClear") { Task { await console.filter(run.id, by: "") } }
                }
                if !read.sort.isEmpty {
                    Rectangle().fill(theme.border).frame(width: 1, height: 12)
                    Text(verbatim: "ORDER BY").font(.system(size: ChromeText.supporting.size, weight: .semibold, design: .monospaced)).foregroundStyle(theme.text3)
                        .fixedSize()
                    let order = read.sort.map(\.text).joined(separator: ", ")
                    Text(verbatim: order).font(.system(size: ChromeText.body.size, design: .monospaced)).foregroundStyle(theme.text).lineLimit(1)
                        .truncationMode(.tail).frame(maxWidth: 200, alignment: .leading).fixedSize(horizontal: true, vertical: false).help(order)
                        .accessibilityIdentifier("consoleOrder")
                    clear("Clear Sort", "Run the statement with no ORDER BY", id: "consoleOrderClear") { Task { await console.clearSort(run.id) } }
                }
            }
            .frame(height: ChromeMetrics.row(24))
            if let error = browse.bars[run.id]?.error {
                Text(verbatim: error).font(.system(size: ChromeText.supporting.size)).foregroundStyle(DiffColors.removed).lineLimit(3).textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true).help(error).padding(.bottom, 4)
                    .accessibilityIdentifier("consoleFilterError")
            }
        }
        .padding(.horizontal, 8)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func clear(_ label: String, _ help: String, id: String, _ act: @escaping () -> Void) -> some View {
        Button(action: act) { Image(systemName: "xmark.circle.fill").font(.system(size: ChromeText.supporting.size)) }
            .buttonStyle(.plain).foregroundStyle(theme.text3).disabled(console.isRunning).help(help).accessibilityLabel(label).accessibilityIdentifier(id)
    }
}

/// The columns, each ticked or not: ↑ ↓ and ↩ from its field.
struct ResultColumnsList: View {
    @ObservedObject var browse: ResultBrowse
    @ObservedObject var theme: ChromeTheme
    let columns: [String]
    let types: [String]
    let key: String
    @State private var search = ""
    @State private var picked = 0

    var body: some View {
        let order = browse.order(columns, key: key)
        let found = order.filter { ResultRecordView.matches(columns[$0], search) }
        let shown = Set(browse.shown(columns, key: key))
        VStack(alignment: .leading, spacing: 6) {
            PaletteField(
                text: $search, onMove: { step in picked = found.isEmpty ? 0 : min(max(0, picked + step), found.count - 1) },
                onSubmit: { _ in toggle(found[safe: picked], shown) }, onCancel: { close() }, placeholder: "Columns", textColor: NSColor(theme.text), focusesOnAppear: true,
                fontSize: 12
            )
            .frame(height: ChromeMetrics.row(22))
            .accessibilityIdentifier("columnsSearch")
            Rectangle().fill(theme.border).frame(height: 1)
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        ForEach(Array(found.enumerated()), id: \.element) { at, index in
                            row(index, shown: shown.contains(index), picked: at == picked)
                                .onTapGesture {
                                    picked = at
                                    toggle(index, shown)
                                }
                                .id(index)
                        }
                        if found.isEmpty { Text("No column of that name").font(.system(size: ChromeText.body.size)).foregroundStyle(theme.text3).padding(6) }
                    }
                }
                .onChange(of: picked) { _, at in if let index = found[safe: at] { proxy.scrollTo(index) } }
            }
            .frame(height: min(280, CGFloat(max(1, found.count)) * ChromeMetrics.row(22)))
            Rectangle().fill(theme.border).frame(height: 1)
            HStack(spacing: 8) {
                Text(verbatim: browse.said ?? "\(shown.count) of \(columns.count) shown").font(.system(size: ChromeText.supporting.size))
                    .foregroundStyle(browse.said == nil ? theme.text3 : theme.orangeText).lineLimit(1)
                Spacer(minLength: 0)
                Button("Show All") { browse.showAll(key: key) }.controlSize(.small).disabled(shown.count == columns.count)
                    .accessibilityIdentifier("columnsShowAll")
            }
        }
        .padding(8)
        .frame(width: 260)
        .background(theme.panelGround)
        .environment(\.colorScheme, theme.isDark ? .dark : .light)
        .onChange(of: search) { _, _ in picked = 0 }
        .onAppear { browse.said = nil }
    }

    private func close() {
        browse.listingColumns = false
        browse.ask(.grid)
    }

    private func toggle(_ index: Int?, _ shown: Set<Int>) {
        guard let index else { return }
        browse.said = nil
        browse.setHidden(shown.contains(index), index, of: columns, key: key)
    }

    private func row(_ index: Int, shown: Bool, picked: Bool) -> some View {
        HStack(spacing: 6) {
            Image(systemName: shown ? "checkmark.square.fill" : "square").font(.system(size: ChromeText.body.size))
                .foregroundStyle(shown ? theme.accentText : theme.text3)
            Text(verbatim: columns[index]).font(.system(size: ChromeText.body.size, design: .monospaced)).foregroundStyle(shown ? theme.text : theme.text2).lineLimit(1)
            Spacer(minLength: 4)
            Text(verbatim: types[safe: index] ?? "").font(.system(size: ChromeText.supporting.size)).foregroundStyle(theme.text3).lineLimit(1)
        }
        .padding(.horizontal, 6)
        .frame(height: ChromeMetrics.row(22))
        .background(RoundedRectangle(cornerRadius: ChromeRadius.control).fill(picked ? theme.selected : .clear))
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(shown ? [.isButton, .isSelected] : .isButton)
    }
}

/// The selected row as a record: a name and a value a line, as the grid
/// shows them, the picked one whole under its name. ↑ ↓ walk from its field,
/// ↩ goes to that column in the rows, Esc back to them.
struct ResultRecordView: View {
    @ObservedObject var console: SQLConsole
    @ObservedObject var browse: ResultBrowse
    @ObservedObject var theme: ChromeTheme
    let run: SQLConsole.Run
    let selection: ResultSelection?
    let shown: [Int]
    @State private var search = ""
    @State private var picked: Int?

    /// A column's name holding every word. Pure.
    nonisolated static func matches(_ name: String, _ search: String) -> Bool {
        search.split(whereSeparator: \.isWhitespace).allSatisfy { name.localizedCaseInsensitiveContains($0) }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let selection, !selection.record.isEmpty, selection.columns == run.result?.columns {
                let fields = fields(selection)
                let current = current(fields)
                HStack(spacing: 6) {
                    BrowseField(
                        text: $search, placeholder: "Field", theme: theme, wantsKeyboard: { browse.takes(.record) },
                        onSubmit: { go(self.current(self.fields(selection))) }, onCancel: { browse.ask(.grid) },
                        onMove: { step in
                            let fields = self.fields(selection)
                            guard let at = self.current(fields).flatMap(fields.firstIndex(of:)) else { return }
                            picked = fields[min(max(0, at + step), fields.count - 1)]
                        }
                    )
                    .accessibilityLabel("Find a Field")
                    .accessibilityIdentifier("recordSearch")
                    Text(verbatim: "Row \((selection.place ?? 0) + 1)\(selection.rows.count > 1 ? " of \(selection.rows.count) selected" : "")")
                        .font(.system(size: ChromeText.supporting.size)).foregroundStyle(theme.text3).lineLimit(1).fixedSize()
                }
                .padding(.horizontal, 8)
                .frame(height: ChromeMetrics.row(24))
                Rectangle().fill(theme.border.opacity(0.6)).frame(height: 1)
                ScrollViewReader { proxy in
                    ScrollView {
                        LazyVStack(alignment: .leading, spacing: 0) {
                            ForEach(fields, id: \.self) { index in
                                field(index, selection: selection, picked: index == current).id(index)
                            }
                            if fields.isEmpty { Text("No field of that name").font(.system(size: ChromeText.supporting.size)).foregroundStyle(theme.text3).padding(8) }
                        }
                        .padding(4)
                    }
                    .onChange(of: picked) { _, index in if let index { proxy.scrollTo(index) } }
                }
                // The grid's column, picked there, is the field here.
                .onChange(of: selection.column) { _, column in if let column { picked = column } }
                .onAppear { picked = selection.column }
            } else {
                Text("Select a row to read it as a record.").font(.system(size: ChromeText.supporting.size)).foregroundStyle(theme.text3).padding(8)
                Spacer(minLength: 0)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("consoleInspector")
    }

    /// The fields found: those shown first, as on screen, the hidden after them.
    private func fields(_ selection: ResultSelection) -> [Int] {
        (shown + selection.columns.indices.filter { !shown.contains($0) }).filter { Self.matches(selection.columns[$0], search) }
    }

    private func current(_ fields: [Int]) -> Int? { picked.flatMap { fields.contains($0) ? $0 : nil } ?? fields.first }

    private func go(_ index: Int?) {
        guard let index else { return }
        // A hidden column gone to is shown.
        if !shown.contains(index), let columns = run.result?.columns { browse.setHidden(false, index, of: columns, key: console.layoutKey(run)) }
        browse.go(to: index)
    }

    private func field(_ index: Int, selection: ResultSelection, picked: Bool) -> some View {
        let name = selection.columns[index]
        let value = selection.record[safe: index] ?? nil
        let text = value?.text
        let secret = Secrets.isSecretColumn(name)
        // One line says it all, or the whole value goes under the name.
        let long = text.map { $0.count > 24 || $0.contains(where: \.isNewline) } ?? false
        return VStack(alignment: .leading, spacing: 2) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Text(verbatim: name).font(.system(size: ChromeText.supporting.size, weight: .medium)).foregroundStyle(theme.text2).lineLimit(1).truncationMode(.middle)
                    .frame(maxWidth: 110, alignment: .leading)
                if !shown.contains(index) {
                    Image(systemName: "eye.slash").font(.system(size: ChromeText.label.size)).foregroundStyle(theme.text3).help("Hidden in the rows").accessibilityLabel("Hidden in the rows")
                }
                Spacer(minLength: 4)
                if !(picked && long) { said(value) }
            }
            if picked, long, let text {
                Text(verbatim: ValueInspector.pretty(text)).font(.system(size: ChromeText.supporting.size, design: .monospaced)).foregroundStyle(theme.text)
                    .fixedSize(horizontal: false, vertical: true).frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .padding(.horizontal, 6)
        .padding(.vertical, 4)
        .background(RoundedRectangle(cornerRadius: ChromeRadius.control).fill(picked ? theme.selected : .clear))
        .contentShape(Rectangle())
        .onTapGesture { self.picked = index }
        .contextMenu {
            // A secret's copy is marked, as the grid's is.
            Button("Copy Value") { PasteboardMarks.write(text ?? "", secret: secret) }.disabled(text == nil)
            Button("Copy Name") { PasteboardMarks.write(name, secret: false) }
            Button("Go to Column") { go(index) }
        }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(picked ? .isSelected : [])
    }

    /// The value on one line, as its cell says it.
    private func said(_ value: CellValue?) -> some View {
        let (text, plain): (String, Bool) =
            switch value {
            case .text(let string)?: (String(string.prefix(300)).replacingOccurrences(of: "\n", with: "⏎ "), true)
            case .null?: ("NULL", false)
            case .absent?: ("(removed)", false)
            case nil: ("DEFAULT", false)
            }
        return Text(verbatim: text).font(.system(size: ChromeText.supporting.size, design: .monospaced)).foregroundStyle(plain ? theme.text : theme.text3).lineLimit(1)
            .truncationMode(.tail)
    }
}

/// A one-line field for SQL and names: no smart quotes, the columns
/// completed under the caret, and ↩, Esc, ↑ ↓ answered by its owner.
struct BrowseField: NSViewRepresentable {
    @Binding var text: String
    let placeholder: String
    @ObservedObject var theme: ChromeTheme
    /// Whether the keyboard was asked here (`ResultBrowse.takes`).
    let wantsKeyboard: () -> Bool
    /// What the text before the caret may go on as; nil: nothing is completed.
    var complete: ((String) -> (typed: String, candidates: [SQLCompletion.Candidate])?)? = nil
    let onSubmit: () -> Void
    let onCancel: () -> Void
    var onMove: (Int) -> Void = { _ in }

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeNSView(context: Context) -> NSTextField {
        let field = NSTextField()
        field.isBordered = false
        field.drawsBackground = false
        field.focusRingType = .none
        field.usesSingleLineMode = true
        field.cell?.isScrollable = true
        field.cell?.wraps = false
        field.lineBreakMode = .byClipping
        field.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        field.setContentHuggingPriority(.defaultLow, for: .horizontal)
        field.delegate = context.coordinator
        return field
    }

    func updateNSView(_ field: NSTextField, context: Context) {
        context.coordinator.owner = self
        // Marked text (an input method's) is never written over.
        if field.stringValue != text, (field.currentEditor() as? NSTextView)?.hasMarkedText() != true { field.stringValue = text }
        let font = NSFont.monospacedSystemFont(ofSize: ChromeText.body.size, weight: .regular)
        field.font = font
        field.textColor = NSColor(theme.text)
        field.placeholderAttributedString = NSAttributedString(string: placeholder, attributes: [.foregroundColor: NSColor(theme.text3), .font: font])
        if wantsKeyboard() { PaletteField.focus(field) }
    }

    static func dismantleNSView(_ field: NSTextField, coordinator: Coordinator) { coordinator.dismiss() }

    @MainActor final class Coordinator: NSObject, NSTextFieldDelegate {
        var owner: BrowseField
        private var popup: CompletionPopup?
        private var offered: [SQLCompletion.Candidate] = []
        private var typed = ""
        private weak var field: NSTextField?

        init(_ owner: BrowseField) { self.owner = owner }

        func controlTextDidBeginEditing(_ notification: Notification) {
            guard let editor = (notification.object as? NSTextField)?.currentEditor() as? NSTextView else { return }
            // SQL's quotes are straight.
            editor.isAutomaticQuoteSubstitutionEnabled = false
            editor.isAutomaticDashSubstitutionEnabled = false
            editor.isAutomaticTextReplacementEnabled = false
            editor.isAutomaticSpellingCorrectionEnabled = false
        }

        func controlTextDidChange(_ notification: Notification) {
            guard let field = notification.object as? NSTextField else { return }
            self.field = field
            owner.text = field.stringValue
            offer(field)
        }

        func controlTextDidEndEditing(_ notification: Notification) { dismiss() }

        private func offer(_ field: NSTextField) {
            guard let complete = owner.complete, let editor = field.currentEditor() as? NSTextView, !editor.hasMarkedText(), let window = field.window else { return dismiss() }
            let caret = editor.selectedRange()
            guard caret.length == 0, let found = complete((editor.string as NSString).substring(to: caret.location)), !found.candidates.isEmpty else { return dismiss() }
            offered = Array(found.candidates.prefix(100))
            typed = found.typed
            let popup = self.popup ?? CompletionPopup(theme: EditorTheme(background: NSColor(owner.theme.panelGround)))
            self.popup = popup
            popup.onChoose = { [weak self] index in self?.choose(index) }
            let start = NSRange(location: caret.location - (typed as NSString).length, length: 0)
            popup.show(
                offered.map { EditorListItem(title: $0.label, detail: $0.detail, badge: "col") }, details: offered.map(\.detail),
                at: editor.firstRect(forCharacterRange: start, actualRange: nil), in: window)
        }

        func dismiss() {
            popup?.hide()
            offered = []
        }

        private func choose(_ index: Int) {
            guard let candidate = offered[safe: index], let field, let editor = field.currentEditor() as? NSTextView else { return dismiss() }
            let caret = editor.selectedRange().location
            let length = (typed as NSString).length
            guard caret >= length else { return dismiss() }
            editor.insertText(candidate.insert, replacementRange: NSRange(location: caret - length, length: length))
            dismiss()
        }

        func control(_ control: NSControl, textView: NSTextView, doCommandBy selector: Selector) -> Bool {
            let offering = popup?.isVisible == true && !offered.isEmpty
            switch selector {
            case #selector(NSResponder.moveDown(_:)): offering ? popup?.move(1) : owner.onMove(1)
            case #selector(NSResponder.moveUp(_:)): offering ? popup?.move(-1) : owner.onMove(-1)
            case #selector(NSResponder.insertNewline(_:)):
                if offering { choose(popup?.selectedIndex ?? 0) } else { owner.onSubmit() }
            case #selector(NSResponder.insertTab(_:)):
                guard offering else { return false }
                choose(popup?.selectedIndex ?? 0)
            case #selector(NSResponder.cancelOperation(_:)):
                if offering { dismiss() } else { owner.onCancel() }
            default: return false
            }
            return true
        }
    }
}
