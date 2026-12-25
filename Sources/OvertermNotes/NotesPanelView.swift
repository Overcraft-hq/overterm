import AppKit
import SwiftUI

/// What the Notes panel asks the window to do.
package struct NotesActions {
    package var open: (URL) -> Void
    /// A new note in a folder (nil: where Obsidian's settings say), opened.
    package var newNote: (URL?) -> Void
    /// A new Excalidraw drawing in a folder (nil: where Obsidian
    /// Excalidraw's settings say), opened.
    package var newDrawing: (URL?) -> Void = { _ in }
    /// A note a link names that isn't written yet, made and opened — the
    /// name as written, the note that links to it (NOTE-G1).
    package var createLinked: (String, URL) -> Void = { _, _ in }
    /// A new note started from this template (NOTE-G9), its name asked.
    package var newNoteFromTemplate: (URL) -> Void = { _ in }
    package var newFolder: (URL?) -> Void
    /// Today's note, made from the daily template if it isn't there yet.
    package var dailyNote: () -> Void
    /// Asks for a new name; a note's links follow it.
    package var rename: (URL) -> Void
    /// Asks, then moves it to the Trash.
    package var trash: (URL) -> Void
    /// Types its path into the selected terminal.
    package var insertPath: (URL) -> Void
    /// A new terminal tab whose shell starts in this folder.
    package var newTab: (URL) -> Void = { _ in }
    /// Another folder as the vault, picked in an open panel.
    package var chooseVault: () -> Void
    /// Opens a note at a line (0-based).
    package var openAt: (URL, Int) -> Void = { _, _ in }
    /// Ticks the task on a line of a note (with these words), where it is written.
    package var toggleTask: (URL, Int, String) -> Void = { _, _, _ in }
    /// Notes, files or folders dropped on a folder: moved into it, the links
    /// to them written again.
    package var move: ([URL], URL) -> Void = { _, _ in }
    /// ⌘F on its Notes scope with this text: what notes say, not their names.
    package var searchContents: (String) -> Void = { _ in }
    /// The keyboard to the sidebar, where the tree's keys are read — a
    /// click on a row's, as on a Files row (NOTE-U3).
    package var keyboard: () -> Void = {}

    package init(
        open: @escaping (URL) -> Void, newNote: @escaping (URL?) -> Void, newDrawing: @escaping (URL?) -> Void = { _ in }, newFolder: @escaping (URL?) -> Void, dailyNote: @escaping () -> Void,
        rename: @escaping (URL) -> Void, trash: @escaping (URL) -> Void, insertPath: @escaping (URL) -> Void, newTab: @escaping (URL) -> Void = { _ in }, chooseVault: @escaping () -> Void,
        openAt: @escaping (URL, Int) -> Void = { _, _ in }, toggleTask: @escaping (URL, Int, String) -> Void = { _, _, _ in }, move: @escaping ([URL], URL) -> Void = { _, _ in },
        searchContents: @escaping (String) -> Void = { _ in }, keyboard: @escaping () -> Void = {}
    ) {
        self.open = open
        self.newNote = newNote
        self.newDrawing = newDrawing
        self.newFolder = newFolder
        self.dailyNote = dailyNote
        self.rename = rename
        self.trash = trash
        self.insertPath = insertPath
        self.newTab = newTab
        self.chooseVault = chooseVault
        self.openAt = openAt
        self.toggleTask = toggleTask
        self.move = move
        self.searchContents = searchContents
        self.keyboard = keyboard
    }
}

