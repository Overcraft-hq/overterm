import AppKit
import Combine
import SwiftUI
import UniformTypeIdentifiers

/// The Settings page's applied search (`SettingsPageModel.search`).
@MainActor
package final class SettingsSearchState: ObservableObject {
    @Published package var text = ""
}

/// What the Settings page shows.
@MainActor
package final class SettingsPageModel: ObservableObject {
    package init() {
        // Typed in the embedded editor: the draft (SET-U11).
        jsonBuffer.relay.onEdit = { [weak self] in
            guard let self, self.madeJSONEditor != nil, self.draft != nil else { return }
            let text = self.jsonBuffer.storage.string
            if self.draft != text { self.draft = text }
        }
        SettingsJSONEditing.register(self)
    }

    /// The JSON view's text in the app's editor (SET-U11): one buffer,
    /// never a file of its own — Save writes the draft through the page.
    package let jsonBuffer = EditorBuffer()
    /// Made by the window (its theme, its opener); nil until it is.
    package var makeJSONEditor: (() -> EditorViewController?)?
    package private(set) var madeJSONEditor: EditorViewController?
    package var jsonEditor: EditorViewController? {
        if let made = madeJSONEditor { return made }
        guard let made = makeJSONEditor?() else { return nil }
        madeJSONEditor = made
        pushDraftToBuffer()
        return madeJSONEditor
    }
    /// Where `key` is set in `text`: its quoted name before a colon. Pure.
    package nonisolated static func keyRange(_ key: String, in text: String) -> NSRange? {
        let pattern = "\"" + NSRegularExpression.escapedPattern(for: key) + "\"\\s*:"
        let found = (text as NSString).range(of: pattern, options: .regularExpression)
        guard found.location != NSNotFound else { return nil }
        return NSRange(location: found.location, length: (key as NSString).length + 2)
    }

    /// A setting's entries' "Edit in settings.json" (SET-U9): the JSON view,
    /// at the key — or at the top when the file doesn't set it yet. The
    /// key's own file: a search's result from another section's file
    /// (Terraform's, found from Keyboard Shortcuts) settles this file's
    /// edits first, then shows its section; the same file keeps the draft.
    package func editInJSON(_ key: String, settings: Settings = .shared, keybindings: Keybindings = .shared) {
        let target = SettingsSchema.byKey[key]?.section ?? section
        guard target.file == section.file else {
            return settleDraft(settings: settings, keybindings: keybindings) { [weak self] in
                guard let self else { return }
                self.dropDraft()
                self.section = target
                self.openJSON(at: key, settings: settings, keybindings: keybindings)
            }
        }
        openJSON(at: key, settings: settings, keybindings: keybindings)
    }

    private func openJSON(at key: String, settings: Settings, keybindings: Keybindings) {
        mode = .json
        // The draft from the file now, as the JSON view's onAppear would
        // set it — the editor has its text before the key is looked for.
        if draft == nil { follow(saved: section == .shortcuts ? keybindings.fileText : settings.fileText) }
        pendingJSONKey = key
        revealPendingJSONKey()
    }

    /// The key "Edit in settings.json" asked for, until the editor shows it.
    package private(set) var pendingJSONKey: String?

    /// The pending key revealed once the JSON view's editor shows the
    /// page's buffer with the draft in it — tried again shortly while it
    /// is still being laid out, never for long.
    package func revealPendingJSONKey(attempts: Int = 40) {
        guard let key = pendingJSONKey, mode == .json, let draft else { return pendingJSONKey = nil }
        if let editor = madeJSONEditor ?? jsonEditor, editor.isViewLoaded, editor.active === jsonBuffer,
            jsonBuffer.storage.string == draft, editor.textView.string == draft
        {
            pendingJSONKey = nil
            if let range = Self.keyRange(key, in: draft) { editor.reveal(range) }
            return
        }
        guard attempts > 0 else { return pendingJSONKey = nil }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { [weak self] in self?.revealPendingJSONKey(attempts: attempts - 1) }
    }

    /// The file a section's JSON is, by which the buffer is named and coloured.
    package var jsonFileURL: (SettingsSection) -> URL = { $0 == .shortcuts ? Keybindings.shared.url : Settings.shared.url }

    /// The draft into the editor's buffer, when it was set from outside it
    /// (the file followed, Reload, another section's file).
    package func pushDraftToBuffer() {
        guard madeJSONEditor != nil, let draft else { return }
        let url = jsonFileURL(section)
        if jsonBuffer.document.url != url {
            jsonBuffer.loadVirtual(url, text: draft, attributes: [.font: EditorViewController.font])
        } else if jsonBuffer.storage.string != draft {
            EditorViewController.replaceWhole(jsonBuffer, with: draft)
        }
    }

    package enum Mode: String { case ui, json }

    @Published package var section: SettingsSection = .general
    /// The search applied to the page. Its field holds what is typed and
    /// sets this after `searchDelay` (`SettingsSearchField`); set here, it
    /// applies at once.
    package var search: String {
        get { searchState.text }
        set { searchState.text = newValue }
    }
    /// The applied search, observed apart from the page: only the views
    /// that show it follow a query. As one of the page's own, it drew
    /// every view watching the page again — each setting, the section
    /// under the list, the themes gallery — at every query.
    package let searchState = SettingsSearchState()
    /// How long typing pauses before the page follows the field: 120 ms.
    package nonisolated static let searchDelay: UInt64 = 120_000_000
    /// The setting the page was opened on (⌘K's): scrolled to and marked.
    @Published package var focus: String?
    /// Moves on every `show(_:focus:)`, so the same setting picked again scrolls to it again.
    @Published package private(set) var focusRequest = 0
    @Published package var mode: Mode = .ui
    /// The JSON view's text, as typed; nil until the view opens.
    @Published package var draft: String? { didSet { pushDraftToBuffer() } }
    /// The file's text the draft began from (SET-U1): while the draft is
    /// untouched it follows the file; edited, a change to the file asks.
    @Published package var draftBase: String?
    /// The file changed under an edited draft: Save waits for Reload or
    /// Keep Mine.
    @Published package var draftConflict = false

    /// A draft against the file as it is now. Pure: untouched, the file's
    /// new text; edited and the file is what was typed (a save), settled;
    /// edited and the file moved elsewhere, a conflict — the draft kept.
    package nonisolated static func reconcile(draft: String?, base: String?, saved: String) -> (draft: String, base: String, conflict: Bool) {
        guard let draft, let base else { return (saved, saved, false) }
        if draft == saved { return (saved, saved, false) }
        if draft == base { return (saved, saved, false) }
        if saved == base { return (draft, base, false) }
        return (draft, base, true)
    }

    /// The file as it is now: the draft follows it or asks.
    package func follow(saved: String) {
        let (draft, base, conflict) = Self.reconcile(draft: self.draft, base: draftBase, saved: saved)
        if self.draft != draft { self.draft = draft }
        draftBase = base
        if draftConflict != conflict { draftConflict = conflict }
    }

    /// Another section shown while the JSON view stays: its file loaded —
    /// unless something was typed since. Whatever changes the section has
    /// already settled or dropped the old section's draft, and this runs
    /// on the view's next update, later: a reload then threw away what was
    /// typed in between, unasked. Nor after the page went back to its
    /// controls (a section picked, Discard): the view going away still
    /// sees the change, and a draft loaded then counted as the JSON view's.
    package func sectionShown(saved: String) {
        guard mode == .json, draft == nil else { return }
        follow(saved: saved)
    }

    /// The file's text taken: Reload.
    package func reload(saved: String) {
        draft = saved
        draftBase = saved
        draftConflict = false
    }

    /// The draft kept over the file's change: Save writes it.
    package func keepMine(saved: String) {
        draftBase = saved
        draftConflict = false
    }

    /// The draft differs from the file it began from: edits not saved
    /// (SET-U2) — the dot by JSON, and a question before they would go.
    package var draftEdited: Bool {
        guard let draft, let draftBase else { return false }
        return draft != draftBase
    }

    /// The JSON view's draft as the window's close and the app's quit name
    /// it among unsaved changes; nil while it has no edits.
    package var unsavedDraftName: String? { draftEdited ? "\(section.file) in Settings" : nil }

    /// The draft forgotten: the tab closed, another section shown.
    package func dropDraft() {
        draft = nil
        draftBase = nil
        draftConflict = false
    }

    /// The JSON view's Save: the draft written to its section's file.
    /// Refused while the file changed under it and nobody chose yet.
    @discardableResult
    package func saveDraft(settings: Settings, keybindings: Keybindings) -> Bool {
        guard let draft, !draftConflict else { return false }
        // A write that failed keeps the draft edited, its base the file's:
        // the page stays open with it, nothing lost.
        let written = section == .shortcuts ? keybindings.save(text: draft) : settings.save(text: draft)
        guard written else { return false }
        // What is written is the base now: the file's change it makes
        // settles the draft rather than asking about itself.
        draftBase = draft
        return true
    }

    /// The window the page is in, for its questions; set by the window.
    package var hostWindow: (() -> NSWindow?)?

    package enum DraftAnswer: Equatable { case save, discard, cancel }

    /// The question about unsaved edits is on the window now.
    package private(set) var draftQuestionOpen = false

    /// What the question about unsaved edits says. Pure.
    package nonisolated static func draftQuestion(file: String, conflict: Bool) -> (message: String, detail: String) {
        (
            "Save your changes to \(file)?",
            conflict
                ? "\(file) changed since you began typing: Save writes yours over that change, Discard keeps the file as it is now."
                : "Your edits in the JSON view aren't saved. Discard drops them; the file stays as it is."
        )
    }

    /// `then`, once edits in the JSON view are saved or dropped — asked
    /// Save / Discard / Cancel on the window first, as the editor asks
    /// before a file with changes closes. Nothing edited: `then` at once.
    /// No window to ask on: nothing done, so nothing is lost unasked.
    package func settleDraft(settings: Settings, keybindings: Keybindings, then: @escaping @MainActor () -> Void) {
        guard draftEdited else { return then() }
        // One question at a time: a second ⌘W while it is up is ignored,
        // never a second sheet that would act on a page already closed.
        guard !draftQuestionOpen, let window = hostWindow?() else { return }
        draftQuestionOpen = true
        // The file as the question saw it: Save answers for that, not for
        // a change written while the sheet was up.
        let asked = section == .shortcuts ? keybindings.fileText : settings.fileText
        let question = Self.draftQuestion(file: section.file, conflict: draftConflict)
        let alert = NSAlert()
        alert.messageText = question.message
        alert.informativeText = question.detail
        alert.addButton(withTitle: "Save")
        alert.addButton(withTitle: "Cancel")
        alert.addButton(withTitle: "Discard").hasDestructiveAction = true
        Task { @MainActor [weak self] in
            let response = await alert.beginSheetModal(for: window)
            guard let self else { return }
            self.draftQuestionOpen = false
            switch Self.draftAnswer(response) {
            case .save:
                self.saveAnswered(asked: asked, settings: settings, keybindings: keybindings, then: then)
            case .discard:
                self.dropDraft()
                then()
            case .cancel:
                break
            }
        }
    }

    /// Save chosen in the question asked over the file as `asked`: the
    /// change it named is answered. The file changed again since — another
    /// window wrote it while the sheet was up —: the draft kept, the
    /// conflict as it is now, and asked again before anything is written.
    package func saveAnswered(asked: String, settings: Settings, keybindings: Keybindings, then: @escaping @MainActor () -> Void) {
        let now = section == .shortcuts ? keybindings.fileText : settings.fileText
        guard now == asked else {
            follow(saved: now)
            return settleDraft(settings: settings, keybindings: keybindings, then: then)
        }
        draftConflict = false
        // Not written: the page stays, the draft with it.
        guard saveDraft(settings: settings, keybindings: keybindings) else { return NSSound.beep() }
        then()
    }

    package nonisolated static func draftAnswer(_ response: NSApplication.ModalResponse) -> DraftAnswer {
        switch response {
        case .alertFirstButtonReturn: .save
        case .alertThirdButtonReturn: .discard
        default: .cancel
        }
    }

    /// A key recorded for `command` that another command has: the row
    /// asks Reassign / Keep Both / Cancel before anything is written (SET-U8).
    package struct ShortcutClash: Equatable {
        package let command: String
        package let key: KeyCombo
        package let holders: [String]
    }

    @Published package var shortcutClash: ShortcutClash?

    package enum ClashAnswer: Equatable { case reassign, keepBoth, cancel }

    /// A key pressed in a shortcut's recorder: written at once unless
    /// another command has it, then asked in the row.
    package func record(_ command: KeyCommand, _ key: KeyCombo, keybindings: Keybindings) {
        let holders = keybindings.holders(of: key, besides: command)
        guard !holders.isEmpty, keybindings.key(for: command) != key else {
            shortcutClash = nil
            return keybindings.set(command, to: key)
        }
        shortcutClash = ShortcutClash(command: command.id, key: key, holders: holders.map(\.id))
    }

    /// The row's answer: Reassign takes the key from the others, Keep
    /// Both binds it beside them, Cancel writes nothing.
    package func answerClash(_ answer: ClashAnswer, keybindings: Keybindings) {
        guard let clash = shortcutClash else { return }
        shortcutClash = nil
        guard let command = KeyCommands.byID[clash.command] else { return }
        switch answer {
        case .reassign:
            // keybindings.json reloaded while the row asked: Reassign takes
            // the key only from those it named — others holding it now are
            // asked about first, none left and it is simply bound.
            let now = keybindings.holders(of: clash.key, besides: command)
            guard Set(now.map(\.id)) == Set(clash.holders) else {
                return record(command, clash.key, keybindings: keybindings)
            }
            keybindings.reassign(command, to: clash.key, from: now)
        case .keepBoth: keybindings.set(command, to: clash.key)
        case .cancel: break
        }
    }

    /// "⌘T is already New Tab" — the row's question. Pure.
    package nonisolated static func clashText(key: String, holders: [String]) -> String {
        let names = holders.count <= 2 ? holders.joined(separator: " and ") : holders.dropLast().joined(separator: ", ") + " and " + holders.last!
        return "\(key) is already \(names)"
    }

    /// Ghostty's config, which "Open Your Ghostty Config" opens: through
    /// `AppEnvironment`, so an isolated run never opens or makes the user's.
    package var ghosttyConfig = AppEnvironment.editableGhosttyConfig
    /// It was asked for and isn't there: Create offered.
    @Published package var ghosttyConfigMissing = false
    /// Opens a file in the window's editor (`openInEditor`); set by the window.
    package var openFile: ((URL) -> Void)?

    /// Ghostty's config in Overterm's own editor (SET-U13); not there, said
    /// and offered — never made unasked.
    package func openGhosttyConfig() {
        guard FileManager.default.fileExists(atPath: ghosttyConfig.path) else {
            ghosttyConfigMissing = true
            return
        }
        ghosttyConfigMissing = false
        openFile?(ghosttyConfig)
    }

    /// Create: the file made with a line saying where its options are, then opened.
    package func createGhosttyConfig() {
        try? FileManager.default.createDirectory(at: ghosttyConfig.deletingLastPathComponent(), withIntermediateDirectories: true)
        if !FileManager.default.fileExists(atPath: ghosttyConfig.path) {
            FileManager.default.createFile(atPath: ghosttyConfig.path, contents: Data("# Ghostty config: https://ghostty.org/docs/config\n".utf8))
        }
        openGhosttyConfig()
    }

    /// A value the page won't write, and why.
    package struct Refused: Error, Equatable {
        package let message: String
    }

    /// An integer typed beside its stepper, checked against the schema's
    /// range (SET-U10). Pure.
    package nonisolated static func integer(_ text: String, in range: ClosedRange<Int>) -> Result<Int, Refused> {
        let text = text.trimmingCharacters(in: .whitespaces)
        guard let number = Int(text) else { return .failure(Refused(message: "“\(text)” isn't a whole number.")) }
        guard range.contains(number) else {
            return .failure(Refused(message: "\(number) is outside \(range.lowerBound)–\(range.upperBound)."))
        }
        return .success(number)
    }

    /// A font family typed by name, as installed (its own spelling), or
    /// said missing (SET-U10). Pure.
    package nonisolated static func fontFamily(_ name: String, installed: [String]) -> Result<String, Refused> {
        let name = name.trimmingCharacters(in: .whitespaces)
        if let family = installed.first(where: { $0.caseInsensitiveCompare(name) == .orderedSame }) { return .success(family) }
        return .failure(Refused(message: "No font named “\(name)” is installed on this Mac, so it isn't saved."))
    }

    /// A section picked in the list: edits in the JSON view asked about
    /// first (SET-U2), never dropped silently.
    package func select(_ section: SettingsSection, settings: Settings, keybindings: Keybindings) {
        settleDraft(settings: settings, keybindings: keybindings) { [weak self] in self?.show(section) }
    }
    // MARK: A section's Reset (SET-G7)

    /// Whether a section's header offers Reset Section…: those drawn as
    /// rows of settings. Keyboard Shortcuts has its own Reset All, Themes
    /// picks through its gallery (and Back), About's are a few switches. Pure.
    package nonisolated static func offersSectionReset(_ section: SettingsSection) -> Bool {
        ![.shortcuts, .themes, .about].contains(section)
    }

    /// The settings Reset would take back: those the file sets, and any
    /// held — in the section's order. Never a security setting
    /// (`heldWhenEditedOutside`): its default may turn an agent's access
    /// back on (`database.agentAccess`, `api.agentControl`), so it is
    /// changed only one at a time (`keptOnReset`).
    package func resettable(in section: SettingsSection, settings: Settings) -> [SettingSpec] {
        SettingsSchema.specs(in: section).filter { !$0.heldWhenEditedOutside && (settings.isSet($0.key) || settings.held[$0.key] != nil) }
    }

    /// The section's security settings the file sets, or held: what Reset
    /// leaves as they are, named in its question.
    package func keptOnReset(in section: SettingsSection, settings: Settings) -> [SettingSpec] {
        SettingsSchema.specs(in: section).filter { $0.heldWhenEditedOutside && (settings.isSet($0.key) || settings.held[$0.key] != nil) }
    }

    /// What the question says: the section, then every setting it takes
    /// back by title and key, so nothing goes unnamed — and the security
    /// settings it leaves, with why. Pure.
    package nonisolated static func sectionResetQuestion(
        section: String, settings: [(title: String, key: String)], kept: [(title: String, key: String)] = []
    ) -> (title: String, detail: String) {
        let count = settings.count == 1 ? "This setting goes" : "These \(settings.count) settings go"
        let lines = settings.map { "• \($0.title) (\($0.key))" }
        var detail =
            "\(count) back to the default, taken out of settings.json; the file's other lines and comments stay.\n\n" + lines.joined(separator: "\n")
        if !kept.isEmpty {
            detail +=
                "\n\nLeft as they are — security settings, whose defaults can let agents in again; change each on its own:\n"
                + kept.map { "• \($0.title) (\($0.key))" }.joined(separator: "\n")
        }
        return ("Reset \(section) to Its Defaults?", detail)
    }

    /// Reset Section…: asked on the window, every setting named, then
    /// taken back in one write. Nothing set: nothing asked.
    package func askSectionReset(_ section: SettingsSection, settings: Settings) {
        let specs = resettable(in: section, settings: settings)
        guard !specs.isEmpty, let window = hostWindow?() else { return }
        let kept = keptOnReset(in: section, settings: settings)
        let question = Self.sectionResetQuestion(section: section.title, settings: specs.map { ($0.title, $0.key) }, kept: kept.map { ($0.title, $0.key) })
        let keys = specs.map(\.key)
        WriteConfirmation(title: question.title, detail: question.detail, button: "Reset", destroys: true).present(on: window) { _ in
            settings.reset(keys)
        }
    }

    /// Themes: the gallery's own search and filter, and — when a theme
    /// follows macOS — which of the two a pick goes to.
    @Published package var themeSearch = ""
    @Published package var themeShowing: ThemeCatalog.Showing = .popular
    @Published package var themeSlot: ThemeSlot = .dark
    /// The theme each slot had before the last pick, this session: Back's (SET-U6).
    @Published package var themeHistory = ThemeHistory()
    /// The window's: a line typed into a new tab and left there, no Return (SET-U12).
    package var typeInNewTab: (String) -> Void = { _ in }

    package var sections: [SettingsSection] { searchResults.sections }

    /// The search's answer for `search`, worked out once a query and read
    /// by every part of the page — the list, the counts, the rows — on
    /// every redraw (SET-U5).
    package var searchResults: SettingsSearchResults {
        let query = search.trimmingCharacters(in: .whitespaces)
        if let cached = searchCache, cached.query == query { return cached }
        let index = searchIndex ?? SettingsSearchIndex.make()
        searchIndex = index
        let made = index.results(for: query)
        searchCache = made
        return made
    }
    private var searchIndex: SettingsSearchIndex?
    private var searchCache: SettingsSearchResults?

    /// The answer for no query: every row, what a section's page shows —
    /// the same while a search's list is over it.
    package var unfiltered: SettingsSearchResults {
        if let made = unfilteredCache { return made }
        let index = searchIndex ?? SettingsSearchIndex.make()
        searchIndex = index
        let made = index.results(for: "")
        unfilteredCache = made
        return made
    }
    private var unfilteredCache: SettingsSearchResults?

    /// The search's list as rows, worked out once a query.
    package var resultItems: [SettingsResultItem] {
        let results = searchResults
        if let cached = itemsCache, cached.query == results.query { return cached.items }
        let items = SettingsResultItem.list(results)
        itemsCache = (results.query, items)
        return items
    }
    private var itemsCache: (query: String, items: [SettingsResultItem])?

    /// A search with text: every matching row, under its section, in one
    /// list (SET-U5).
    package var searching: Bool { !search.trimmingCharacters(in: .whitespaces).isEmpty }

    /// A section picked in the list while searching: its matches scrolled to.
    @Published package private(set) var revealed: SettingsSection?
    @Published package private(set) var revealRequest = 0

    package func reveal(_ section: SettingsSection) {
        revealed = section
        revealRequest += 1
    }

    /// The anchor of a section's header in the search's list.
    package nonisolated static func resultsAnchor(_ section: SettingsSection) -> String { "settings.results.\(section.rawValue)" }

    /// Fixed-pitch font families, for the font picker.
    package lazy var monospacedFamilies: [String] = NSFontManager.shared.availableFontFamilies.filter { family in
        guard let member = NSFontManager.shared.availableMembers(ofFontFamily: family)?.first, let name = member.first as? String else { return false }
        return NSFont(name: name, size: 12)?.isFixedPitch == true
    }

    /// Ghostty's bundled themes (Contents/Resources/ghostty/themes).
    package lazy var themes: [String] = {
        guard let dir = Bundle.main.resourceURL?.appendingPathComponent("ghostty/themes") else { return [] }
        return ((try? FileManager.default.contentsOfDirectory(atPath: dir.path)) ?? []).filter { !$0.hasPrefix(".") }
            .sorted { $0.localizedCaseInsensitiveCompare($1) == .orderedAscending }
    }()

    package func options(for source: SettingSource) -> [String] {
        switch source {
        case .monospacedFonts: monospacedFamilies
        case .themes: themes
        }
    }

    package func show(_ section: SettingsSection, focus key: String? = nil) {
        self.section = section
        focus = key
        if key != nil { focusRequest += 1 }
        // A search that would hide the row is cleared.
        if let key, let spec = SettingsSchema.all.first(where: { $0.key == key }), !spec.matches(search) { search = "" }
        mode = .ui
        dropDraft()
    }
}

