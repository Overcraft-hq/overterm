import SwiftUI
import UniformTypeIdentifiers

/// Which theme a pick in the gallery sets: the one theme, or — when the
/// terminal follows macOS — its dark or its light half.
package enum ThemeSlot: String, CaseIterable, Identifiable, Sendable {
    case dark, light

    package var id: String { rawValue }

    /// The setting it writes. The single theme and the dark one are the
    /// same key: turning "follow macOS" off leaves the theme you had.
    package var key: String {
        switch self {
        case .dark: "appearance.theme"
        case .light: "appearance.themeLight"
        }
    }

    package var title: String {
        switch self {
        case .dark: "Dark"
        case .light: "Light"
        }
    }
}

/// The theme each slot had before its last pick, this session only: what
/// the current card's Back goes to (SET-U6). Going back is a pick too, so
/// a second Back goes forward again — the one before is never lost by
/// looking. "" is your Ghostty config's theme. Pure.
package struct ThemeHistory: Equatable, Sendable {
    private var before: [ThemeSlot: String] = [:]

    package init() {}

    /// `new` picked over `old` in `slot`; the same theme again changes nothing.
    package mutating func picked(_ new: String, over old: String, in slot: ThemeSlot) {
        guard new != old else { return }
        before[slot] = old
    }

    /// What Back in `slot` goes to; nil before any pick there this session.
    package func previous(in slot: ThemeSlot) -> String? { before[slot] }

    /// The button's words for going back to `previous`.
    package static func backTitle(_ previous: String) -> String {
        previous.isEmpty ? "Back to your Ghostty config's theme" : "Back to \(previous)"
    }
}

extension SettingsPageModel {
    /// A theme set from the page — a card, an import, the editor, Back,
    /// the reset — written, then remembered for Back (SET-U6). A pick the
    /// settings refuse (a settings.json that doesn't parse, a failed write)
    /// leaves Back as it was. nil: your Ghostty config's theme.
    package func setTheme(_ name: String?, in slot: ThemeSlot, settings: Settings) {
        let old = settings.value(slot.key)?.string ?? ""
        guard settings.set(slot.key, name.flatMap { $0.isEmpty ? nil : .string($0) }) else { return }
        themeHistory.picked(name ?? "", over: old, in: slot)
    }

    /// A setting's row written: a theme's key through `setTheme`, as the
    /// gallery's pick is — a row in the search's list remembered for Back
    /// too —, any other straight to the settings.
    package func setSetting(_ key: String, _ value: SettingValue?, settings: Settings) {
        guard let slot = ThemeSlot.allCases.first(where: { $0.key == key }) else {
            settings.set(key, value)
            return
        }
        setTheme(value?.string, in: slot, settings: settings)
    }

    /// Back in `slot`: the theme before the last pick, itself a pick.
    package func themeBack(in slot: ThemeSlot, settings: Settings) {
        guard let previous = themeHistory.previous(in: slot) else { return }
        setTheme(previous, in: slot, settings: settings)
    }
}