/// The sidebar's Notes panel: the vault's folders and notes, Obsidian's
/// order, a filter, and the vault switcher in the header.
package struct NotesPanelView: View {
    @ObservedObject package var model: NotesModel
    @ObservedObject package var theme: ChromeTheme
    /// The keys it names, as bound now.
    @ObservedObject var keys = Keybindings.shared
    package let actions: NotesActions
    /// The window's choice of vault: the app's, or a checkout's docs (NOTE-N10).
    package let vaults: NotesVaultChoice?

    package init(model: NotesModel, theme: ChromeTheme, actions: NotesActions, vaults: NotesVaultChoice? = nil) {
        self._model = ObservedObject(wrappedValue: model)
        self._theme = ObservedObject(wrappedValue: theme)
        self.actions = actions
        self.vaults = vaults
    }

    /// What the header says of the vault shown — a checkout's docs said so.
    package static func vaultLabel(_ model: NotesModel) -> String {
        model.isDocs ? "Vault: \(model.title), a checkout's docs" : "Vault: \(model.vault.name)"
    }

    package var body: some View {
        GeometryReader { geometry in
            VStack(spacing: 0) {
                header
                searchField
                if let tag = model.tagFilter { tagChip(tag) }
                if let tree = model.tree {
                    if tree.children?.isEmpty ?? true {
                        empty
                    } else {
                        list(tree)
                    }
                } else {
                    Spacer()
                    if model.isLoading { ProgressView().controlSize(.small) }
                    Spacer()
                }
                if model.tree != nil {
                    NotesDetailView(model: model, theme: theme, actions: actions)
                        .frame(height: model.detail == nil ? 31 : max(160, geometry.size.height * 0.4))
                }
            }
        }
        .frame(minWidth: 0, maxWidth: .infinity, alignment: .leading)
        .clipped()
    }

    private func tagChip(_ tag: String) -> some View {
        HStack(spacing: 4) {
            Text(verbatim: "#" + tag).font(.system(size: ChromeMetrics.text(11), weight: .medium)).foregroundStyle(theme.accentText).lineLimit(1)
            Button {
                model.tagFilter = nil
            } label: {
                Image(systemName: "xmark").font(.system(size: ChromeMetrics.text(8), weight: .bold))
            }
            .buttonStyle(.plain)
            .foregroundStyle(theme.text3)
            .help("Show every note")
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 14)
        .padding(.bottom, 4)
    }

    // MARK: Header

    private var header: some View {
        HStack(spacing: 2) {
            Menu {
                Section("Your Vault") {
                    ForEach(NotesModel.shared.knownVaults, id: \.self) { root in
                        Toggle(
                            isOn: Binding(
                                get: { !model.isDocs && root.standardizedFileURL == model.vault.root },
                                set: { _ in
                                    vaults?.showAppVault()
                                    NotesModel.shared.switchVault(to: root)
                                })
                        ) {
                            Text(verbatim: root.lastPathComponent)
                        }
                        .help(root.path)
                    }
                }
                // A checkout's docs/, beside the vault — never instead of it.
                if let vaults, let checkout = model.docsCheckout ?? (vaults.docsOffer != nil ? vaults.checkout : nil) {
                    Section("This Checkout") {
                        Toggle(
                            isOn: Binding(
                                get: { model.isDocs },
                                set: { on in
                                    if on { vaults.showDocs(of: checkout) } else { vaults.showAppVault() }
                                })
                        ) {
                            Text(verbatim: "\(checkout.lastPathComponent)/docs")
                        }
                        .help(checkout.appendingPathComponent("docs").path)
                    }
                }
                Divider()
                Button("Open Folder as Vault…", action: actions.chooseVault)
                Button(model.isDocs ? "Reveal Docs in Finder" : "Reveal Vault in Finder") {
                    NSWorkspace.shared.activateFileViewerSelecting([model.vault.root])
                }
            } label: {
                HStack(spacing: 3) {
                    if model.isDocs {
                        Image(systemName: "book.closed").font(.system(size: ChromeMetrics.text(10)))
                    }
                    Text(verbatim: model.title)
                        .font(.system(size: ChromeMetrics.text(11), weight: .semibold))
                        .textCase(.uppercase)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    Image(systemName: "chevron.up.chevron.down").font(.system(size: ChromeMetrics.text(8), weight: .semibold))
                }
                .foregroundStyle(theme.text2)
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize(horizontal: false, vertical: true)
            // The vault's name before the buttons: they fold into ⋯ first.
            .layoutPriority(1)
            .help(model.vault.root.path)
            .accessibilityLabel(Text(verbatim: Self.vaultLabel(model)))
            .accessibilityIdentifier("notesVault")
            Spacer(minLength: 4)
            if model.isLoading && model.tree != nil { ProgressView().controlSize(.mini) }
            // A note or a drawing: the + asks which.
            Menu {
                Button("New Note") { actions.newNote(nil) }
                // The templates folder's notes, from the index (NOTE-G9).
                let templates = model.templateNotes
                if !templates.isEmpty {
                    Menu("New Note from Template") {
                        ForEach(templates, id: \.self) { template in
                            Button(template.deletingPathExtension().lastPathComponent) { actions.newNoteFromTemplate(template) }
                        }
                    }
                }
                Button("New Drawing") { actions.newDrawing(nil) }
            } label: {
                Image(systemName: "square.and.pencil").font(.system(size: ChromeMetrics.text(11))).frame(width: 22, height: 22)
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize()
            .foregroundStyle(theme.text2)
            .help("New Note or Drawing")
            .accessibilityLabel("New Note or Drawing")
            .accessibilityIdentifier("notesNew")
            // Today's note is the app vault's: not offered over a checkout's docs.
            if !model.isDocs { PanelHeaderButton(symbol: "calendar", help: "Today’s Note", action: actions.dailyNote, theme: theme) }
            Menu {
                Button("New Folder") { actions.newFolder(nil) }
                Button("Collapse All", action: model.collapseAll)
                Divider()
                Button("Reload") { model.reload() }
            } label: {
                Image(systemName: "ellipsis").font(.system(size: ChromeMetrics.text(11))).frame(width: 22, height: 22)
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize()
            .foregroundStyle(theme.text2)
            .help("More")
            .accessibilityLabel("More Notes Actions")
        }
        .padding(.leading, 12)
        .padding(.trailing, 8)
        .frame(height: ChromeMetrics.row(34))
    }

    private var searchField: some View {
        HStack(spacing: 4) {
            Image(systemName: "magnifyingglass").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
            // AppKit's field: ↑↓ walk the tree, ↩ opens, Esc clears (NOTE-U3).
            PaletteField(
                text: $model.query, onMove: { model.moveKey(by: $0) }, onSubmit: { _ in openKeyRow() },
                onCancel: {
                    model.query = ""
                    model.keyRow = nil
                }, placeholder: Self.filterPlaceholder, textColor: theme.textNS, fontSize: 12
            )
            .frame(height: ChromeMetrics.row(20))
            .help(Self.filterHelp(keys: keys))
            .accessibilityIdentifier("notesFilter")
            if !model.query.isEmpty {
                Button {
                    model.query = ""
                } label: {
                    Image(systemName: "xmark.circle.fill").font(.system(size: ChromeMetrics.text(10)))
                }
                .buttonStyle(.plain)
                .foregroundStyle(theme.text3)
            }
        }
        .padding(.horizontal, 8)
        .frame(height: ChromeMetrics.row(24))
        .quietGround(theme)
        .padding(.horizontal, 8)
        .padding(.bottom, 4)
    }

    // MARK: The tree

    package struct Row: Identifiable {
        package let item: NoteItem
        package let depth: Int
        package let isExpanded: Bool
        /// A tag's notes are listed flat: the folder each is in, said
        /// beside its name ("" at the vault's top; nil in the tree).
        package var folder: String? = nil
        package var id: String { item.id }
    }

    /// The tree as rows: open folders' children under them; every folder
    /// open while filtering, so a match is never hidden.
    package static func rows(_ root: NoteItem, query: String, expanded: Set<String>, tagged: Set<String>? = nil) -> [Row] {
        // A tag picked: its notes, flat, by name.
        if let tagged {
            let base = root.url.standardizedFileURL.path
            func folder(of item: NoteItem) -> String {
                let path = item.url.standardizedFileURL.deletingLastPathComponent().path
                return path.hasPrefix(base + "/") ? String(path.dropFirst(base.count + 1)) : ""
            }
            return root.allNotes.filter { tagged.contains($0.url.standardizedFileURL.path) }
                .filter { query.isEmpty || $0.name.localizedCaseInsensitiveContains(query) }
                .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
                .map { Row(item: $0, depth: 0, isExpanded: false, folder: folder(of: $0)) }
        }
        let filtering = !query.isEmpty
        let root = root.shown
        let shown = filtering ? (root.filtered(query) ?? NoteItem(url: root.url, kind: .folder, children: [])) : root
        var rows: [Row] = []
        func walk(_ items: [NoteItem], _ depth: Int) {
            for item in items {
                let open = item.isFolder && (filtering || expanded.contains(item.url.standardizedFileURL.path))
                rows.append(Row(item: item, depth: depth, isExpanded: open))
                if open, let children = item.children { walk(children, depth + 1) }
            }
        }
        walk(shown.children ?? [], 0)
        return rows
    }

    /// The filter names notes; what they say is ⌘F's — said where it is
    /// typed, with the key bound to Search Terminal & Files now.
    package static let filterPlaceholder = "Filter by name"
    @MainActor package static func filterHelp(keys: Keybindings = .shared) -> String {
        let search = KeyHints.key("search.terminal", keys: keys) ?? "Search Terminal & Files"
        return "Filters the notes by name. To search what notes say, \(search)'s Notes scope."
    }

    /// What the list says when the filter names no note, and the button
    /// that searches the notes' text for it instead.
    package static func noMatch(_ query: String) -> (text: String, search: String) {
        ("No note is named “\(query)”", "Search Contents for “\(query)”")
    }

    /// ↩ in the filter: the row stood on, else the first listed — a
    /// folder opened or closed, anything else opened.
    private func openKeyRow() {
        guard let row = NotesKeyList.target(model.keyRow, in: model.panelRows) else { return }
        model.keyRow = row.id
        if row.item.isFolder { model.toggleFolder(row.item) } else { actions.open(row.item.url) }
    }

    private func list(_ tree: NoteItem) -> some View {
        let rows = Self.rows(tree, query: model.query, expanded: model.expanded, tagged: model.taggedPaths)
        return ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    ForEach(rows) { row in
                        NoteRowView(row: row, model: model, theme: theme, actions: actions).id(row.id)
                    }
                    if rows.isEmpty, !model.query.isEmpty { noMatch(model.query) }
                }
                .padding(.vertical, 4)
                // A click below the rows lets go of the row the keyboard
                // stood on.
                .background(
                    Color.clear.contentShape(Rectangle()).onTapGesture {
                        model.keyRingShown = false
                        model.keyRow = nil
                    })
            }
            // The row the keyboard stands on is brought into view.
            .onChange(of: model.keyRow) { _, picked in
                guard let picked else { return }
                proxy.scrollTo(picked)
            }
        }
        .contextMenu { folderMenu(model.vault.root) }
        // Dropped below the rows: to the vault's top.
        .onDrop(of: [.fileURL], isTargeted: nil) { providers in
            let root = model.vault.root
            DroppedURLs.load(providers) { actions.move($0, root) }
            return true
        }
    }

    @ViewBuilder package func folderMenu(_ folder: URL) -> some View {
        Button("New Note") { actions.newNote(folder) }
        Button("New Drawing") { actions.newDrawing(folder) }
        Button("New Folder") { actions.newFolder(folder) }
    }

    private func noMatch(_ query: String) -> some View {
        let said = Self.noMatch(query)
        return VStack(alignment: .leading, spacing: 8) {
            Text(verbatim: said.text)
                .font(.system(size: ChromeMetrics.text(12)))
                .foregroundStyle(theme.text2)
                .fixedSize(horizontal: false, vertical: true)
            Button {
                actions.searchContents(query)
            } label: {
                Text(verbatim: said.search).lineLimit(1).truncationMode(.middle)
            }
            .controlSize(.small)
            .help((KeyHints.key("search.terminal", keys: keys) ?? "Search Terminal & Files") + ", on the Notes scope: lines of notes that say it")
            .accessibilityIdentifier("notesSearchContents")
        }
        .padding(.horizontal, 12)
        .padding(.top, 8)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("notesNoMatch")
    }

    private var empty: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(model.query.isEmpty ? "No notes yet" : "Nothing matches")
                .font(.system(size: ChromeMetrics.text(12)))
                .foregroundStyle(theme.text2)
            if model.query.isEmpty {
                Text("A note is a Markdown file in this folder. An Obsidian vault opens as it is — Obsidian, your phone and Overterm share it.")
                    .font(.system(size: ChromeMetrics.text(11.5)))
                    .foregroundStyle(theme.text3)
                    .fixedSize(horizontal: false, vertical: true)
                Button("New Note") { actions.newNote(nil) }
                    .controlSize(.small)
            }
            Spacer()
        }
        .padding(.horizontal, 12)
        .padding(.top, 8)
    }
}