/// The Settings tab: sections on the left, the chosen one on the right —
/// as controls, or as the JSON file they write.
package struct SettingsPageView: View {
    /// The page as the window holds it: pinned by its constraints, never
    /// sized by its content. With the hosting view's default sizing, every
    /// change — each query applied — measured the whole page's ideal and
    /// minimum size, every row of the search's lazy list made and laid out
    /// to find it.
    package static func hostingView(model: SettingsPageModel, settings: Settings, keybindings: Keybindings, theme: ChromeTheme) -> NSHostingView<Self> {
        let host = NSHostingView(rootView: SettingsPageView(model: model, settings: settings, keybindings: keybindings, theme: theme))
        host.sizingOptions = []
        return host
    }

    @ObservedObject package var model: SettingsPageModel
    @ObservedObject package var settings: Settings
    @ObservedObject package var keybindings: Keybindings
    @ObservedObject package var theme: ChromeTheme
    @ObservedObject private var search: SettingsSearchState

    package init(model: SettingsPageModel, settings: Settings, keybindings: Keybindings, theme: ChromeTheme) {
        self._model = ObservedObject(wrappedValue: model)
        self._search = ObservedObject(wrappedValue: model.searchState)
        self._settings = ObservedObject(wrappedValue: settings)
        self._keybindings = ObservedObject(wrappedValue: keybindings)
        self._theme = ObservedObject(wrappedValue: theme)
    }

    package var body: some View {
        HStack(spacing: 0) {
            sidebar.background(theme.panelGround)
            Rectangle().fill(theme.dimText.opacity(0.15)).frame(width: 1)
            content
        }
        .background(Color(nsColor: GhosttyRuntime.shared.backgroundColor))
        .environment(\.colorScheme, theme.isDark ? .dark : .light)
    }

    /// The search's list instead of one section: while it has text, in the UI view.
    private var showsResults: Bool { model.searching && model.mode == .ui }

    private var sidebar: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 6) {
                Image(systemName: "magnifyingglass").foregroundStyle(theme.dimText)
                SettingsSearchField(model: model, search: search)
            }
            .padding(.horizontal, 10)
            .frame(height: ChromeMetrics.row(30))
            .background(RoundedRectangle(cornerRadius: 7).fill(theme.selected.opacity(0.6)))
            .padding(.bottom, 8)
            ForEach(model.sections) { section in
                Button {
                    // Searching: its matches in the list, nothing left.
                    if showsResults { model.reveal(section) } else { model.select(section, settings: settings, keybindings: keybindings) }
                } label: {
                    HStack {
                        Label(section.title, systemImage: section.symbol)
                        Spacer(minLength: 4)
                        // The count's room; the count itself is laid over the button.
                        if model.searching { matchCount(section).hidden() }
                    }
                    .foregroundStyle(model.section == section ? theme.text : theme.dimText)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 10)
                    .frame(height: ChromeMetrics.row(30))
                    .background(RoundedRectangle(cornerRadius: 7).fill(model.section == section ? theme.selected : .clear))
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                // Its own element: inside the button's label SwiftUI folds
                // it into the button's one, its identifier gone.
                .overlay(alignment: .trailing) {
                    if model.searching {
                        matchCount(section)
                            .foregroundStyle(model.section == section ? theme.text : theme.dimText)
                            .padding(.trailing, 10)
                            .allowsHitTesting(false)
                            .accessibilityIdentifier("settings.matchCount.\(section.rawValue)")
                    }
                }
            }
            Spacer()
        }
        .padding(14)
        .frame(width: 240)
    }

    private func matchCount(_ section: SettingsSection) -> some View {
        Text(verbatim: "\(model.searchResults.count(section))").monospacedDigit().font(.caption)
    }

    private var content: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text(verbatim: showsResults ? "Matches for “\(model.search.trimmingCharacters(in: .whitespaces))”" : model.section.title)
                    .font(.system(size: ChromeMetrics.text(22), weight: .semibold)).foregroundStyle(theme.text)
                Spacer()
                if model.section != .about && !showsResults {
                    // Edits in the JSON view not saved yet (SET-U2).
                    if model.draftEdited {
                        Circle().fill(theme.accent).frame(width: 7, height: 7)
                            .help("\(model.section.file): edits not saved" as String)
                            .accessibilityLabel(Text(verbatim: "\(model.section.file): edits not saved"))
                            .accessibilityIdentifier("settings.json.unsaved")
                    }
                    if model.mode == .ui && SettingsPageModel.offersSectionReset(model.section) {
                        let count = model.resettable(in: model.section, settings: settings).count
                        Button("Reset Section…") { model.askSectionReset(model.section, settings: settings) }
                            .buttonStyle(.link)
                            .disabled(count == 0)
                            .help(
                                count == 0
                                    ? "Every setting here is at its default" as String
                                    : "Put the \(count) settings changed here back to their defaults — asked first" as String
                            )
                            .accessibilityIdentifier("settings.resetSection")
                    }
                    Picker("", selection: $model.mode) {
                        Text("UI").tag(SettingsPageModel.Mode.ui)
                        Text("JSON").tag(SettingsPageModel.Mode.json)
                    }
                    .pickerStyle(.segmented)
                    .fixedSize()
                    .help("Edit \(model.section.file) itself" as String)
                }
            }
            .padding(.horizontal, 32)
            .padding(.top, 24)
            .padding(.bottom, 12)
            if model.mode == .json && model.section != .about {
                SettingsJSONView(model: model, settings: settings, keybindings: keybindings, theme: theme)
            } else {
                // The section stays under the search's list, hidden: the
                // first letter typed and the field cleared each made the
                // whole section again — a tenth of a second and more.
                ZStack(alignment: .topLeading) {
                    sectionPage
                        .opacity(showsResults ? 0 : 1)
                        .allowsHitTesting(!showsResults)
                        .accessibilityHidden(showsResults)
                    if showsResults { results }
                }
                // The rest of the page, whatever is in it: the stacks
                // around never measure the lists to place them.
                .frame(minWidth: 0, maxWidth: .infinity, minHeight: 0, maxHeight: .infinity, alignment: .topLeading)
            }
        }
    }

    /// The section's controls, scrolling.
    private var sectionPage: some View {
        ScrollViewReader { proxy in
            ScrollView {
                VStack(alignment: .leading, spacing: 22) {
                    problems
                    sectionBody
                }
                .padding(.horizontal, 32)
                .padding(.bottom, 32)
                // The themes gallery wants the window; a column of
                // controls is unreadable that wide.
                .frame(maxWidth: model.section == .themes ? 1240 : 760, alignment: .leading)
                .frame(maxWidth: .infinity, alignment: .leading)
                // The page's scroll view, for what inside it scrolls
                // (the themes gallery's arrows): a reader inside it can't.
                .environment(\.settingsScroll, proxy)
            }
            // Opened on a setting (⌘K): its row brought into view.
            .onAppear { scroll(proxy) }
            .onChange(of: model.focusRequest) { _, _ in scroll(proxy) }
        }
    }

    /// Every matching row under its section's header, one scrolling list
    /// (SET-U5); a header opens its section.
    private var results: some View {
        SettingsResultsList(model: model, search: search, settings: settings, keybindings: keybindings, theme: theme)
    }

    private func scroll(_ proxy: ScrollViewProxy) {
        guard let key = model.focus else { return }
        // Themes draws its settings as one block, not a row each.
        let anchor = model.section == .themes && !showsResults ? ThemesSettings.currentID : key
        DispatchQueue.main.async { withMotion { proxy.scrollTo(anchor, anchor: .center) } }
    }

    @ViewBuilder private var problems: some View {
        let list = model.section == .shortcuts ? keybindings.problems + keybindings.sequenceProblems : settings.problems
        if !list.isEmpty {
            VStack(alignment: .leading, spacing: 6) {
                ForEach(list, id: \.self) { Label($0, systemImage: "exclamationmark.triangle").font(.callout) }
                Button("Fix in \(model.section.file)" as String) { model.mode = .json }
            }
            .foregroundStyle(.orange)
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(RoundedRectangle(cornerRadius: 8).fill(Color.orange.opacity(0.12)))
        }
    }

    @ViewBuilder private var sectionBody: some View {
        switch model.section {
        case .shortcuts:
            ShortcutsSettings(model: model, keybindings: keybindings, theme: theme)
        case .about:
            SpecRows(section: .about, model: model, settings: settings, theme: theme)
            UpdateNotes(updates: .shared, model: model, theme: theme)
            AboutSettings(updates: .shared, theme: theme)
        case .themes:
            ThemesSettings(model: model, settings: settings, catalog: .shared, theme: theme)
        default:
            if model.section == .browser { BrowserPresetsSettings(settings: settings, theme: theme) }
            SpecRows(section: model.section, model: model, settings: settings, theme: theme)
            if model.section == .appearance || model.section == .terminal { GhosttyNote(model: model, theme: theme) }
            if model.section == .browser {
                BrowserDefaultSettings(theme: theme)
                BrowserSitePermissionsSettings(store: .shared, settings: settings, theme: theme)
                BrowserImportSettings(settings: settings, theme: theme)
                BrowserPasswordsSettings(logins: .shared, settings: settings, theme: theme)
                BrowserExtensionsSettings(extensions: .shared, settings: settings, theme: theme)
            }
            if model.section == .clipboard { ClipboardSettingsStatus(history: .shared, theme: theme) }
            if model.section == .general { SecuritySettingsHistoryView(settings: settings, theme: theme) }
            if model.section == .agents {
                AgentCapabilitiesTable(settings: settings, theme: theme)
                AgentToolsOverview(settings: settings, theme: theme)
            }
        }
    }
}