/// Settings ▸ Themes: what the terminal looks like, as a gallery you pick
/// from rather than a list of 473 names in a menu.
///
/// Picking applies at once — the file, the Ghostty overrides, every open
/// terminal — because that is the only way to judge a theme. The chrome
/// around the terminal is drawn from the theme too, which is what each
/// card shows: the strip, a terminal, the ANSI colours.
package struct ThemesSettings: View {
    @ObservedObject package var model: SettingsPageModel
    @ObservedObject package var settings: Settings
    @ObservedObject package var catalog: ThemeCatalog
    @ObservedObject package var theme: ChromeTheme

    private var followsSystem: Bool { settings.value("appearance.followSystemAppearance")?.bool ?? false }
    private var slot: ThemeSlot { followsSystem ? model.themeSlot : .dark }
    private var chosen: String { settings.value(slot.key)?.string ?? "" }

    /// The theme the editor sheet is open on.
    @State private var editing: ThemeEditorView.Target?
    /// What an import or a save said went wrong.
    @State private var problem: String?
    /// The card the keyboard is on (SET-U7): arrows move it, Return picks.
    @FocusState private var focusedTheme: String?
    /// The gallery's width, for how many cards a row holds (↑ ↓ move a row).
    @State private var galleryWidth: CGFloat = 0
    /// The page's scroll view, which the gallery is inside: the arrows scroll it.
    @Environment(\.settingsScroll) private var pageScroll

    /// Where ⌘K's Themes settings land: the block that holds them, marked.
    package static let currentID = "themes.current"
    private var isFocused: Bool {
        guard let key = model.focus else { return false }
        return SettingsSchema.all.first { $0.key == key }?.section == .themes
    }

    private var shown: [ThemeCatalog.Entry] {
        ThemeCatalog.filter(catalog.entries, search: model.themeSearch, showing: model.themeShowing)
    }

    package var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            current
                .padding(8)
                .background(RoundedRectangle(cornerRadius: 8).fill(isFocused ? theme.selected : .clear))
                .padding(-8)
                .id(Self.currentID)
            controls
            if let problem {
                Text(verbatim: problem).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.orangeText)
            }
            gallery
        }
        .onAppear { catalog.load() }
        .sheet(item: $editing) { target in
            ThemeEditorView(target: target, theme: theme) { saved in
                editing = nil
                guard let saved else { return }
                catalog.reload()
                model.setTheme(saved, in: slot, settings: settings)
            }
        }
    }

    // MARK: Yours: imported, edited, deleted

    /// Settings ▸ Themes ▸ Import…: an iTerm2 `.itermcolors` or a VS Code
    /// theme, written as a Ghostty theme file into your themes folder.
    private func chooseImport() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [UTType(filenameExtension: "itermcolors"), .json].compactMap { $0 }
        panel.allowsMultipleSelection = true
        guard panel.runModal() == .OK else { return }
        importThemes(panel.urls)
    }

    package func importThemes(_ urls: [URL]) {
        let (saved, failure) = catalog.importFiles(urls)
        problem = failure
        guard let last = saved.last else { return }
        model.setTheme(last, in: slot, settings: settings)
        model.themeShowing = .all
        model.themeSearch = ""
    }

    /// The dropped file's URL, handed back on the main thread. Built here,
    /// nonisolated: the provider answers on a queue of its own, and a
    /// closure written in the view is main-actor-isolated — Swift 6 traps
    /// when the system calls it there (CLAUDE.md).
    package nonisolated static func loadURL(from provider: NSItemProvider, then: @escaping @MainActor @Sendable (URL) -> Void) {
        _ = provider.loadObject(ofClass: URL.self) { url, _ in
            guard let url else { return }
            DispatchQueue.main.async { MainActor.assumeIsolated { then(url) } }
        }
    }

    /// One of yours, to the Trash — asked first; the theme in force stays
    /// named, and Ghostty says it can't find it until another is picked.
    private func delete(_ entry: ThemeCatalog.Entry) {
        guard let url = entry.url else { return }
        let alert = NSAlert()
        alert.messageText = "Delete the theme \(entry.theme.name)?"
        alert.informativeText = "Its file goes to the Trash."
        alert.addButton(withTitle: "Delete")
        alert.addButton(withTitle: "Cancel")
        // The shared sheet's keys: Return on Cancel, Delete takes a click (CON-U2).
        DestructiveKeys.install(on: alert, field: nil, name: nil)
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        try? FileManager.default.trashItem(at: url, resultingItemURL: nil)
        catalog.reload()
    }

    // MARK: What is on

    /// The theme in force, big: one, or the pair macOS switches between.
    private var current: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .top, spacing: 12) {
                if followsSystem {
                    ForEach(ThemeSlot.allCases) { slot in
                        slotCard(slot)
                    }
                } else {
                    slotCard(.dark)
                }
                Spacer(minLength: 0)
            }
            Toggle(isOn: follows) {
                Text("Follow macOS between a light and a dark theme")
                    .font(.system(size: ChromeMetrics.text(12)))
                    .foregroundStyle(theme.text)
            }
            .toggleStyle(.checkbox)
            Text(
                followsSystem
                    ? "Ghostty switches as the system does. Pick a slot above, then a theme below."
                    : "The terminal changes as you pick, and the window around it with it."
            )
            .font(.system(size: ChromeMetrics.text(11)))
            .foregroundStyle(theme.text3)
            .fixedSize(horizontal: false, vertical: true)
        }
    }

    @ViewBuilder private func slotCard(_ slot: ThemeSlot) -> some View {
        let name = settings.value(slot.key)?.string ?? ""
        let picked = catalog.theme(named: name)
        let isEditing = !followsSystem || model.themeSlot == slot
        VStack(alignment: .leading, spacing: 6) {
            ZStack {
                if let picked {
                    ThemePreview(theme: picked, scale: 1.25)
                        .frame(width: 200, height: 112)
                        .id(picked.name)
                        .transition(.opacity)
                } else {
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .fill(theme.iconBg)
                        .frame(width: 200, height: 112)
                        .overlay(
                            Text(catalog.isLoaded ? "Your Ghostty config" : "…")
                                .font(.system(size: ChromeMetrics.text(11)))
                                .foregroundStyle(theme.text3)
                        )
                }
            }
            .motionAnimation(.easeInOut(duration: 0.35), value: name)
            .overlay(
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .strokeBorder(theme.accent, lineWidth: isEditing && followsSystem ? 2 : 0)
                    .padding(-3)
            )
            .motionAnimation(.spring(response: 0.3, dampingFraction: 0.75), value: isEditing)
            HStack(spacing: 6) {
                if followsSystem {
                    Text(slot.title).font(.system(size: ChromeMetrics.text(11), weight: .semibold)).foregroundStyle(theme.text2)
                }
                Text(verbatim: name.isEmpty ? "Default" : name)
                    .font(.system(size: ChromeMetrics.text(12), weight: .medium))
                    .foregroundStyle(theme.text)
                    .lineLimit(1)
                if !name.isEmpty {
                    Button {
                        model.setTheme(nil, in: slot, settings: settings)
                    } label: {
                        Image(systemName: "arrow.uturn.backward").font(.system(size: ChromeMetrics.text(9), weight: .bold))
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(theme.text3)
                    .help("Back to your Ghostty config's theme")
                }
            }
            .frame(width: 200, alignment: .leading)
            // The theme before the last pick, one click away (SET-U6).
            if let previous = model.themeHistory.previous(in: slot), previous != name {
                Button {
                    model.themeBack(in: slot, settings: settings)
                } label: {
                    Label(ThemeHistory.backTitle(previous), systemImage: "chevron.backward")
                        .font(.system(size: ChromeMetrics.text(11)))
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
                .buttonStyle(.plain)
                .foregroundStyle(theme.accentText)
                .frame(width: 200, alignment: .leading)
                .help("The theme this had before your last pick")
                .accessibilityIdentifier("themes.back.\(slot.rawValue)")
            }
        }
        .contentShape(Rectangle())
        .onTapGesture { model.themeSlot = slot }
    }

    private var follows: Binding<Bool> {
        Binding(
            get: { followsSystem },
            set: { on in
                settings.set("appearance.followSystemAppearance", on ? .bool(true) : nil)
                if on { model.themeSlot = .dark }
            })
    }

    // MARK: Picking one

    private var controls: some View {
        HStack(spacing: 10) {
            HStack(spacing: 6) {
                Image(systemName: "magnifyingglass").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                // A String, not a key: an interpolated count in a
                // LocalizedStringKey comes out as "473" in Turkish.
                TextField(searchPlaceholder, text: $model.themeSearch)
                    .textFieldStyle(.plain)
                    .accessibilityIdentifier("themes.search")
            }
            .padding(.horizontal, 9)
            .frame(width: 240, height: 26)
            .background(RoundedRectangle(cornerRadius: 7).fill(theme.rowSel))
            Picker("", selection: $model.themeShowing) {
                ForEach(ThemeCatalog.Showing.allCases) { Text($0.title).tag($0) }
            }
            .pickerStyle(.segmented)
            .fixedSize()
            Button("Import…", action: chooseImport)
                .help("A theme from iTerm2 (.itermcolors) or VS Code (.json) — or drop one on the themes")
                .accessibilityIdentifier("themes.import")
            Spacer()
            Text(verbatim: catalog.isLoaded ? "\(shown.count)" : "")
                .font(.system(size: ChromeMetrics.text(11))).monospacedDigit()
                .foregroundStyle(theme.text3)
                .contentTransition(.numericText())
                .motionAnimation(.easeOut(duration: 0.2), value: shown.count)
        }
    }

    private var searchPlaceholder: String {
        guard catalog.isLoaded else { return "Search themes" }
        return model.themeShowing == .popular ? "Search the ten" : "Search \(catalog.entries.count) themes"
    }

    /// A card picked, by a click or Return: the theme set, the keyboard left on it.
    private func pick(_ entry: ThemeCatalog.Entry) {
        model.setTheme(entry.theme.name, in: slot, settings: settings)
        focusedTheme = entry.id
    }

    /// What a card's menu offers — the right click's and the "…" button's,
    /// one list. Edit, Show in Finder and Delete only for your own themes' files.
    private func actions(_ entry: ThemeCatalog.Entry) -> ThemeCardActions {
        var edit: (() -> Void)?
        var reveal: (() -> Void)?
        var remove: (() -> Void)?
        if entry.source == .user {
            edit = { editing = .init(entry: entry, duplicate: false) }
            if let url = entry.url {
                reveal = { NSWorkspace.shared.activateFileViewerSelecting([url]) }
                remove = { delete(entry) }
            }
        }
        return ThemeCardActions(
            duplicate: { editing = .init(entry: entry, duplicate: true) }, edit: edit, showInFinder: reveal, delete: remove)
    }

    /// An arrow on a card: the next one along, or a row up or down —
    /// scrolled to first, so a card the lazy grid hadn't made yet is there
    /// to take the keyboard.
    private func move(from index: Int, _ direction: MoveCommandDirection) {
        let move: ThemeGallery.Move
        switch direction {
        case .left: move = .left
        case .right: move = .right
        case .up: move = .up
        case .down: move = .down
        @unknown default: return
        }
        let list = shown
        guard let next = ThemeGallery.target(from: index, move, columns: ThemeGallery.columns(width: galleryWidth), count: list.count) else { return }
        let id = list[next].id
        pageScroll?.scrollTo(id)
        focusCard(id)
    }

    /// The keyboard onto card `id` once the grid has made it: tried again
    /// shortly while a card scrolled into view isn't there yet, never for long.
    private func focusCard(_ id: String, attempts: Int = 6) {
        DispatchQueue.main.async {
            focusedTheme = id
            guard attempts > 1 else { return }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) {
                if focusedTheme != id { focusCard(id, attempts: attempts - 1) }
            }
        }
    }

    private var gallery: some View {
        Group {
            LazyVGrid(
                columns: [GridItem(.adaptive(minimum: ThemeGallery.minimumWidth, maximum: 280), spacing: ThemeGallery.spacing)], alignment: .leading,
                spacing: ThemeGallery.spacing
            ) {
                ForEach(Array(shown.enumerated()), id: \.element.id) { index, entry in
                    ThemeCard(
                        entry: entry, isSelected: entry.theme.name == chosen, isFocused: focusedTheme == entry.id, index: index, theme: theme,
                        actions: actions(entry), pick: { pick(entry) }
                    )
                    .id(entry.id)
                    // A button the keyboard reaches (SET-U7): Tab onto it, the
                    // arrows along the grid, Return or Space to pick.
                    .focusable(interactions: .edit)
                    .focusEffectDisabled()
                    .focused($focusedTheme, equals: entry.id)
                    .onKeyPress(keys: [.return, .space]) { _ in
                        pick(entry)
                        return .handled
                    }
                    .onMoveCommand { direction in move(from: index, direction) }
                }
            }
            .onGeometryChange(for: CGFloat.self, of: { $0.size.width }, action: { galleryWidth = $0 })
        }
        .motionAnimation(.easeInOut(duration: 0.2), value: shown.count)
        // A theme file dropped on the gallery is imported.
        .onDrop(of: [.fileURL], isTargeted: nil) { providers in
            for provider in providers {
                Self.loadURL(from: provider) { url in importThemes([url]) }
            }
            return !providers.isEmpty
        }
        .overlay(alignment: .top) {
            if !catalog.isLoaded {
                ProgressView().controlSize(.small).padding(.top, 40)
            } else if shown.isEmpty {
                // Nothing among the ten is the usual way to meet the other
                // 463: say how many there are and open them in one click.
                let elsewhere = ThemeCatalog.filter(catalog.entries, search: model.themeSearch, showing: .all).count
                VStack(spacing: 8) {
                    Text(verbatim: model.themeSearch.isEmpty ? "Nothing here" : "No match among the ten")
                        .font(.system(size: ChromeMetrics.text(12)))
                        .foregroundStyle(theme.text2)
                    if elsewhere > 0 {
                        Button("Search all \(catalog.entries.count) themes (\(elsewhere))" as String) {
                            withMotion(.easeInOut(duration: 0.25)) { model.themeShowing = .all }
                        }
                    }
                }
                .padding(.top, 40)
            }
        }
    }
}