private struct NoteRowView: View {
    let row: NotesPanelView.Row
    @ObservedObject var model: NotesModel
    @ObservedObject var theme: ChromeTheme
    let actions: NotesActions
    @State private var hovering = false
    /// A drag is over this row: it shows where a drop goes.
    @State private var dropping = false

    private var item: NoteItem { row.item }
    /// A drop on a folder goes into it; on a note, beside it.
    private var dropFolder: URL { item.isFolder ? item.url : item.url.deletingLastPathComponent() }
    private var isCurrent: Bool { model.current?.standardizedFileURL == item.url.standardizedFileURL }
    /// The keyboard stands here (NOTE-U3).
    private var keyed: Bool { model.keyRow == item.id }
    /// The ring only for the keyboard's own moves, never a click's row.
    private var ringed: Bool { keyed && model.keyRingShown }

    private var symbol: String {
        if item.isEvicted { return "icloud.and.arrow.down" }
        switch item.kind {
        case .folder: return "folder"
        case .note: return "doc.text"
        case .drawing: return "scribble.variable"
        case .canvas: return "rectangle.3.group"
        case .base: return "tablecells"
        case .image: return "photo"
        case .pdf: return "doc.richtext"
        case .other: return "doc"
        }
    }

    var body: some View {
        HStack(spacing: 4) {
            Image(systemName: row.isExpanded ? "chevron.down" : "chevron.right")
                .font(.system(size: ChromeMetrics.text(8), weight: .semibold))
                .frame(width: 10)
                .opacity(item.isFolder ? 1 : 0)
            Image(systemName: symbol)
                .font(.system(size: ChromeMetrics.text(11)))
                .frame(width: 14)
            Text(verbatim: item.name)
                .font(.system(size: ChromeMetrics.text(12)))
                .lineLimit(1)
                .truncationMode(.middle)
            // A tag's notes, flat: their folder dim beside the name, as the
            // Tasks pane's headers have it (NOTE-U10).
            if let folder = row.folder, !folder.isEmpty {
                Text(verbatim: folder)
                    .font(.system(size: ChromeMetrics.text(10)))
                    .foregroundStyle(theme.text3)
                    .lineLimit(1)
                    .truncationMode(.head)
            }
            Spacer(minLength: 0)
        }
        .foregroundStyle(isCurrent ? theme.text : theme.text2)
        .opacity(item.kind == .note || item.kind == .drawing || item.kind == .canvas || item.kind == .base || item.isFolder ? 1 : 0.7)
        .padding(.leading, 8 + CGFloat(row.depth) * 14)
        .padding(.trailing, 8)
        .frame(height: ChromeMetrics.row(26))
        .background(
            RoundedRectangle(cornerRadius: 6)
                .fill(isCurrent ? theme.rowSel : (hovering ? theme.rowHover : .clear))
                .padding(.horizontal, 4)
        )
        .overlay {
            if ringed {
                RoundedRectangle(cornerRadius: 6).stroke(theme.accentText.opacity(0.8), lineWidth: 1.5).padding(.horizontal, 4)
                    .allowsHitTesting(false).accessibilityHidden(true)
            }
        }
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .onTapGesture { press() }
        .onDrag { FileTreeDrag.item(for: item.url) }
        .onDrop(of: [.fileURL], isTargeted: $dropping) { providers in
            let folder = dropFolder
            DroppedURLs.load(providers) { actions.move($0, folder) }
            return true
        }
        .overlay {
            if dropping {
                RoundedRectangle(cornerRadius: 6).strokeBorder(theme.accent, lineWidth: 1.5).padding(.horizontal, 4).allowsHitTesting(false)
            }
        }
        .contextMenu { RowMenuEntries(NotesRowMenu.entries(item, model: model, actions: actions)) }
        .background { if keyed { RowMenuAnchor(model.keyAnchor) } }
        .help(model.vault.relativePath(of: item.url))
        // One element a row, said whole; its action a click's, its menu's
        // items the Actions rotor's (NOTE-U3).
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: NotesRowMenu.accessibilityLabel(row)))
        .accessibilityAddTraits(isCurrent ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction { press() }
        .rowMenuActions(NotesRowMenu.entries(item, model: model, actions: actions))
        .accessibilityIdentifier("note-\(model.vault.relativePath(of: item.url))")
    }

    /// A click, and VoiceOver's press: the keyboard to the tree and onto
    /// this row first, as a Files row's — a note then takes it on to the
    /// editor.
    private func press() {
        model.keyRingShown = false
        model.keyRow = item.id
        actions.keyboard()
        if item.isFolder { model.toggleFolder(item) } else { actions.open(item.url) }
    }
}