/// One row of the search's list: a section's header, a group's title, a
/// setting, a command… — each its own item of one lazy stack, so a query
/// makes and lays out only the rows on screen.
package enum SettingsResultItem: Identifiable {
    case empty
    case header(SettingsSection, first: Bool)
    case groupTitle(SettingsSection, String)
    case spec(SettingSpec)
    case aboutPage
    case shortcutsHint
    case command(KeyCommand)
    case mouseTitle
    case mouse(Int, Shortcut)
    case pageKeysNote
    case pageHeading(String)
    case pageKey(String, Int, Shortcut)

    /// A setting's is its key and a header's its anchor: what the list
    /// scrolls to (⌘K's focus, a section picked in the sidebar).
    package var id: String {
        switch self {
        case .empty: "empty"
        case .header(let section, _): SettingsPageModel.resultsAnchor(section)
        case .groupTitle(let section, let title): "group.\(section.rawValue).\(title)"
        case .spec(let spec): spec.key
        case .aboutPage: "about.page"
        case .shortcutsHint: "shortcuts.hint"
        case .command(let command): "command.\(command.id)"
        case .mouseTitle: "mouse"
        case .mouse(let index, _): "mouse.\(index)"
        case .pageKeysNote: "pageKeys.note"
        case .pageHeading(let heading): "pageKeys.\(heading)"
        case .pageKey(let heading, let index, _): "pageKeys.\(heading).\(index)"
        }
    }

    /// The rows `results` shows, in the order the page draws them. Pure.
    package static func list(_ results: SettingsSearchResults) -> [SettingsResultItem] {
        var items: [SettingsResultItem] = []
        if results.sections.isEmpty { items.append(.empty) }
        for section in results.sections {
            items.append(.header(section, first: items.isEmpty))
            switch section {
            case .shortcuts:
                if !results.searching || !results.commands.isEmpty { items.append(.shortcutsHint) }
                for group in results.commandGroups where !group.commands.isEmpty {
                    items.append(.groupTitle(section, group.title))
                    items += group.commands.map { .command($0) }
                }
                if !results.mouse.isEmpty {
                    items.append(.mouseTitle)
                    items += results.mouse.enumerated().map { .mouse($0.offset, $0.element) }
                }
                if !results.pageKeys.isEmpty { items.append(.pageKeysNote) }
                for group in results.pageKeys {
                    items.append(.pageHeading(group.heading))
                    items += group.rows.enumerated().map { .pageKey(group.heading, $0.offset, $0.element) }
                }
            default:
                for group in results.groups(in: section) {
                    items.append(.groupTitle(section, group.title))
                    items += group.specs.map { .spec($0) }
                }
                if section == .about && results.aboutPageOnly { items.append(.aboutPage) }
            }
        }
        return items
    }
}

/// The search's list (SET-U5): one lazy stack over `SettingsResultItem`s.
/// A stack of every match — "a" matches nearly every setting, command and
/// page key — made and laid out each one on every query: over a second.
private struct SettingsResultsList: View {
    @ObservedObject var model: SettingsPageModel
    @ObservedObject var search: SettingsSearchState
    @ObservedObject var settings: Settings
    @ObservedObject var keybindings: Keybindings
    @ObservedObject var theme: ChromeTheme
    /// The command whose key is being recorded.
    @State private var recording: String?

    /// The spacing the section stacks it replaces gave: between a
    /// section's parts, and between sections.
    private static let partGap: CGFloat = 10
    private static let sectionGap: CGFloat = 22