/// The gallery's keys and words (SET-U7). Pure.
package enum ThemeGallery {
    /// A card's narrowest, and the gap between cards, as the grid lays them.
    package static let minimumWidth: CGFloat = 208
    package static let spacing: CGFloat = 14

    /// How many cards a row holds at `width`: as many of the narrowest as
    /// fit with their gaps, as an adaptive grid item lays them; one at least.
    package static func columns(width: CGFloat) -> Int {
        guard width > 0 else { return 1 }
        return max(1, Int(((width + spacing) / (minimumWidth + spacing)).rounded(.down)))
    }

    package enum Move: Sendable { case left, right, up, down }

    /// The card an arrow goes to from `index` among `count`, `columns` a
    /// row: nil at an edge, where it stays. No card yet: the first.
    package static func target(from index: Int?, _ move: Move, columns: Int, count: Int) -> Int? {
        guard count > 0 else { return nil }
        guard let index, (0..<count).contains(index) else { return 0 }
        let row = max(1, columns)
        let next: Int
        switch move {
        case .left: next = index % row == 0 ? -1 : index - 1
        case .right: next = (index + 1) % row == 0 ? -1 : index + 1
        case .up: next = index - row
        case .down: next = index + row
        }
        return (0..<count).contains(next) ? next : nil
    }

    /// What VoiceOver says of a card: "Dracula, dark, selected".
    package static func spokenLabel(name: String, isDark: Bool, isSelected: Bool, isYours: Bool) -> String {
        var words = [name, isDark ? "dark" : "light"]
        if isYours { words.append("yours") }
        if isSelected { words.append("selected") }
        return words.joined(separator: ", ")
    }
}