/// A Notes row's menu, one list: the right click's and the keyboard's `m`
/// (docs/vocabulary.md, rule 16).
package enum NotesRowMenu {
    @MainActor package static func entries(_ item: NoteItem, model: NotesModel, actions: NotesActions) -> [RowMenuEntry] {
        let folder = item.isFolder ? item.url : item.url.deletingLastPathComponent()
        var entries: [RowMenuEntry] = [
            .item("New Note") { actions.newNote(folder) },
            .item("New Drawing") { actions.newDrawing(folder) },
            .item("New Folder") { actions.newFolder(folder) },
            .divider,
        ]
        if !item.isFolder {
            entries.append(.item("Open") { actions.open(item.url) })
            entries.append(
                .item("Copy Link") {
                    let source = model.current.map(model.path(of:)) ?? ""
                    let text = model.index.resolver.linkText(
                        for: model.path(of: item.url), from: source, format: model.vault.settings.newLinkFormat)
                    copy(item.kind == .image || item.kind == .drawing ? "![[\(text)]]" : "[[\(text)]]")
                })
        }
        if item.isFolder { entries.append(.item("New Tab Here") { actions.newTab(item.url) }) }
        entries += [
            .item("Insert Path in Terminal") { actions.insertPath(item.url) },
            .item("Reveal in Finder") { NSWorkspace.shared.activateFileViewerSelecting([item.url]) },
            .divider,
            .item("Copy Path") { copy(item.url.path) },
            // In the vault — `.md` kept, as a path is written (Copy Link has the name).
            .item("Copy Relative Path") { copy(model.vault.relativePath(of: item.url)) },
            .divider,
            .item("Rename…") { actions.rename(item.url) },
            .item("Move to Trash…") { actions.trash(item.url) },
        ]
        return entries
    }

    /// What VoiceOver says of a row: what it is and its name — a folder,
    /// whether it is open.
    package static func accessibilityLabel(_ row: NotesPanelView.Row) -> String {
        let item = row.item
        let said: String
        switch item.kind {
        case .folder: said = "Folder \(item.name), \(row.isExpanded ? "expanded" : "collapsed")"
        case .note: said = item.isEvicted ? "Note \(item.name), in iCloud" : "Note \(item.name)"
        case .drawing: said = "Drawing \(item.name)"
        default: said = item.name
        }
        // A tag's notes, flat: where each is.
        guard let folder = row.folder, !folder.isEmpty else { return said }
        return "\(said), in \(folder)"
    }

    @MainActor private static func copy(_ text: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
    }
}