    var body: some View {
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    ForEach(model.resultItems) { item in
                        row(item)
                    }
                }
                .padding(.horizontal, 32)
                .padding(.bottom, 32)
                .frame(maxWidth: 760, alignment: .leading)
                .frame(minWidth: 0, maxWidth: .infinity, alignment: .leading)
            }
            .onChange(of: model.revealRequest) { _, _ in
                guard let section = model.revealed else { return }
                withMotion { proxy.scrollTo(SettingsPageModel.resultsAnchor(section), anchor: .top) }
            }
            .onAppear { scroll(proxy) }
            .onChange(of: model.focusRequest) { _, _ in scroll(proxy) }
        }
    }

    private func scroll(_ proxy: ScrollViewProxy) {
        guard let key = model.focus else { return }
        DispatchQueue.main.async { withMotion { proxy.scrollTo(key, anchor: .center) } }
    }

    private var divider: some View { Rectangle().fill(theme.dimText.opacity(0.12)).frame(height: 1) }

    private func title(_ text: Text) -> some View {
        text.font(.system(size: ChromeMetrics.text(13), weight: .semibold)).foregroundStyle(theme.dimText).padding(.top, Self.partGap).padding(.bottom, 6)
    }

    /// Spaced as the stacks it replaces spaced them (`partGap`, `sectionGap`).
    @ViewBuilder private func row(_ item: SettingsResultItem) -> some View {
        switch item {
        case .empty:
            Text(verbatim: "No setting or shortcut matches.").foregroundStyle(theme.dimText)
        case .header(let section, let first):
            HStack {
                Label(section.title, systemImage: section.symbol)
                    .font(.system(size: ChromeMetrics.text(17), weight: .semibold)).foregroundStyle(theme.text)
                Spacer()
                Button("Open \(section.title)" as String) {
                    model.search = ""
                    model.select(section, settings: settings, keybindings: keybindings)
                }
                .buttonStyle(.link)
            }
            .padding(.top, first ? 0 : Self.sectionGap)
            .id(SettingsPageModel.resultsAnchor(section))
            .accessibilityIdentifier(SettingsPageModel.resultsAnchor(section))
        case .groupTitle(_, let text):
            title(Text(verbatim: text))
        case .spec(let spec):
            VStack(alignment: .leading, spacing: 0) {
                SettingRow(spec: spec, model: model, settings: settings, theme: theme)
                    // The row ⌘K opened the page on, marked until another is.
                    .background(RoundedRectangle(cornerRadius: 6).fill(model.focus == spec.key ? theme.selected : .clear).padding(.horizontal, -8))
                    .accessibilityAddTraits(model.focus == spec.key ? .isSelected : [])
                divider
            }
            .id(spec.key)
        case .aboutPage:
            // Only its words matched: its page, the one row counted.
            Text(verbatim: "Overterm's version, its updates and what each release changed are on About.")
                .foregroundStyle(theme.dimText)
                .padding(.top, Self.partGap)
                .accessibilityIdentifier("settings.results.about.page")
        case .shortcutsHint:
            HStack {
                Text("Click a shortcut, then press the keys. Esc cancels; ⌫ removes it.")
                    .font(.caption).foregroundStyle(theme.dimText)
                Spacer()
                Button("Reset All") { keybindings.resetAll() }.disabled(keybindings.entries.isEmpty)
            }
            .padding(.top, Self.partGap)
        case .command(let command):
            VStack(alignment: .leading, spacing: 0) {
                ShortcutRow(
                    command: command, model: model, clash: model.shortcutClash?.command == command.id ? model.shortcutClash : nil, keybindings: keybindings,
                    theme: theme, recording: $recording)
                divider
            }
        case .mouseTitle:
            title(Text("Mouse and dropping"))
        case .mouse(_, let shortcut):
            VStack(alignment: .leading, spacing: 0) {
                HStack {
                    Text(verbatim: shortcut.title).foregroundStyle(theme.text)
                    Spacer()
                    Text(verbatim: shortcut.keys).foregroundStyle(theme.dimText)
                }
                .padding(.vertical, 8)
                divider
            }
        case .pageKeysNote:
            Text(verbatim: "The pages' own keys, answered while a page's list has the keyboard. They can't be changed here; ? on a page lists them too.")
                .font(.caption).foregroundStyle(theme.dimText)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.top, Self.partGap)
                .accessibilityIdentifier("settings.pageKeys.note")
        case .pageHeading(let heading):
            // The group's element: its rows lie beside it in the lazy list.
            title(Text(verbatim: heading))
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier("settings.pageKeys.\(heading)")
        case .pageKey(_, _, let shortcut):
            VStack(alignment: .leading, spacing: 0) {
                HStack {
                    Text(verbatim: shortcut.title).foregroundStyle(theme.text)
                    Spacer()
                    Text(verbatim: shortcut.keys).font(.system(size: ChromeMetrics.text(12), design: .monospaced)).foregroundStyle(theme.dimText)
                }
                .padding(.vertical, 8)
                divider
            }
        }
    }
}

/// The search's field. What is typed stays here, so a keystroke redraws
/// the field alone — bound to the model, every keystroke redrew the whole
/// page and every row in it. The page follows after a pause in typing
/// (`SettingsPageModel.searchDelay`), at once when the field is cleared or
/// Return is pressed; the model's `search` set from elsewhere (a picked
/// row, Open, a scenario) comes back into the field.
private struct SettingsSearchField: View {
    let model: SettingsPageModel
    @ObservedObject var search: SettingsSearchState
    @State private var text = ""
    /// What this field last gave the model: a change to `search` that isn't
    /// it came from elsewhere.
    @State private var sent = ""
    @State private var pending: Task<Void, Never>?

    var body: some View {
        TextField("Search settings", text: $text)
            .textFieldStyle(.plain)
            .accessibilityIdentifier("settings.search")
            .onAppear {
                text = model.search
                sent = model.search
            }
            .onDisappear { pending?.cancel() }
            .onChange(of: text) { _, typed in typedChanged(typed) }
            .onSubmit { apply(text) }
            .onChange(of: model.search) { _, applied in
                guard applied != sent else { return }
                pending?.cancel()
                pending = nil
                sent = applied
                text = applied
            }
    }

    private func typedChanged(_ typed: String) {
        pending?.cancel()
        pending = nil
        guard typed != model.search else { return }
        // Cleared: the section comes back at once.
        guard !typed.trimmingCharacters(in: .whitespaces).isEmpty else { return apply(typed) }
        pending = Task { @MainActor in
            try? await Task.sleep(nanoseconds: SettingsPageModel.searchDelay)
            guard !Task.isCancelled else { return }
            apply(typed)
        }
    }

    private func apply(_ typed: String) {
        pending?.cancel()
        pending = nil
        sent = typed
        if model.search != typed { model.search = typed }
    }
}

/// Settings ▸ Agents: what each agent gets, side by side (AGT-N7) — made
/// from the launch code (`AgentCapabilities`), never written by hand: the
/// line Overterm types, the bridge, how it says it waits, the Inbox,
/// Terraform's guard.
private struct AgentCapabilitiesTable: View {
    @ObservedObject var settings: Settings
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text("What each agent gets").font(.system(size: ChromeMetrics.text(13), weight: .semibold)).foregroundStyle(theme.dimText)
                .padding(.bottom, 4)
            Text("Made from what Overterm types to start each one, with your arguments above.")
                .font(.caption).foregroundStyle(theme.dimText).padding(.bottom, 6)
            ForEach(AgentCapabilities.all(settings: settings)) { row in
                VStack(alignment: .leading, spacing: 4) {
                    HStack(spacing: 6) {
                        Image(systemName: row.agent.symbol).foregroundStyle(theme.dimText).frame(width: 16).accessibilityHidden(true)
                        Text(verbatim: row.agent.productName).font(.system(size: ChromeMetrics.text(12), weight: .semibold)).foregroundStyle(theme.text)
                    }
                    Text(verbatim: row.launchLine)
                        .font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.text)
                        .lineLimit(3).truncationMode(.middle).textSelection(.enabled)
                        .help(row.launchLine)
                    fact("Overterm's tools", row.bridgeHow)
                    fact("Says it's waiting", row.waiting)
                    fact("Answered from the Inbox", row.inbox)
                    fact("Terraform guard", row.terraform.map { "\($0.word) — \(row.terraformNote)" } ?? row.terraformNote)
                    fact(
                        "Mass kill guard",
                        settings.agentKillGuard ? "\(row.kills.word) — \(row.killsNote.isEmpty ? "no per-command deny" : row.killsNote)" : "Off (agents.killGuard)")
                    fact("Policy profiles", "\(row.policy.word) — \(row.policyNote)")
                    fact("Isolation", row.sandboxHow)
                    if let mode = settings.permissionMode(for: row.agent) {
                        fact("Permission mode", mode.label)
                    } else if let note = row.agent.permissionModeNote {
                        fact("Permission mode", note)
                    }
                }
                .padding(.vertical, 6)
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("settings.agentTable.\(row.agent.rawValue)")
                Rectangle().fill(theme.dimText.opacity(0.12)).frame(height: 1)
            }
        }
        .padding(.bottom, 16)
    }

    private func fact(_ label: String, _ value: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Text(verbatim: label).foregroundStyle(theme.dimText).frame(width: 150, alignment: .leading)
            Text(verbatim: value).foregroundStyle(theme.text).fixedSize(horizontal: false, vertical: true)
        }
        .font(.system(size: ChromeMetrics.text(11)))
    }
}

/// Settings ▸ Agents: what agents may reach through Overterm's MCP server,
/// every feature's switch at a glance (MCP-U3) — read only; each is
/// changed in its own section.
private struct AgentToolsOverview: View {
    @ObservedObject var settings: Settings
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text("Overterm's tools for agents").font(.system(size: ChromeMetrics.text(13), weight: .semibold)).foregroundStyle(theme.dimText)
                .padding(.bottom, 4)
            Text(verbatim: bridge)
                .font(.caption).foregroundStyle(theme.dimText).padding(.bottom, 6)
                .accessibilityIdentifier("settings.agentTools.bridge")
            ForEach(AgentToolsSummary.rows { settings.value($0) }) { row in
                HStack {
                    Text(verbatim: row.feature).foregroundStyle(theme.text)
                    Spacer()
                    Text(verbatim: row.state).foregroundStyle(row.state == "off" ? theme.dimText : theme.text)
                    Text(verbatim: "Settings ▸ \(row.section)").font(.caption).foregroundStyle(theme.dimText).frame(width: 150, alignment: .trailing)
                }
                .font(.system(size: ChromeMetrics.text(12)))
                .padding(.vertical, 5)
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("settings.agentTools.\(row.feature)")
                Rectangle().fill(theme.dimText.opacity(0.12)).frame(height: 1)
            }
            Text("Every write is asked first: on the agent's window when it is in front, else as a card in the Inbox. Tab Info lists a tab's last calls.")
                .font(.caption).foregroundStyle(theme.dimText).fixedSize(horizontal: false, vertical: true).padding(.top, 6)
        }
    }

    private var bridge: String {
        BrowserBridge.shared.port.map { "The bridge is serving on 127.0.0.1:\($0), a path and token per pane." } ?? "The bridge isn't serving: no agent reaches these tools now."
    }
}

/// Beside an agent tool setting changed after a running agent read its
/// tools (MCP-U4): that agent doesn't see the change until it connects
/// again. Nothing while no agent's list is behind.
private struct AgentToolsBehindNote: View {
    let key: String
    @ObservedObject var theme: ChromeTheme
    @ObservedObject private var listings = MCPToolListings.shared

    init(key: String, theme: ChromeTheme) {
        self.key = key
        self.theme = theme
    }

    var body: some View {
        if listings.isBehind(key) {
            Label {
                Text(verbatim: MCPToolListings.note)
            } icon: {
                Image(systemName: "arrow.clockwise.circle")
            }
            .font(.caption).foregroundStyle(theme.dimText).fixedSize(horizontal: false, vertical: true)
            .accessibilityIdentifier("settings.agentToolsBehind.\(key)")
        }
    }
}

/// A section's settings, grouped, as rows.
private struct SpecRows: View {
    let section: SettingsSection
    @ObservedObject var model: SettingsPageModel
    @ObservedObject var settings: Settings
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        // Every row: the page's own, never the search's (`SettingsResultsList`).
        ForEach(model.unfiltered.groups(in: section)) { group in
            VStack(alignment: .leading, spacing: 0) {
                Text(group.title).font(.system(size: ChromeMetrics.text(13), weight: .semibold)).foregroundStyle(theme.dimText).padding(.bottom, 6)
                ForEach(group.specs) { spec in
                    SettingRow(spec: spec, model: model, settings: settings, theme: theme)
                        .id(spec.key)
                        // The row ⌘K opened the page on, marked until another is.
                        .background(RoundedRectangle(cornerRadius: 6).fill(model.focus == spec.key ? theme.selected : .clear).padding(.horizontal, -8))
                        .accessibilityAddTraits(model.focus == spec.key ? .isSelected : [])
                    Rectangle().fill(theme.dimText.opacity(0.12)).frame(height: 1)
                }
            }
        }
    }
}