/// A card's verbs: Duplicate and Edit for every theme; plain Edit, Show in
/// Finder and Delete only for one of yours (nil: greyed, or not offered).
struct ThemeCardActions {
    let duplicate: () -> Void
    let edit: (() -> Void)?
    let showInFinder: (() -> Void)?
    let delete: (() -> Void)?
}

/// One theme in the gallery: its preview, its name, and what it costs to
/// look at — nothing moves until the pointer is on it.
private struct ThemeCard: View {
    let entry: ThemeCatalog.Entry
    let isSelected: Bool
    let isFocused: Bool
    let index: Int
    @ObservedObject var theme: ChromeTheme
    let actions: ThemeCardActions
    let pick: () -> Void

    /// The right click's and the "…" button's menu, one list; what only
    /// your own themes can do greyed on the others, saying so.
    @ViewBuilder private var menuItems: some View {
        Button("Duplicate and Edit…", action: actions.duplicate)
        if let edit = actions.edit {
            Button("Edit…", action: edit)
        } else {
            Button("Edit… (only your own themes)") {}.disabled(true)
        }
        if let reveal = actions.showInFinder { Button("Show in Finder", action: reveal) }
        Divider()
        if let delete = actions.delete {
            Button("Delete…", role: .destructive, action: delete)
        } else {
            Button("Delete… (only your own themes)") {}.disabled(true)
        }
    }