/// One setting: what it is on the left, its control on the right, and a
/// way back to the default when it is set.
private struct SettingRow: View {
    let spec: SettingSpec
    /// Not observed: a row reads nothing of the page's state, only calls
    /// it. Observed, every row drew itself again at every change of the
    /// page — each query applied.
    let model: SettingsPageModel
    @ObservedObject var settings: Settings
    @ObservedObject var theme: ChromeTheme
    /// A help that names a command says its key as bound now (`SettingSpec.helpText`).
    @ObservedObject var keys: Keybindings = .shared

    private var enabled: Bool { spec.requires.map { settings.isInEffect($0) } ?? true }

    var body: some View {
        switch spec.kind {
        case .order(let options):
            under { SettingOrderList(spec: spec, options: options, settings: settings, theme: theme) }
        case .list(let placeholder):
            under { SettingListEditor(spec: spec, placeholder: placeholder, settings: settings, theme: theme) }
        case .entries where spec.key == BrowserProfiles.key:
            under { BrowserProfilesEditor(settings: settings, theme: theme) }
        case .entries(let entries):
            under { SettingEntriesSummary(spec: spec, entries: entries, model: model, settings: settings, theme: theme) }
        default:
            row
        }
    }

    /// A list is too tall for the right of the row: it goes under.
    private func under(@ViewBuilder _ content: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .center, spacing: 16) {
                description
                Spacer(minLength: 12)
                reset
            }
            content().disabled(!enabled)
        }
        .padding(.vertical, 10)
        .opacity(enabled ? 1 : 0.5)
    }

    private var description: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(spec.title).foregroundStyle(theme.text)
            if let help = spec.helpText(keys: keys) {
                Text(verbatim: help).font(.caption).foregroundStyle(theme.dimText).fixedSize(horizontal: false, vertical: true)
            }
            if spec.heldWhenEditedOutside {
                Text("Changed in settings.json outside this page, it waits for your Keep in a banner first.")
                    .font(.caption).foregroundStyle(theme.dimText).fixedSize(horizontal: false, vertical: true)
            }
            if AgentToolsSummary.keys.contains(spec.key) {
                AgentToolsBehindNote(key: spec.key, theme: theme)
            }
            Text(verbatim: spec.key).font(.system(size: ChromeMetrics.text(10), design: .monospaced)).foregroundStyle(theme.dimText.opacity(0.7))
        }
    }

    private var row: some View {
        HStack(alignment: .center, spacing: 16) {
            description
            Spacer(minLength: 12)
            // Its title says it to VoiceOver: the control's own label is hidden (A11Y-N2).
            control.disabled(!enabled).accessibilityLabel(Text(spec.title))
            reset
        }
        .padding(.vertical, 10)
        .opacity(enabled ? 1 : 0.5)
    }

    private var reset: some View {
        Button {
            model.setSetting(spec.key, nil, settings: settings)
        } label: {
            Image(systemName: "arrow.uturn.backward").font(.system(size: ChromeMetrics.text(11)))
        }
        .buttonStyle(.plain)
        .foregroundStyle(theme.dimText)
        .help(spec.defaultValue == nil ? "Back to your Ghostty config" : "Back to the default")
        .opacity(settings.isSet(spec.key) ? 1 : 0)
        .disabled(!settings.isSet(spec.key))
    }

    /// Unset Ghostty settings show what Ghostty uses now.
    private var unsetLabel: String { "From your Ghostty config" }

    @ViewBuilder private var control: some View {
        if spec.key == "browser.agentProfile" {
            BrowserAgentProfilePicker(spec: spec, settings: settings)
        } else {
            plainControl
        }
    }

    @ViewBuilder private var plainControl: some View {
        switch spec.kind {
        case .toggle:
            if spec.defaultValue == nil {
                Picker("", selection: optionalString) {
                    Text(unsetLabel).tag(String?.none)
                    Text("On").tag(String?.some("true"))
                    Text("Off").tag(String?.some("false"))
                }
                .labelsHidden()
                .fixedSize()
            } else {
                Toggle("", isOn: Binding(get: { settings.bool(spec.key) }, set: { settings.set(spec.key, .bool($0), by: .settingsPage) }))
                    .toggleStyle(.switch)
                    .labelsHidden()
            }
        case .choice(let options):
            Picker("", selection: optionalString) {
                if spec.defaultValue == nil { Text(unsetLabel).tag(String?.none) }
                ForEach(options, id: \.value) { Text($0.label).tag(String?.some($0.value)) }
            }
            .labelsHidden()
            .fixedSize()
        case .dynamicChoice(.monospacedFonts):
            // Typed by name as well as picked (SET-U10).
            SettingFontField(
                spec: spec, settings: settings, theme: theme, families: model.monospacedFamilies,
                placeholder: spec.defaultValue == nil ? unsetLabel : "The system's monospaced font")
        case .dynamicChoice(let source):
            Picker("", selection: optionalString) {
                Text(unsetLabel).tag(String?.none)
                Divider()
                ForEach(model.options(for: source), id: \.self) { Text($0).tag(String?.some($0)) }
            }
            .labelsHidden()
            .frame(maxWidth: 260)
        case .integer(let range, let step, let unit):
            // Unset: what Ghostty uses, when it can be read (padding can't).
            let known = settings.number(spec.key) ?? spec.ghostty.flatMap(ghosttyNumber) ?? spec.defaultValue?.number
            let current = known ?? Double(range.lowerBound)
            // A value typed, checked against the range (SET-U10).
            HStack(spacing: 8) {
                SettingIntegerField(value: known.map { Int($0) }, range: range, theme: theme) { settings.set(spec.key, .int($0), by: .settingsPage) }
                Stepper(value: Binding(get: { Int(current) }, set: { settings.set(spec.key, .int($0), by: .settingsPage) }), in: range, step: step) {
                    Group {
                        if let known {
                            Text(verbatim: settings.isSet(spec.key) || spec.defaultValue != nil ? "\(Int(known)) \(unit)" : "\(Int(known)) \(unit) (Ghostty)")
                        } else {
                            Text(unsetLabel)
                        }
                    }
                    .monospacedDigit()
                    .foregroundStyle(theme.text)
                }
                .fixedSize()
            }
        case .number(let range, let step):
            SettingSlider(value: settings.number(spec.key) ?? range.lowerBound, range: range, step: step, theme: theme) {
                settings.set(spec.key, .double($0), by: .settingsPage)
            }
        case .text(let placeholder, let monospaced):
            SettingTextField(text: settings.string(spec.key), placeholder: placeholder, monospaced: monospaced) { settings.set(spec.key, .string($0), by: .settingsPage) }
                .frame(width: 260)
        case .lines(let placeholder):
            SettingLines(spec: spec, settings: settings, theme: theme, placeholder: placeholder)
        case .color:
            SettingColorWell(spec: spec, settings: settings, theme: theme, unset: "From the theme")
        case .shortcut:
            SettingShortcutField(spec: spec, settings: settings, theme: theme)
        case .file(let types):
            SettingFilePicker(spec: spec, settings: settings, theme: theme, types: types)
        case .order, .list, .entries, .records:
            EmptyView()  // `body` lays these out under the row (a record list is only ever an entry's field)
        }
    }

    /// A string setting's value, nil when unset (Ghostty decides).
    private var optionalString: Binding<String?> {
        Binding(
            get: {
                guard let value = settings.isSet(spec.key) ? settings.value(spec.key) : spec.defaultValue else { return nil }
                if case .bool(let flag) = value { return flag ? "true" : "false" }
                return value.string
            },
            set: { new in
                // A theme's row through the gallery's pick, so Back follows (SET-U6).
                guard let new else { return model.setSetting(spec.key, nil, settings: settings) }
                if case .toggle = spec.kind {
                    model.setSetting(spec.key, .bool(new == "true"), settings: settings)
                } else {
                    model.setSetting(spec.key, .string(new), settings: settings)
                }
            })
    }

    private func ghosttyNumber(_ option: String) -> Double? {
        switch option {
        case "font-size": GhosttyRuntime.shared.configNumber("font-size")
        case "scrollback-limit": GhosttyRuntime.shared.configNumber("scrollback-limit").map { ($0 / 1_000_000).rounded() }
        default: nil
        }
    }
}

/// A `list` setting: its items, each with a way out, and a field to add one.
private struct SettingListEditor: View {
    let spec: SettingSpec
    let placeholder: String
    @ObservedObject var settings: Settings
    @ObservedObject var theme: ChromeTheme
    @State private var draft = ""

    private var items: [String] { settings.value(spec.key)?.list ?? [] }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            ForEach(Array(items.enumerated()), id: \.offset) { index, item in
                HStack(spacing: 8) {
                    Text(verbatim: item).font(.system(.body, design: .monospaced)).foregroundStyle(theme.text)
                        .lineLimit(1).truncationMode(.middle)
                    Spacer(minLength: 8)
                    Button {
                        var list = items
                        list.remove(at: index)
                        settings.set(spec.key, .list(list), by: .settingsPage)
                    } label: {
                        Image(systemName: "minus.circle")
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(theme.dimText)
                    .help("Remove")
                }
            }
            HStack(spacing: 8) {
                TextField("", text: $draft, prompt: Text(placeholder))
                    .textFieldStyle(.roundedBorder)
                    .font(.system(.body, design: .monospaced))
                    .onSubmit(add)
                Button("Add", action: add).disabled(draft.trimmingCharacters(in: .whitespaces).isEmpty)
            }
        }
        .frame(width: 420, alignment: .leading)
    }

    private func add() {
        let item = draft.trimmingCharacters(in: .whitespaces)
        draft = ""
        guard !item.isEmpty, !items.contains(item) else { return }
        settings.set(spec.key, .list(items + [item]), by: .settingsPage)
    }
}

/// An `entries` setting: each entry's name and what it sets. They are
/// edited in settings.json — or where the entry's own thing is shown (a
/// context's card).
private struct SettingEntriesSummary: View {
    let spec: SettingSpec
    let entries: SettingEntries
    /// Only called (`SettingRow.model`).
    let model: SettingsPageModel
    @ObservedObject var settings: Settings
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        let set = settings.value(spec.key)?.entries ?? [:]
        VStack(alignment: .leading, spacing: 6) {
            if set.isEmpty {
                Text(verbatim: "No \(entries.noun) has settings of its own.").font(.callout).foregroundStyle(theme.dimText)
            }
            ForEach(set.keys.sorted(), id: \.self) { name in
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: name).font(.system(.body, design: .monospaced)).foregroundStyle(theme.text)
                        .lineLimit(1).truncationMode(.middle)
                    Text(verbatim: summary(set[name] ?? [:])).font(.caption).foregroundStyle(theme.dimText)
                }
            }
            Button("Edit in settings.json") { model.editInJSON(spec.key, settings: settings) }
        }
        .frame(width: 420, alignment: .leading)
    }

    private func summary(_ fields: [String: SettingValue]) -> String {
        guard !fields.isEmpty else { return "nothing set" }
        return fields.keys.sorted().map { "\($0): \(fields[$0]!.json)" }.joined(separator: " · ")
    }
}

/// A text setting, saved when editing ends (Return, or leaving the field)
/// — not at each keystroke, which would rewrite the file each time.
/// A colour setting: a well, and what it is when unset.
/// A key setting (`SettingKind.shortcut`): the key as menus show it, and
/// the recorder Keyboard Shortcuts uses once clicked. A key with no ⌘, ⌃
/// or ⌥ isn't taken: it would type nothing anywhere else.
private struct SettingShortcutField: View {
    let spec: SettingSpec
    @ObservedObject var settings: Settings
    @ObservedObject var theme: ChromeTheme
    @State private var recording = false

    var body: some View {
        if recording {
            KeyRecorder(
                onKey: { combo in
                    guard combo.command || combo.control || combo.option, combo.virtualKeyCode != nil, !ClipboardOptions.refusesHotKey(combo) else { return NSSound.beep() }
                    recording = false
                    settings.set(spec.key, .string(combo.text), by: .settingsPage)
                },
                onClear: {
                    recording = false
                    settings.set(spec.key, nil, by: .settingsPage)
                }, onCancel: { recording = false }
            )
            .frame(width: 150, height: 24)
        } else {
            Button {
                recording = true
            } label: {
                Text(verbatim: KeyCombo(settings.string(spec.key))?.display ?? "—")
                    .font(.system(.body, design: .rounded).weight(.medium))
                    .foregroundStyle(theme.text)
                    .padding(.horizontal, 9)
                    .frame(minWidth: 70, minHeight: 24)
                    .background(RoundedRectangle(cornerRadius: 6).fill(theme.selected))
                    .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(theme.dimText.opacity(0.3)))
            }
            .buttonStyle(.plain)
            .help("Click, then press the new keys")
            .accessibilityIdentifier("settings.shortcutField.\(spec.key)")
        }
    }
}

/// Settings ▸ Clipboard's state: whether its key is taken — and that it
/// isn't, said for as long as another app holds it —, whether Return can
/// paste into another app, and what is kept.
private struct ClipboardSettingsStatus: View {
    @ObservedObject var history: ClipboardHistory
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Now").font(.system(size: ChromeMetrics.text(13), weight: .semibold)).foregroundStyle(theme.dimText)
            hotKey
            accessibility
            kept
        }
        .padding(.vertical, 10)
        .onAppear {
            history.refreshCount()
            history.refreshAccessibility()
            history.retryHotKey()
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("settings.clipboard.status")
    }

    @ViewBuilder private var hotKey: some View {
        let display = history.options.hotKey?.display ?? "—"
        switch history.hotKeyState {
        case .off:
            line("keyboard", "Off: no key is taken, nothing is watched.", warn: false, id: "off")
        case .registered:
            line("keyboard", "\(display) opens the history over any app.", warn: false, id: "registered")
        case .taken:
            HStack(spacing: 10) {
                line(
                    "exclamationmark.triangle.fill",
                    "\(display) is taken by another app, so it does nothing — Raycast, Alfred and Signalbox use it by default. Pick another key above, or free it in that app.",
                    warn: true, id: "taken")
                Spacer()
                Button("Try Again") { history.retryHotKey() }
                    .help("Ask for the key again, once the other app has let it go")
                    .accessibilityIdentifier("settings.clipboard.tryAgain")
            }
        case .unusable:
            line("exclamationmark.triangle.fill", "That key can't be taken in every app. Pick another above.", warn: true, id: "unusable")
        }
    }

    private var accessibility: some View {
        HStack(spacing: 10) {
            if history.accessibility.isTrusted() {
                line("checkmark.circle", "Accessibility allowed: Return pastes into the app you were in.", warn: false, id: "accessibility")
            } else {
                line(
                    "hand.raised", "Without Accessibility, Return copies and you paste. In Overterm's own terminal it pastes either way.", warn: false,
                    id: "accessibility")
                Spacer()
                Button("Enable…") { history.requestAccessibility() }
                    .help("Asks macOS, then opens Privacy & Security ▸ Accessibility")
            }
        }
    }

    private var kept: some View {
        HStack(spacing: 10) {
            line("tray.full", history.storedCount == 1 ? "1 item kept." : "\(history.storedCount) items kept.", warn: false, id: "kept")
            Spacer()
            Button("Open Clipboard History") { history.panel()?.show() }
                .disabled(!history.active)
            Button("Clear History…") { history.clearUnpinned() }
                .disabled(!history.active || history.storedCount == 0)
            Button("Delete History…") {
                history.ask(
                    WriteConfirmation(
                        title: "Delete the clipboard history?", detail: "Every item kept — pinned ones too — and the file that holds them.",
                        button: "Delete History", destroys: true), { history.deleteHistory() })
            }
            .disabled(!history.historyExists)
        }
    }

    private func line(_ symbol: String, _ text: String, warn: Bool, id: String) -> some View {
        Label {
            Text(verbatim: text).fixedSize(horizontal: false, vertical: true)
        } icon: {
            Image(systemName: symbol)
        }
        .font(.callout)
        .foregroundStyle(warn ? Color.orange : theme.text)
        .accessibilityIdentifier("settings.clipboard.\(id)")
    }
}

private struct SettingColorWell: View {
    let spec: SettingSpec
    @ObservedObject var settings: Settings
    @ObservedObject var theme: ChromeTheme
    let unset: String

    private var color: Binding<Color> {
        Binding(
            get: {
                let parsed = SettingsColor.parse(settings.string(spec.key)) ?? SettingsColor.parse(spec.defaultValue?.string ?? "")
                return parsed.map { Color(red: $0.red, green: $0.green, blue: $0.blue) } ?? theme.text
            },
            set: { new in
                guard let rgb = NSColor(new).usingColorSpace(.sRGB) else { return }
                settings.set(
                    spec.key, .string(SettingsColor.format(red: rgb.redComponent, green: rgb.greenComponent, blue: rgb.blueComponent)), by: .settingsPage)
            })
    }

    var body: some View {
        HStack(spacing: 8) {
            ColorPicker("", selection: color, supportsOpacity: false).labelsHidden()
            Text(verbatim: settings.isSet(spec.key) ? settings.string(spec.key) : unset)
                .font(.system(size: ChromeMetrics.text(12), design: settings.isSet(spec.key) ? .monospaced : .default))
                .foregroundStyle(theme.dimText)
        }
    }
}

/// A list setting, a line an item: written when the field is left.
private struct SettingLines: View {
    let spec: SettingSpec
    @ObservedObject var settings: Settings
    @ObservedObject var theme: ChromeTheme
    let placeholder: String
    @State private var draft = ""
    @FocusState private var focused: Bool

    private var current: String { (settings.value(spec.key)?.list ?? []).joined(separator: "\n") }

    var body: some View {
        TextEditor(text: $draft)
            .font(.system(size: ChromeMetrics.text(12), design: .monospaced))
            .focused($focused)
            .frame(width: 320, height: 72)
            .overlay(alignment: .topLeading) {
                if draft.isEmpty {
                    Text(verbatim: placeholder).font(.system(size: ChromeMetrics.text(12), design: .monospaced))
                        .foregroundStyle(theme.text3).padding(.leading, 5).allowsHitTesting(false)
                }
            }
            .overlay(RoundedRectangle(cornerRadius: 5).strokeBorder(theme.border))
            .onAppear { draft = current }
            .onChange(of: current) { if !focused { draft = $1 } }
            .onChange(of: focused) { _, focused in
                guard !focused, draft != current else { return }
                let lines = draft.split(separator: "\n").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
                settings.set(spec.key, lines.isEmpty ? nil : .list(lines), by: .settingsPage)
            }
    }
}

/// A file setting: its name, and Choose… for another.
private struct SettingFilePicker: View {
    let spec: SettingSpec
    @ObservedObject var settings: Settings
    @ObservedObject var theme: ChromeTheme
    let types: [String]

    var body: some View {
        HStack(spacing: 8) {
            Text(verbatim: settings.isSet(spec.key) ? (settings.string(spec.key) as NSString).lastPathComponent : "None")
                .font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.dimText).lineLimit(1).truncationMode(.middle)
                .frame(maxWidth: 180, alignment: .trailing)
                .help(settings.string(spec.key))
            Button("Choose…") {
                let panel = NSOpenPanel()
                panel.allowedContentTypes = types.compactMap { UTType(filenameExtension: $0) }
                panel.canChooseDirectories = false
                panel.allowsMultipleSelection = false
                guard panel.runModal() == .OK, let url = panel.url else { return }
                settings.set(spec.key, .string(url.path), by: .settingsPage)
            }
        }
    }
}

private struct SettingTextField: View {
    let text: String
    let placeholder: String
    let monospaced: Bool
    let onCommit: (String) -> Void
    @State private var draft = ""
    @FocusState private var focused: Bool

    var body: some View {
        TextField("", text: $draft, prompt: Text(placeholder))
            .textFieldStyle(.roundedBorder)
            .font(monospaced ? .system(.body, design: .monospaced) : .body)
            .focused($focused)
            .onAppear { draft = text }
            .onChange(of: text) { draft = $1 }
            .onSubmit { onCommit(draft) }
            .onChange(of: focused) { if !$1, draft != text { onCommit(draft) } }
    }
}

/// An integer setting's value typed (SET-U10): saved on Return or when the
/// field is left, only inside the schema's range — else said, not saved.
private struct SettingIntegerField: View {
    let value: Int?
    let range: ClosedRange<Int>
    @ObservedObject var theme: ChromeTheme
    let onCommit: (Int) -> Void
    @State private var draft = ""
    @State private var problem: String?
    @FocusState private var focused: Bool

    var body: some View {
        TextField("", text: $draft)
            .textFieldStyle(.roundedBorder)
            .multilineTextAlignment(.trailing)
            .monospacedDigit()
            .frame(width: 64)
            .focused($focused)
            .overlay(RoundedRectangle(cornerRadius: 5).strokeBorder(problem == nil ? Color.clear : Color.red))
            .help(problem ?? "From \(range.lowerBound) to \(range.upperBound)")
            .onAppear { draft = value.map(String.init) ?? "" }
            .onChange(of: value) { _, value in
                draft = value.map(String.init) ?? ""
                problem = nil
            }
            .onSubmit(commit)
            .onChange(of: focused) { if !$1 { commit() } }
    }

    private func commit() {
        guard draft != (value.map(String.init) ?? "") else { return problem = nil }
        switch SettingsPageModel.integer(draft, in: range) {
        case .success(let number):
            problem = nil
            onCommit(number)
        case .failure(let refused):
            problem = refused.message
        }
    }
}

/// A number's slider, saved when it is let go (SET-U10): dragging writes
/// settings.json once, not at every step.
private struct SettingSlider: View {
    let value: Double
    let range: ClosedRange<Double>
    let step: Double
    @ObservedObject var theme: ChromeTheme
    let onCommit: (Double) -> Void
    @State private var edit = SliderEdit()

    var body: some View {
        HStack {
            Slider(
                value: Binding(
                    get: { edit.held ?? value },
                    set: { if let moved = edit.moved(to: ($0 / step).rounded() * step, saved: value) { onCommit(moved) } }), in: range,
                onEditingChanged: { editing in
                    if let released = edit.editingChanged(editing, saved: value) { onCommit(released) }
                }
            )
            .frame(width: 180)
            Text(verbatim: String(format: "%.2f", edit.held ?? value)).monospacedDigit().foregroundStyle(theme.dimText)
        }
    }
}

/// A slider's value as it moves (SET-U10): held while it is dragged and
/// written on release; moved with no drag going — arrow keys, VoiceOver's
/// increment — written at once, since no release will come. Pure.
package struct SliderEdit: Equatable {
    package private(set) var editing = false
    /// The value dragged to, not written yet.
    package private(set) var held: Double?

    package init() {}

    /// The slider moved to `value`: what to write now, if anything.
    package mutating func moved(to value: Double, saved: Double) -> Double? {
        if editing {
            held = value
            return nil
        }
        held = nil
        return value != saved ? value : nil
    }

    /// A drag began or ended: on release, the value it ended at, if it changed.
    package mutating func editingChanged(_ editing: Bool, saved: Double) -> Double? {
        self.editing = editing
        guard !editing, let held else { return nil }
        self.held = nil
        return held != saved ? held : nil
    }
}

/// A font family: typed by name or picked from the fixed-pitch ones
/// (SET-U10). A name typed is checked against the fonts installed — any
/// family, not only those listed — and one that isn't is said, not saved.
private struct SettingFontField: View {
    let spec: SettingSpec
    @ObservedObject var settings: Settings
    @ObservedObject var theme: ChromeTheme
    let families: [String]
    let placeholder: String
    @State private var draft = ""
    @State private var problem: String?
    @FocusState private var focused: Bool

    private var current: String { settings.isSet(spec.key) ? settings.string(spec.key) : "" }