    @State private var hovering = false
    @State private var shown = false

    var body: some View {
        VStack(alignment: .leading, spacing: 7) {
            ThemePreview(theme: entry.theme)
                .frame(height: 104)
                .overlay(
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .strokeBorder(theme.accent, lineWidth: isSelected ? 2 : 0)
                        .padding(-2.5)
                )
                // Where the keyboard stands, outside the selection's ring.
                .overlay(
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .strokeBorder(Color(nsColor: .keyboardFocusIndicatorColor), lineWidth: isFocused ? 3 : 0)
                        .padding(-6)
                )
                .overlay(alignment: .topTrailing) {
                    if isSelected {
                        Image(systemName: "checkmark.circle.fill")
                            .font(.system(size: ChromeMetrics.text(15)))
                            .foregroundStyle(.white, theme.accent)
                            .padding(5)
                            .transition(.scale(scale: 0.4).combined(with: .opacity))
                    }
                }
                .shadow(color: .black.opacity(hovering ? 0.28 : 0), radius: hovering ? 10 : 0, y: hovering ? 4 : 0)
            HStack(spacing: 5) {
                Text(verbatim: entry.theme.name)
                    .font(.system(size: ChromeMetrics.text(11), weight: isSelected ? .semibold : .regular))
                    .foregroundStyle(theme.text)
                    .lineLimit(1)
                    .truncationMode(.middle)
                if entry.source == .user {
                    Text("Yours")
                        .font(.system(size: ChromeMetrics.text(9), weight: .semibold))
                        .foregroundStyle(theme.accentText)
                        .padding(.horizontal, 4)
                        .padding(.vertical, 1)
                        .background(RoundedRectangle(cornerRadius: 3).fill(theme.iconBg))
                }
                Spacer(minLength: 0)
                // The verbs in sight, not only under a right click (SET-U7).
                Menu {
                    menuItems
                } label: {
                    Image(systemName: "ellipsis.circle").font(.system(size: ChromeMetrics.text(12)))
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
                .fixedSize()
                .foregroundStyle(theme.text3)
                .help("Duplicate, edit or delete this theme")
                .accessibilityIdentifier("theme.menu.\(entry.theme.name)")
            }
        }
        .scaleEffect(hovering ? 1.03 : 1)
        .motionAnimation(.spring(response: 0.3, dampingFraction: 0.72), value: hovering)
        .motionAnimation(.spring(response: 0.35, dampingFraction: 0.7), value: isSelected)
        // Up into place as the row scrolls in — a stagger across the row, not
        // across 473 cards, so scrolling back is as lively as the first look.
        .opacity(shown ? 1 : 0)
        .offset(y: shown ? 0 : 8)
        .onAppear {
            guard !shown else { return }
            withMotion(.easeOut(duration: 0.26).delay(Double(index % 9) * 0.03)) { shown = true }
        }
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .onTapGesture(perform: pick)
        .contextMenu { menuItems }
        .help(entry.theme.isDark ? "Dark" : "Light")
        // One element for VoiceOver: a button named by what it is, its
        // menu's verbs as its actions.
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(
            Text(
                verbatim: ThemeGallery.spokenLabel(
                    name: entry.theme.name, isDark: entry.theme.isDark, isSelected: isSelected, isYours: entry.source == .user))
        )
        .accessibilityAddTraits(isSelected ? [.isButton, .isSelected] : [.isButton])
        .accessibilityAction(.default, pick)
        .accessibilityActions {
            Button("Duplicate and Edit…", action: actions.duplicate)
            if let edit = actions.edit { Button("Edit…", action: edit) }
            if let delete = actions.delete { Button("Delete…", action: delete) }
        }
        .accessibilityIdentifier("theme.\(entry.theme.name)")
    }
}