    var body: some View {
        VStack(alignment: .trailing, spacing: 3) {
            HStack(spacing: 4) {
                TextField("", text: $draft, prompt: Text(placeholder))
                    .textFieldStyle(.roundedBorder)
                    .focused($focused)
                    .onAppear { draft = current }
                    .onChange(of: current) { _, current in
                        draft = current
                        problem = nil
                    }
                    .onSubmit { commit(draft) }
                    .onChange(of: focused) { if !$1 { commit(draft) } }
                Menu {
                    Button(placeholder) { commit("") }
                    Divider()
                    ForEach(families, id: \.self) { family in Button(family) { commit(family) } }
                } label: {
                    Image(systemName: "chevron.up.chevron.down")
                }
                .menuStyle(.button)
                .buttonStyle(.borderless)
                .menuIndicator(.hidden)
                .fixedSize()
                .help("Pick a fixed-pitch font")
            }
            if let problem {
                Text(verbatim: problem).font(.caption).foregroundStyle(.orange).fixedSize(horizontal: false, vertical: true)
            }
        }
        .frame(width: 260)
    }

    private func commit(_ name: String) {
        let name = name.trimmingCharacters(in: .whitespaces)
        draft = name
        guard name != current else { return problem = nil }
        if name.isEmpty {
            problem = nil
            settings.set(spec.key, nil, by: .settingsPage)
            return
        }
        switch SettingsPageModel.fontFamily(name, installed: NSFontManager.shared.availableFontFamilies) {
        case .success(let family):
            problem = nil
            draft = family
            settings.set(spec.key, .string(family), by: .settingsPage)
        case .failure(let refused):
            problem = refused.message
        }
    }
}

/// Where Appearance and Terminal's values go, and what Ghostty says about them.
private struct GhosttyNote: View {
    @ObservedObject var model: SettingsPageModel
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(
                "These are Ghostty settings. Left \"From your Ghostty config\", ~/.config/ghostty/config decides; set here, they override it for every terminal at once."
            )
            .font(.caption).foregroundStyle(theme.dimText).fixedSize(horizontal: false, vertical: true)
            ForEach(GhosttyRuntime.shared.configDiagnostics, id: \.self) {
                Label($0, systemImage: "exclamationmark.triangle").font(.caption).foregroundStyle(.orange)
            }
            Button("Open Your Ghostty Config") { model.openGhosttyConfig() }
                .help("In Overterm's editor")
            // Not there: said, and made only when asked (SET-U13).
            if model.ghosttyConfigMissing {
                HStack(spacing: 8) {
                    Text(verbatim: "\((model.ghosttyConfig.path as NSString).abbreviatingWithTildeInPath) doesn't exist yet.")
                        .font(.caption).foregroundStyle(theme.dimText)
                    Button("Create") { model.createGhosttyConfig() }
                        .accessibilityIdentifier("settings.ghosttyConfig.create")
                    Button("Cancel") { model.ghosttyConfigMissing = false }
                }
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier("settings.ghosttyConfig.missing")
            }
        }
    }
}

// MARK: JSON

/// A section's file as text: typed into, checked as it is typed, saved
/// with ⌘S or Save. Saved with problems, the good parts apply and the rest
/// is listed — as VS Code does.
private struct SettingsJSONView: View {
    @ObservedObject var model: SettingsPageModel
    @ObservedObject var settings: Settings
    @ObservedObject var keybindings: Keybindings
    @ObservedObject var theme: ChromeTheme

    private var isKeybindings: Bool { model.section == .shortcuts }
    private var saved: String { isKeybindings ? keybindings.fileText : settings.fileText }
    private var url: URL { isKeybindings ? keybindings.url : settings.url }

    /// What the view says of completion, with Show Completions' key as it
    /// is bound now (DISC-U4) — none said while it has no key.
    private var completionNote: String {
        let lists = KeyHints.key("editor.complete", keys: keybindings).map { " (\($0) lists them)" } ?? ""
        return isKeybindings
            ? "Command ids complete as you type in \"command\"\(lists); they are in the UI view too, under each name. Comments (//) are fine."
            : "Only what differs from the defaults is here. Keys and their choices complete as you type\(lists). Comments (//) are fine."
    }

    /// A parse error in the text as typed, before it is saved.
    private var typingError: String? {
        guard let draft = model.draft else { return nil }
        do {
            if isKeybindings { _ = try SettingsJSON.array(from: draft) } else { _ = try SettingsJSON.object(from: draft) }
            return nil
        } catch {
            return error.message
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 10) {
                Text(verbatim: url.path).font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.dimText).lineLimit(1)
                    .truncationMode(.head)
                Spacer()
                Button("Reveal in Finder") { NSWorkspace.shared.activateFileViewerSelecting([url]) }
                Button("Revert") { model.reload(saved: saved) }.disabled(model.draft == saved)
                Button("Save") { model.saveDraft(settings: settings, keybindings: keybindings) }.keyboardShortcut("s")
                    .disabled(model.draft == saved || model.draftConflict)
            }
            if model.draftConflict {
                HStack(spacing: 10) {
                    Label("\(url.lastPathComponent) changed since you began typing." as String, systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.orange)
                    Spacer()
                    Button("Reload") { model.reload(saved: saved) }
                        .help("The file as it is now; what you typed goes")
                    Button("Keep Mine") { model.keepMine(saved: saved) }
                        .help("What you typed stays; Save writes it over the change")
                }
                .font(.caption)
                .accessibilityIdentifier("settings.json.changed")
            }
            Group {
                // The app's editor: JSON's colours, line numbers, the schema's
                // keys completed (SET-U11). A page no window made one for
                // keeps the plain view.
                if model.draft != nil, let editor = model.jsonEditor {
                    SettingsEmbeddedEditor(editor: editor, buffer: model.jsonBuffer)
                        .clipShape(RoundedRectangle(cornerRadius: 8))
                        .accessibilityIdentifier("settings.json.editor")
                } else {
                    JSONTextView(text: Binding(get: { model.draft ?? saved }, set: { model.draft = $0 }), theme: theme)
                        .background(RoundedRectangle(cornerRadius: 8).fill(theme.selected.opacity(0.35)))
                }
            }
            .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(theme.dimText.opacity(0.2)))
            Group {
                if let typingError {
                    Label(typingError, systemImage: "xmark.octagon").foregroundStyle(.red)
                } else {
                    ForEach(isKeybindings ? keybindings.problems + keybindings.sequenceProblems : settings.problems, id: \.self) {
                        Label($0, systemImage: "exclamationmark.triangle").foregroundStyle(.orange)
                    }
                }
                Text(verbatim: completionNote)
                    .foregroundStyle(theme.dimText)
            }
            .font(.caption)
        }
        .padding(.horizontal, 32)
        .padding(.bottom, 24)
        .onAppear { model.follow(saved: saved) }
        // The file changed — the UI view, another editor, an agent: an
        // untouched draft follows it, an edited one asks (SET-U1).
        .onChange(of: saved) { model.follow(saved: $1) }
        // Another section's file, while this view stays: load that one.
        .onChange(of: model.section) { _, section in
            model.sectionShown(saved: section == .shortcuts ? keybindings.fileText : settings.fileText)
        }
    }
}

/// A plain monospaced text view (SwiftUI's TextEditor substitutes quotes
/// and dashes as you type — wrong for JSON).
private struct JSONTextView: NSViewRepresentable {
    @Binding var text: String
    @ObservedObject var theme: ChromeTheme

    func makeNSView(context: Context) -> NSScrollView {
        let scroll = NSTextView.scrollableTextView()
        scroll.drawsBackground = false
        guard let textView = scroll.documentView as? NSTextView else { return scroll }
        textView.delegate = context.coordinator
        textView.font = .monospacedSystemFont(ofSize: 13, weight: .regular)
        textView.textColor = theme.textNS
        textView.insertionPointColor = theme.textNS
        textView.drawsBackground = false
        textView.isRichText = false
        textView.allowsUndo = true
        textView.textContainerInset = NSSize(width: 8, height: 10)
        for off in [
            \NSTextView.isAutomaticQuoteSubstitutionEnabled, \.isAutomaticDashSubstitutionEnabled, \.isAutomaticTextReplacementEnabled,
            \.isAutomaticSpellingCorrectionEnabled, \.isContinuousSpellCheckingEnabled,
        ] as [ReferenceWritableKeyPath<NSTextView, Bool>] { textView[keyPath: off] = false }
        textView.string = text
        return scroll
    }

    func updateNSView(_ scroll: NSScrollView, context: Context) {
        guard let textView = scroll.documentView as? NSTextView, textView.string != text else { return }
        textView.string = text
    }

    func makeCoordinator() -> Coordinator { Coordinator(text: $text) }

    final class Coordinator: NSObject, NSTextViewDelegate {
        let text: Binding<String>
        init(text: Binding<String>) { self.text = text }

        func textDidChange(_ notification: Notification) {
            guard let textView = notification.object as? NSTextView else { return }
            text.wrappedValue = textView.string
        }
    }
}

// MARK: Keyboard shortcuts

private struct ShortcutsSettings: View {
    @ObservedObject var model: SettingsPageModel
    @ObservedObject var keybindings: Keybindings
    @ObservedObject var theme: ChromeTheme
    @State private var recording: String?

    var body: some View {
        // Every row: the page's own, never the search's (`SettingsResultsList`).
        let rows = model.unfiltered
        let searching = rows.searching
        // Searching, a header shows only over rows of its own.
        if !searching || !rows.commands.isEmpty {
            HStack {
                Text("Click a shortcut, then press the keys. Esc cancels; ⌫ removes it.")
                    .font(.caption).foregroundStyle(theme.dimText)
                Spacer()
                Button("Reset All") { keybindings.resetAll() }.disabled(keybindings.entries.isEmpty)
            }
        }
        ForEach(rows.commandGroups) { group in
            let commands = group.commands
            if !commands.isEmpty {
                VStack(alignment: .leading, spacing: 0) {
                    Text(group.title).font(.system(size: ChromeMetrics.text(13), weight: .semibold)).foregroundStyle(theme.dimText).padding(.bottom, 6)
                    ForEach(commands) { command in
                        ShortcutRow(
                            command: command, model: model, clash: model.shortcutClash?.command == command.id ? model.shortcutClash : nil, keybindings: keybindings,
                            theme: theme, recording: $recording)
                        Rectangle().fill(theme.dimText.opacity(0.12)).frame(height: 1)
                    }
                }
            }
        }
        if !rows.mouse.isEmpty {
            VStack(alignment: .leading, spacing: 0) {
                Text("Mouse and dropping").font(.system(size: ChromeMetrics.text(13), weight: .semibold)).foregroundStyle(theme.dimText).padding(.bottom, 6)
                ForEach(rows.mouse) { shortcut in
                    HStack {
                        Text(verbatim: shortcut.title).foregroundStyle(theme.text)
                        Spacer()
                        Text(verbatim: shortcut.keys).foregroundStyle(theme.dimText)
                    }
                    .padding(.vertical, 8)
                    Rectangle().fill(theme.dimText.opacity(0.12)).frame(height: 1)
                }
            }
        }
        // The pages' own keys (SET-G4): listed, not changed here — each
        // page answers them while its list has the keyboard.
        let pages = rows.pageKeys
        if !pages.isEmpty {
            Text(verbatim: "The pages' own keys, answered while a page's list has the keyboard. They can't be changed here; ? on a page lists them too.")
                .font(.caption).foregroundStyle(theme.dimText)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityIdentifier("settings.pageKeys.note")
        }
        ForEach(pages) { group in
            VStack(alignment: .leading, spacing: 0) {
                Text(verbatim: group.heading).font(.system(size: ChromeMetrics.text(13), weight: .semibold)).foregroundStyle(theme.dimText).padding(.bottom, 6)
                ForEach(group.rows) { shortcut in
                    HStack {
                        Text(verbatim: shortcut.title).foregroundStyle(theme.text)
                        Spacer()
                        Text(verbatim: shortcut.keys).font(.system(size: ChromeMetrics.text(12), design: .monospaced)).foregroundStyle(theme.dimText)
                    }
                    .padding(.vertical, 8)
                    Rectangle().fill(theme.dimText.opacity(0.12)).frame(height: 1)
                }
            }
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("settings.pageKeys.\(group.heading)")
        }
    }
}

private struct ShortcutRow: View {
    let command: KeyCommand
    /// Only called; what the row shows of it is `clash` (`SettingRow.model`).
    let model: SettingsPageModel
    /// The page's clash when it is this command's.
    let clash: SettingsPageModel.ShortcutClash?
    @ObservedObject var keybindings: Keybindings
    @ObservedObject var theme: ChromeTheme
    @Binding var recording: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            row
            if let clash { question(clash) }
        }
        .padding(.vertical, 7)
    }

    /// A key another command has, recorded: asked here before anything is
    /// written (SET-U8).
    private func question(_ clash: SettingsPageModel.ShortcutClash) -> some View {
        HStack(spacing: 8) {
            Label(
                SettingsPageModel.clashText(key: clash.key.display, holders: clash.holders.map { KeyCommands.byID[$0]?.title ?? $0 }),
                systemImage: "exclamationmark.triangle.fill"
            )
            .foregroundStyle(.orange)
            Spacer()
            Button("Reassign") { model.answerClash(.reassign, keybindings: keybindings) }
                .help("This command takes the key; the other loses it")
            Button("Keep Both") { model.answerClash(.keepBoth, keybindings: keybindings) }
                .help("Both on the key: the first one in the menus wins")
            Button("Cancel") { model.answerClash(.cancel, keybindings: keybindings) }
                .keyboardShortcut(.cancelAction)
        }
        .font(.callout)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("settings.shortcut.clash.\(command.id)")
    }

    private var row: some View {
        let key = keybindings.key(for: command)
        let clashes = keybindings.conflicts(for: command)
        return HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                Text(command.title).foregroundStyle(theme.text)
                Text(verbatim: command.id).font(.system(size: ChromeMetrics.text(10), design: .monospaced)).foregroundStyle(theme.dimText.opacity(0.7))
                let steps = keybindings.sequences.filter { $0.command == command.id }
                if !steps.isEmpty {
                    Text(verbatim: "Also " + steps.map(\.sequence.display).joined(separator: ", ")).font(.caption).foregroundStyle(theme.dimText)
                        .accessibilityIdentifier("settings.shortcut.sequence.\(command.id)")
                }
                // The clash said in the row, not only in a tooltip (SET-U8).
                if !clashes.isEmpty {
                    Label(
                        "Also " + clashes.map(\.title).joined(separator: ", ") + " — the first one in the menus wins",
                        systemImage: "exclamationmark.triangle.fill"
                    )
                    .font(.caption)
                    .foregroundStyle(.orange)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("settings.shortcut.conflict.\(command.id)")
                }
            }
            Spacer()
            if recording == command.id {
                KeyRecorder(
                    onKey: { combo in
                        recording = nil
                        model.record(command, combo, keybindings: keybindings)
                    },
                    onClear: {
                        recording = nil
                        model.shortcutClash = nil
                        keybindings.set(command, to: nil)
                    }, onCancel: { recording = nil }
                )
                .frame(width: 150, height: 24)
            } else {
                Button {
                    recording = command.id
                } label: {
                    Text(verbatim: key?.display ?? "—")
                        .font(.system(.body, design: .rounded).weight(.medium))
                        .foregroundStyle(key == nil ? theme.dimText : theme.text)
                        .padding(.horizontal, 9)
                        .frame(minWidth: 70, minHeight: 24)
                        .background(RoundedRectangle(cornerRadius: 6).fill(theme.selected))
                        .overlay(
                            RoundedRectangle(cornerRadius: 6)
                                .strokeBorder(keybindings.isChanged(command) ? theme.accent.opacity(0.7) : theme.dimText.opacity(0.3)))
                }
                .buttonStyle(.plain)
                .help("Click, then press the new keys")
            }
            Button {
                keybindings.reset(command)
            } label: {
                Image(systemName: "arrow.uturn.backward").font(.system(size: ChromeMetrics.text(11)))
            }
            .buttonStyle(.plain)
            .foregroundStyle(theme.dimText)
            .help(keybindings.defaultKey(command).map { "Back to \($0.display)" } ?? "Back to none")
            .opacity(keybindings.isChanged(command) ? 1 : 0)
            .disabled(!keybindings.isChanged(command))
        }
    }
}

/// Takes the next key pressed — before any menu or terminal sees it.
private struct KeyRecorder: NSViewRepresentable {
    let onKey: (KeyCombo) -> Void
    let onClear: () -> Void
    let onCancel: () -> Void

    func makeNSView(context: Context) -> KeyRecorderView {
        let view = KeyRecorderView()
        view.onKey = onKey
        view.onClear = onClear
        view.onCancel = onCancel
        DispatchQueue.main.async { view.window?.makeFirstResponder(view) }
        return view
    }

    func updateNSView(_ view: KeyRecorderView, context: Context) {
        view.onKey = onKey
        view.onClear = onClear
        view.onCancel = onCancel
    }
}

package final class KeyRecorderView: NSView {
    package var onKey: (KeyCombo) -> Void = { _ in }
    package var onClear: () -> Void = {}
    package var onCancel: () -> Void = {}

    package override var acceptsFirstResponder: Bool { true }

    package override func draw(_ dirtyRect: NSRect) {
        NSColor.controlAccentColor.withAlphaComponent(0.25).setFill()
        NSBezierPath(roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5), xRadius: 6, yRadius: 6).fill()
        let text = "Press the keys…" as NSString
        let attributes: [NSAttributedString.Key: Any] = [.font: NSFont.systemFont(ofSize: 12), .foregroundColor: NSColor.labelColor]
        let size = text.size(withAttributes: attributes)
        text.draw(at: NSPoint(x: (bounds.width - size.width) / 2, y: (bounds.height - size.height) / 2), withAttributes: attributes)
    }

    /// ⌘ keys come here first; the menus never see them while recording.
    package override func performKeyEquivalent(with event: NSEvent) -> Bool {
        guard window?.firstResponder === self, event.type == .keyDown else { return false }
        take(event)
        return true
    }

    package override func keyDown(with event: NSEvent) { take(event) }

    package override func resignFirstResponder() -> Bool {
        DispatchQueue.main.async { [onCancel] in onCancel() }
        return true
    }

    private func take(_ event: NSEvent) {
        let plain = event.modifierFlags.intersection([.command, .control, .option, .shift]).isEmpty
        if plain && Int(event.keyCode) == 53 { return onCancel() }  // Esc
        if plain && (Int(event.keyCode) == 51 || Int(event.keyCode) == 117) { return onClear() }  // ⌫ ⌦
        if let combo = KeyCombo(event: event) { onKey(combo) } else { NSSound.beep() }
    }
}

// MARK: About

private struct AboutSettings: View {
    @ObservedObject var updates: UpdateChecker
    @ObservedObject var theme: ChromeTheme

    private var build: String { Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? "" }
    /// This version's entry, and after an update every one since the last
    /// run — the versions skipped too (onboarding 7.9).
    private var changes: [Changelog.Entry] { updates.changes }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack(spacing: 14) {
                Image(nsImage: NSApp.applicationIconImage).resizable().frame(width: 64, height: 64)
                VStack(alignment: .leading, spacing: 3) {
                    Text(verbatim: "Overterm \(updates.currentVersion)").font(.title3.weight(.semibold)).foregroundStyle(theme.text)
                    Text(verbatim: "Build \(build)").foregroundStyle(theme.dimText)
                    if let credits = AboutPanel.credits(for: .main) { Text(verbatim: credits).font(.caption).foregroundStyle(theme.dimText) }
                }
            }
            HStack(spacing: 8) {
                Button("Check for Updates") { Task { await updates.check() } }.disabled(updates.state == .checking)
                Button("View the Full Changelog") { ChangelogWindowController.shared.show() }
                Button("Acknowledgements") { AcknowledgementsWindowController.shared.show() }
            }
            status
            if !changes.isEmpty {
                VStack(alignment: .leading, spacing: 14) {
                    ForEach(changes, id: \.version) { entry in
                        VStack(alignment: .leading, spacing: 4) {
                            Text(verbatim: "What's new in \(entry.version)").font(.headline).foregroundStyle(theme.text)
                            ForEach(entry.lines, id: \.self) { line in
                                Text(verbatim: "• \(line)").foregroundStyle(theme.text).fixedSize(horizontal: false, vertical: true)
                            }
                        }
                    }
                }
                // Help ▸ What's New and the strip's chip open Settings here.
                .id(Changelog.whatsNewAnchor)
            }
        }
    }

    @ViewBuilder private var status: some View {
        switch updates.state {
        case .idle: EmptyView()
        case .checking: ProgressView().controlSize(.small)
        case .upToDate: Label("Up to date", systemImage: "checkmark.circle").foregroundStyle(theme.dimText)
        case .available(let release):
            Text(verbatim: "Overterm \(release.version) is available — you have \(updates.currentVersion).").foregroundStyle(.orange)
            HStack(spacing: 8) {
                Button("Download & Open") { Task { await updates.download(release) } }.fixedSize()
                if let url = release.url { Button("Release Page") { NSWorkspace.shared.open(url) }.fixedSize() }
            }
        case .downloading:
            HStack(spacing: 6) {
                ProgressView().controlSize(.small)
                Text("Downloading…").foregroundStyle(theme.dimText)
            }
        case .downloaded(let dmg):
            Text(verbatim: UpdateChecker.downloadedText(dmg.lastPathComponent, check: updates.downloadCheck))
                .foregroundStyle(theme.dimText).fixedSize(horizontal: false, vertical: true)
            Button("Quit When Agents Finish") { QuitWait.shared.quitWhenDone(.quit) }.fixedSize()
                .help("Waits for the agents working now; with none, asks to quit now")
        case .failed(let message):
            // gh missing or signed out is said once, beside the switch (`UpdateNotes`).
            if let said = UpdateChecker.failureSaid(message, problemNow: updates.ghProblemNow) {
                Text(verbatim: said).foregroundStyle(.red).fixedSize(horizontal: false, vertical: true)
            }
        }
    }
}

/// View ▸ Latest Changelog: the bundled CHANGELOG.md.
@MainActor
package final class ChangelogWindowController: NSWindowController {
    package static let shared = ChangelogWindowController()

    private init() {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 560, height: 640), styleMask: [.titled, .closable, .resizable], backing: .buffered,
            defer: false)
        window.title = "Overterm Changelog"
        // Over a full-screen Overterm, on the Space you are on: as a window
        // of its own it opened on another desktop, and the button seemed dead.
        window.collectionBehavior = [.fullScreenAuxiliary, .moveToActiveSpace]
        window.isReleasedWhenClosed = false
        window.contentViewController = NSHostingController(rootView: ChangelogView(text: Changelog.bundled ?? "No changelog in this build."))
        super.init(window: window)
    }

    package required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    /// The version the window is scrolled to — the strip's "What's new"
    /// chip's; nil for the whole file from the top.
    package private(set) var focus: String?

    package func show(version: String? = nil) {
        if version != focus || version != nil {
            focus = version
            window?.contentViewController = NSHostingController(
                rootView: ChangelogView(text: Changelog.bundled ?? "No changelog in this build.", focus: version))
            window?.title = version.map { "What’s New in Overterm \($0)" } ?? "Overterm Changelog"
        }
        if window?.isVisible != true { window?.center() }
        showWindow(nil)
        window?.makeKeyAndOrderFront(nil)
    }
}

private struct ChangelogView: View {
    let text: String
    /// A version whose entry is scrolled to and marked.
    var focus: String?

    var body: some View {
        ScrollViewReader { proxy in
            ScrollView {
                VStack(alignment: .leading, spacing: 6) {
                    // The file's own preamble is for committers; versions start at the first "## ".
                    let lines = text.components(separatedBy: "\n").drop { !$0.hasPrefix("## ") }
                    ForEach(Array(lines.enumerated()), id: \.offset) { _, line in
                        if line.hasPrefix("## ") {
                            let version = line.dropFirst(3).split(separator: " ").first.map(String.init)
                            Text(verbatim: String(line.dropFirst(3))).font(.headline).padding(.top, 10)
                                .foregroundStyle(version == focus && focus != nil ? Color.accentColor : Color.primary)
                                .id(version ?? line)
                        } else if line.hasPrefix("- ") {
                            Text(verbatim: "• " + line.dropFirst(2)).fixedSize(horizontal: false, vertical: true)
                        }
                    }
                }
                .padding(20)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .onAppear { if let focus { proxy.scrollTo(focus, anchor: .top) } }
        }
    }
}

private struct SettingsScrollKey: EnvironmentKey {
    static var defaultValue: ScrollViewProxy? { nil }
}

extension EnvironmentValues {
    /// The Settings page's scroll view, for a view inside it to scroll it.
    var settingsScroll: ScrollViewProxy? {
        get { self[SettingsScrollKey.self] }
        set { self[SettingsScrollKey.self] = newValue }
    }
}
