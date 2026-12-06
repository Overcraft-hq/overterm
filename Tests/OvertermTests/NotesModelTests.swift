import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermDocker
@testable import OvertermKubernetes
@testable import OvertermTerraform
@testable import OvertermShell
@testable import OvertermOvergit
@testable import OvertermAPI
@testable import OvertermNotes
@testable import OvertermSimulator
@testable import OvertermUsage
@testable import OvertermSettingsPage
@testable import OvertermAgents
@testable import OvertermActivity
@testable import OvertermE2E

/// What the Notes panel makes and shows: templates filled, today's note
/// where Obsidian's settings put it, new notes named as Obsidian names them.
@MainActor
final class NotesModelTests: XCTestCase {
    nonisolated(unsafe) private var dir: URL!

    override func setUpWithError() throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("notes-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    }

    override func tearDownWithError() throws {
        try? FileManager.default.removeItem(at: dir)
    }

    private func write(_ path: String, _ text: String = "") throws {
        let url = dir.appendingPathComponent(path)
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try text.write(to: url, atomically: true, encoding: .utf8)
    }

    private var date: Date { ISO8601DateFormatter().date(from: "2026-03-07T09:05:00Z")! }

    func testTemplatesFillTitleDateAndTime() {
        var settings = ObsidianSettings()
        settings.templateDateFormat = "DD.MM.YYYY"
        let utc = Locale(identifier: "en_US_POSIX")
        NSTimeZone.default = TimeZone(identifier: "UTC")!
        defer { NSTimeZone.default = .current }
        let text = NoteTemplate.apply(
            "# {{title}}\n{{date}} {{ time }} {{date:dddd}} {{Date:[W]WW}} {{other}}", title: "Plan", date: date, settings: settings, locale: utc)
        XCTAssertEqual(text, "# Plan\n07.03.2026 09:05 Saturday W10 {{other}}")
    }

    /// NOTE-G9: a branch note from the vault's template — the branch, repo
    /// and checkout filled in, then Templates' own; Overterm's text without one.
    func testABranchNoteStartsFromTheTemplateTheSettingNames() throws {
        var settings = ObsidianSettings()
        settings.templateDateFormat = "YYYY-MM-DD"
        let utc = Locale(identifier: "en_US_POSIX")
        NSTimeZone.default = TimeZone(identifier: "UTC")!
        defer { NSTimeZone.default = .current }
        let filled = BranchNote.text(
            repo: "overterm", branch: "fix/notes", checkout: "/tmp/wt", date: date,
            template: "# {{branch}} in {{ Repo }}\nat {{checkout}}, {{date}} — {{title}} {{other}}", settings: settings, locale: utc)
        XCTAssertEqual(filled, "# fix/notes in overterm\nat /tmp/wt, 2026-03-07 — fix/notes {{other}}")
        XCTAssertEqual(
            BranchNote.text(repo: "r", branch: "b", checkout: "/tmp/wt", date: date, template: nil, settings: settings),
            BranchNote.text(repo: "r", branch: "b", checkout: "/tmp/wt", date: date), "no template: Overterm's own")
        try write("Templates/Branch.md", "# {{branch}}")
        let vault = NotesVault(root: dir)
        XCTAssertEqual(vault.branchTemplate("Templates/Branch"), "# {{branch}}")
        XCTAssertNil(vault.branchTemplate("Templates/Missing"))
        XCTAssertNil(vault.branchTemplate(""))
        XCTAssertNil(vault.branchTemplate("../outside"), "never a file outside the vault")
    }

    /// NOTE-G9: New Note from Template — the name asked, the template filled
    /// in as Insert Template fills it; the + menu lists the templates folder
    /// from the index.
    func testANewNoteCanStartFromATemplate() async throws {
        try write(".obsidian/templates.json", #"{"folder": "Templates"}"#)
        try write("Templates/Meeting.md", "# {{title}}\n- [ ] ")
        try write("Templates/Old/Nested.md", "")
        try write("Plan.md", "")
        let model = NotesModel(vault: NotesVault(root: dir))
        await withCheckedContinuation { continuation in model.whenLoaded { continuation.resume() } }
        XCTAssertEqual(model.templateNotes.map(\.lastPathComponent), ["Meeting.md"])
        let template = try XCTUnwrap(model.templateNotes.first)
        let url = try model.newNote(named: "Standup", in: dir, template: template)
        XCTAssertEqual(try NoteFiles.read(url), "# Standup\n- [ ] ")
        XCTAssertThrowsError(
            try model.newNote(named: "Nothing", in: dir, template: dir.appendingPathComponent("Templates/Gone.md")),
            "a template that can't be read makes no note")
        XCTAssertFalse(FileManager.default.fileExists(atPath: dir.appendingPathComponent("Nothing.md").path))
    }

    /// NOTE-G8: which notes are daily notes, by the folder and format —
    /// strictly — and the one before or after a day.
    func testDailyNotesAreFoundByTheirDayAndStepped() {
        var settings = ObsidianSettings()
        settings.dailyFolder = "Daily/"
        settings.dailyFormat = "YYYY/MM-DD"
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "UTC")!
        let paths = ["Daily/2026/03-07.md", "Daily/2026/03-01.md", "Daily/2026/3-9.md", "Daily/notes.md", "Other/2026/03-04.md", "Daily/2026/03-12.md"]
        let days = DailyNotes.all(in: paths, settings: settings, calendar: calendar)
        XCTAssertEqual(days.map(\.path), ["Daily/2026/03-01.md", "Daily/2026/03-07.md", "Daily/2026/03-12.md"], "strict, in the folder, oldest first")
        let seventh = DailyNotes.day(of: "Daily/2026/03-07.md", settings: settings, calendar: calendar)
        XCTAssertEqual(seventh, date.addingTimeInterval(-(9 * 3600 + 5 * 60)))
        XCTAssertNil(DailyNotes.day(of: "daily/2026/03-07.txt", settings: settings, calendar: calendar))
        let day = seventh ?? date
        XCTAssertEqual(DailyNotes.neighbour(of: day, forward: false, in: days), "Daily/2026/03-01.md")
        XCTAssertEqual(DailyNotes.neighbour(of: day, forward: true, in: days), "Daily/2026/03-12.md")
        XCTAssertNil(DailyNotes.neighbour(of: days[0].day, forward: false, in: days), "none earlier")
        let between = day.addingTimeInterval(2 * 86400)
        XCTAssertEqual(DailyNotes.neighbour(of: between, forward: false, in: days), "Daily/2026/03-07.md", "from a day with no note: the nearest")
    }

    /// NOTE-G1: Create on a link not written yet makes it where a click on
    /// the link would — never over one there, never outside the vault.
    func testALinkedNoteNotWrittenYetIsMadeWhereAClickWouldMakeIt() throws {
        try write("Projects/Plan.md", "[[Later]]")
        let model = NotesModel(vault: NotesVault(root: dir))
        let source = dir.appendingPathComponent("Projects/Plan.md")
        let made = try model.createLinkedNote("Later", from: source)
        XCTAssertEqual(made.standardizedFileURL, model.vault.folderForNewNote(beside: source).appendingPathComponent("Later.md").standardizedFileURL)
        XCTAssertTrue(FileManager.default.fileExists(atPath: made.path))
        try "kept".write(to: made, atomically: true, encoding: .utf8)
        XCTAssertEqual(try model.createLinkedNote("Later", from: source), made, "one there is answered")
        XCTAssertEqual(try NoteFiles.read(made), "kept", "and never written over")
        let nested = try model.createLinkedNote("Area/Sub", from: source)
        XCTAssertEqual(model.vault.relativePath(of: nested), "Area/Sub.md", "a name with a folder: from the vault's top")
        XCTAssertThrowsError(try model.createLinkedNote("../Outside", from: source))
    }

    /// `.obsidian/` is read, never written: a link, New Note (from a
    /// template too), a drawing or a folder made there is refused, said.
    func testNothingIsMadeInObsidiansFolder() throws {
        try write(".obsidian/app.json", "{}")
        try write("Templates/T.md", "# {{title}}")
        let model = NotesModel(vault: NotesVault(root: dir))
        let source = dir.appendingPathComponent("Plan.md")
        let refusal = NotesVault.WriteRefusal(message: NotesVault.obsidianFolderRefusal)
        XCTAssertThrowsError(try model.createLinkedNote(".obsidian/plugins/x/main", from: source)) {
            XCTAssertEqual($0 as? NotesVault.WriteRefusal, refusal)
        }
        XCTAssertThrowsError(try model.createLinkedNote(".Obsidian/workspace", from: source), "the disk ignores case")
        let config = dir.appendingPathComponent(".obsidian", isDirectory: true)
        XCTAssertThrowsError(try model.newNote(named: "T", in: config, template: dir.appendingPathComponent("Templates/T.md")))
        XCTAssertThrowsError(try model.newFolder(in: config))
        XCTAssertThrowsError(try model.newDrawing(in: config))
        XCTAssertFalse(FileManager.default.fileExists(atPath: config.appendingPathComponent("plugins").path))
        XCTAssertFalse(FileManager.default.fileExists(atPath: config.appendingPathComponent("T.md").path))
        try FileManager.default.createSymbolicLink(at: dir.appendingPathComponent("Settings"), withDestinationURL: config)
        XCTAssertFalse(model.vault.writable(dir.appendingPathComponent("Settings/new.md")), "nor through a link")
        XCTAssertTrue(model.vault.writable(dir.appendingPathComponent("Area/obsidian notes.md")))
    }

    func testTodaysNoteIsMadeFromTheTemplateOnce() throws {
        try write(".obsidian/daily-notes.json", #"{"folder": "Daily/", "format": "YYYY/MM-DD", "template": "Templates/Day"}"#)
        try write("Templates/Day.md", "# {{title}}\n- [ ] ")
        let model = NotesModel(vault: NotesVault(root: dir))
        let url = try model.dailyNote(for: date)
        XCTAssertEqual(model.vault.relativePath(of: url), "Daily/2026/03-07.md")
        XCTAssertEqual(try NoteFiles.read(url), "# 03-07\n- [ ] ")
        try NoteFiles.write("edited", to: url)
        _ = try model.dailyNote(for: date)
        XCTAssertEqual(try NoteFiles.read(url), "edited")
        XCTAssertTrue(model.expanded.contains(dir.appendingPathComponent("Daily/2026").standardizedFileURL.path))
        XCTAssertFalse(model.expanded.contains(dir.standardizedFileURL.path))
    }

    func testNewNotesAreUntitledAndNumbered() throws {
        try write(".obsidian/app.json", #"{"newFileLocation": "folder", "newFileFolderPath": "Inbox"}"#)
        try write("Inbox/Untitled.md")
        try Data().write(to: dir.appendingPathComponent("Inbox/.Untitled 1.md.icloud"))
        let model = NotesModel(vault: NotesVault(root: dir))
        XCTAssertEqual(try model.newNote(in: nil).lastPathComponent, "Untitled 2.md")
        XCTAssertEqual(try model.newNote(in: dir).deletingLastPathComponent().standardizedFileURL, dir.standardizedFileURL)
        XCTAssertEqual(try model.newFolder(in: nil).lastPathComponent, "Untitled")
    }

    func testNewNoteTakesTheNameAskedWhereObsidianPutsNewNotes() throws {
        try write(".obsidian/app.json", #"{"newFileLocation": "folder", "newFileFolderPath": "Inbox"}"#)
        try write("Inbox/Untitled.md")
        let model = NotesModel(vault: NotesVault(root: dir))
        let folder = model.newNoteFolder(in: nil)
        XCTAssertEqual(folder.standardizedFileURL.path, dir.appendingPathComponent("Inbox").standardizedFileURL.path)
        XCTAssertEqual(model.suggestedNoteName(in: folder), "Untitled 1")
        let url = try model.newNote(named: "Ideas", in: folder)
        XCTAssertEqual(url.lastPathComponent, "Ideas.md")
        XCTAssertEqual(try NoteFiles.read(url), "")
        XCTAssertEqual(try model.newNote(named: "Plan.md", in: folder).lastPathComponent, "Plan.md")
        // Never over a note that is there, never outside the vault.
        XCTAssertThrowsError(try model.newNote(named: "Ideas", in: folder))
        XCTAssertThrowsError(try model.newNote(named: "Away", in: dir.deletingLastPathComponent()))
    }

    func testANewNotesNameIsRefusedAsObsidianRefusesIt() throws {
        try write("Taken.md")
        XCTAssertNil(NoteNaming.problem("Fresh", in: dir))
        XCTAssertNil(NoteNaming.problem("  Fresh idea.md ", in: dir))
        XCTAssertEqual(NoteNaming.problem("   ", in: dir), "A name, please.")
        XCTAssertEqual(NoteNaming.problem(".md", in: dir), "A name, please.")
        XCTAssertEqual(NoteNaming.problem("Ideas: one", in: dir), "A note's name can't have “:” in it.")
        XCTAssertNotNil(NoteNaming.problem("a/b", in: dir))
        XCTAssertNotNil(NoteNaming.problem("Link [x]", in: dir))
        XCTAssertNotNil(NoteNaming.problem(".hidden", in: dir))
        XCTAssertEqual(NoteNaming.problem("Taken", in: dir), "There is a note named “Taken” here already.")
        XCTAssertEqual(NoteNaming.problem("Taken.md", in: dir), "There is a note named “Taken” here already.")
        XCTAssertEqual(NoteNaming.fileName(" Fresh "), "Fresh.md")
        XCTAssertEqual(NoteNaming.fileName("Fresh.MD"), "Fresh.MD")
    }

    func testThePanesStayOnTheLastNoteWhileTheEditorShowsSomethingElse() throws {
        try write("A.md")
        try write("B.md")
        let model = NotesModel(vault: NotesVault(root: dir))
        XCTAssertNil(model.subject)
        let a = dir.appendingPathComponent("A.md")
        let b = dir.appendingPathComponent("B.md")
        model.current = a
        XCTAssertEqual(model.subject, a)
        // A file that isn't a note: the tree marks nothing, the panes keep A.
        model.current = nil
        XCTAssertEqual(model.subject, a)
        model.current = b
        XCTAssertEqual(model.subject, b)
        // A note outside this vault is never the panes' subject.
        let other = NotesVault(root: dir.appendingPathComponent("Other", isDirectory: true))
        XCTAssertNil(NotesModel.subject(current: nil, previous: b, in: other))
        XCTAssertEqual(NotesModel.subject(current: nil, previous: b, in: model.vault), b)
        XCTAssertEqual(NotesModel.subject(current: a, previous: b, in: other), a)
    }

    func testAFilterNamingNoNoteOffersTheContentsSearch() throws {
        try write("Plan.md", "ship it")
        let tree = NoteItem(url: dir, kind: .folder, children: [NoteItem(url: dir.appendingPathComponent("Plan.md"), kind: .note)])
        XCTAssertTrue(NotesPanelView.rows(tree, query: "ship it", expanded: []).isEmpty)
        let said = NotesPanelView.noMatch("ship it")
        XCTAssertEqual(said.text, "No note is named “ship it”")
        XCTAssertEqual(said.search, "Search Contents for “ship it”")
        // The key bound to Search Terminal & Files now — Ghostty's ⌘F here, a rebinding's after.
        let keys = Keybindings(
            url: FileManager.default.temporaryDirectory.appendingPathComponent("keys-\(UUID().uuidString).json"),
            ghosttyDefault: { action in action == "start_search" ? KeyCombo("cmd+f") : nil }, watch: false)
        XCTAssertTrue(NotesPanelView.filterHelp(keys: keys).contains("⌘F"), NotesPanelView.filterHelp(keys: keys))
    }

    func testTheTreesRowsFollowWhatIsOpenAndTheFilter() throws {
        try write("A/One.md")
        try write("A/B/Two.md")
        try write("Three.md")
        let tree = NoteFiles.tree(of: NotesVault(root: dir))
        func names(_ query: String, _ expanded: Set<String>) -> [String] {
            NotesPanelView.rows(tree, query: query, expanded: expanded).map { "\($0.depth)\($0.item.name)" }
        }
        XCTAssertEqual(names("", []), ["0A", "0Three"])
        XCTAssertEqual(names("", [dir.appendingPathComponent("A").standardizedFileURL.path]), ["0A", "1B", "1One", "0Three"])
        XCTAssertEqual(names("two", []), ["0A", "1B", "2Two"])
    }

    /// NOTE-U3: the tree walked by keyboard as Files' is.
    func testTheTreeIsWalkedByKeyboard() throws {
        try write("A/One.md")
        try write("A/B/Two.md")
        try write("Three.md")
        let tree = NoteFiles.tree(of: NotesVault(root: dir))
        let folder = dir.appendingPathComponent("A").standardizedFileURL.path
        let closed = NotesPanelView.rows(tree, query: "", expanded: [])
        let open = NotesPanelView.rows(tree, query: "", expanded: [folder])
        func id(_ name: String, in rows: [NotesPanelView.Row]) -> String? { rows.first { $0.item.name == name }?.id }
        func name(_ id: String?, in rows: [NotesPanelView.Row]) -> String? { rows.first { $0.id == id }?.item.name }

        // ↓ from nothing is the first row, ↑ the last; the ends hold.
        XCTAssertEqual(name(NotesKeyList.move(from: nil, by: 1, in: closed), in: closed), "A")
        XCTAssertEqual(name(NotesKeyList.move(from: nil, by: -1, in: closed), in: closed), "Three")
        XCTAssertEqual(name(NotesKeyList.move(from: id("Three", in: closed), by: 1, in: closed), in: closed), "Three")
        XCTAssertEqual(name(NotesKeyList.move(from: id("A", in: open), by: 1, in: open), in: open), "B")

        // → opens a closed folder, then steps in; on a note it does nothing.
        XCTAssertEqual(NotesKeyList.expand(id("A", in: closed), in: closed), .open(folder))
        XCTAssertEqual(NotesKeyList.expand(id("A", in: open), in: open), .step(try XCTUnwrap(id("B", in: open))))
        XCTAssertEqual(NotesKeyList.expand(id("Three", in: closed), in: closed), .nothing)

        // ← closes an open folder, else steps out to the folder it is in.
        XCTAssertEqual(NotesKeyList.collapse(id("A", in: open), in: open, filtering: false), .close(folder))
        XCTAssertEqual(NotesKeyList.collapse(id("One", in: open), in: open, filtering: false), .step(try XCTUnwrap(id("A", in: open))))
        XCTAssertEqual(NotesKeyList.collapse(id("Three", in: closed), in: closed, filtering: false), .nothing)
        // While filtering every folder stays open: ← only steps out.
        let filtered = NotesPanelView.rows(tree, query: "two", expanded: [])
        XCTAssertEqual(NotesKeyList.collapse(id("B", in: filtered), in: filtered, filtering: true), .step(try XCTUnwrap(id("A", in: filtered))))

        // ↩ from the filter with nothing stood on opens the first match, not its folder.
        XCTAssertEqual(NotesKeyList.target(nil, in: filtered)?.item.name, "Two")
        XCTAssertEqual(NotesKeyList.target(id("Two", in: filtered), in: filtered)?.item.name, "Two")
    }

    /// NOTE-U3: a row's menu is one list — the right click's and `m`'s —
    /// and VoiceOver says what a row is.
    func testARowsMenuIsOneListAndSaysWhatItIs() throws {
        try write("A/One.md")
        let model = NotesModel(vault: NotesVault(root: dir))
        let tree = NoteFiles.tree(of: NotesVault(root: dir))
        let rows = NotesPanelView.rows(tree, query: "", expanded: [dir.appendingPathComponent("A").standardizedFileURL.path])
        let actions = NotesActions(
            open: { _ in }, newNote: { _ in }, newFolder: { _ in }, dailyNote: {}, rename: { _ in }, trash: { _ in }, insertPath: { _ in },
            chooseVault: {})
        let note = try XCTUnwrap(rows.first { $0.item.kind == .note })
        let titles = RowMenuEntry.titles(NotesRowMenu.entries(note.item, model: model, actions: actions))
        XCTAssertEqual(titles.first, "New Note")
        XCTAssertTrue(titles.contains("Copy Link"))
        XCTAssertEqual(titles.suffix(2), ["Rename…", "Move to Trash…"])
        let folder = try XCTUnwrap(rows.first { $0.item.isFolder })
        XCTAssertTrue(RowMenuEntry.titles(NotesRowMenu.entries(folder.item, model: model, actions: actions)).contains("New Tab Here"))
        XCTAssertEqual(NotesRowMenu.accessibilityLabel(folder), "Folder A, expanded")
        XCTAssertEqual(NotesRowMenu.accessibilityLabel(note), "Note One")
    }
}

/// A pasted image's name and embed, as Obsidian writes them.
final class NoteAttachmentTests: XCTestCase {
    func testPastedImagesAreNamedAndEmbeddedAsObsidianDoes() throws {
        var components = DateComponents()
        (components.year, components.month, components.day, components.hour, components.minute, components.second) = (2026, 3, 7, 9, 5, 1)
        let date = try XCTUnwrap(Calendar.current.date(from: components))
        XCTAssertEqual(NoteAttachments.pastedName(at: date), "Pasted image 20260307090501.png")
        let resolver = LinkResolver(files: ["assets/Pasted image 1.png", "Notes/A.md"])
        var settings = ObsidianSettings()
        XCTAssertEqual(
            NoteAttachments.embed("assets/Pasted image 1.png", from: "Notes/A.md", resolver: resolver, settings: settings),
            "![[Pasted image 1.png]]")
        settings.useMarkdownLinks = true
        settings.newLinkFormat = "relative"
        XCTAssertEqual(
            NoteAttachments.embed("assets/Pasted image 1.png", from: "Notes/A.md", resolver: resolver, settings: settings),
            "![](../assets/Pasted%20image%201.png)")
    }
}

/// What notes say, searched: every word on a line, case and accents aside.
final class NotesSearchTests: XCTestCase {
    func testLinesWithEveryWord() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("search-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try "intro\nShip the Café release\nship it\nthe release ships".write(to: dir.appendingPathComponent("A.md"), atomically: true, encoding: .utf8)
        try "nothing here".write(to: dir.appendingPathComponent("B.md"), atomically: true, encoding: .utf8)
        let found = NotesSearch.lines("cafe ship", in: NotesVault(root: dir), paths: ["A.md", "B.md"])
        XCTAssertEqual(found.map(\.line), [2])
        XCTAssertEqual(found.first?.text, "Ship the Café release")
        XCTAssertEqual(NotesSearch.lines("release", in: NotesVault(root: dir), paths: ["A.md"], perNote: 5).map(\.line), [2, 4])
        XCTAssertTrue(NotesSearch.lines("x", in: NotesVault(root: dir), paths: ["A.md"]).isEmpty)
    }

    /// NOTE-G7: a note only in iCloud (its `.Name.md.icloud` placeholder) is
    /// counted and said, never read or fetched — and every one is counted,
    /// even once the lines are full.
    func testNotesOnlyInICloudAreCountedNotSkippedSilently() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("search-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try "ship it".write(to: dir.appendingPathComponent("A.md"), atomically: true, encoding: .utf8)
        try Data().write(to: dir.appendingPathComponent(".Away.md.icloud"))
        try Data().write(to: dir.appendingPathComponent(".Gone.md.icloud"))
        let vault = NotesVault(root: dir)
        XCTAssertTrue(NoteFiles.isNotDownloaded(dir.appendingPathComponent("Away.md")))
        XCTAssertFalse(NoteFiles.isNotDownloaded(dir.appendingPathComponent("A.md")))
        XCTAssertNil(NoteFiles.readIfDownloaded(dir.appendingPathComponent("Away.md")))
        XCTAssertEqual(NoteFiles.readIfDownloaded(dir.appendingPathComponent("A.md")), "ship it")
        let found = NotesSearch.search("ship", in: vault, paths: ["A.md", "Away.md", "Gone.md"], limit: 1)
        XCTAssertEqual(found.lines.map(\.path), ["A.md"])
        XCTAssertEqual(found.notDownloaded, 2)
        XCTAssertEqual(
            NotesSearch.notDownloadedNote(found.notDownloaded), "2 notes in iCloud aren't downloaded on this Mac, so they weren't searched")
        XCTAssertNil(NotesSearch.notDownloadedNote(0))
        XCTAssertEqual(NotesSearch.notDownloadedNote(1), "1 note in iCloud isn't downloaded on this Mac, so it wasn't searched")
    }
}

/// Terminal text in a note: under its time and command, fenced.
final class NoteAppendTests: XCTestCase {
    func testAnEntryIsFencedUnderItsCommand() throws {
        var components = DateComponents()
        (components.year, components.month, components.day, components.hour, components.minute) = (2026, 3, 7, 9, 5)
        let date = try XCTUnwrap(Calendar.current.date(from: components))
        let entry = NoteAppend.entry("a\n```inner```\n", command: "make `x`", folder: nil, date: date, settings: ObsidianSettings())
        XCTAssertEqual(entry, "#### 09:05 — `make 'x'`\n````\na\n```inner```\n````\n")
        XCTAssertEqual(NoteAppend.append("E\n", to: ""), "E\n")
        XCTAssertEqual(NoteAppend.append("E\n", to: "# Day"), "# Day\n\nE\n")
        XCTAssertEqual(NoteAppend.append("E\n", to: "# Day\n\n"), "# Day\n\nE\n")
    }
}

/// A branch's note: where it goes, and what it starts with.
final class BranchNoteTests: XCTestCase {
    func testABranchsNoteIsFiledByRepoAndBranch() {
        XCTAssertEqual(BranchNote.path(repo: "overterm", branch: "feat/release-v03"), "Branches/overterm/feat-release-v03.md")
        let text = BranchNote.text(repo: "overterm", branch: "feat/x", checkout: NSHomeDirectory() + "/p", date: Date())
        let doc = NoteParser.parse(text)
        XCTAssertEqual(doc.properties["branch"], .text("feat/x"))
        XCTAssertEqual(doc.properties["checkout"], .text("~/p"))
        XCTAssertEqual(doc.allTags, ["branch"])
        XCTAssertEqual(doc.title, "feat/x")
    }
}

/// The Tasks pane's vault list: notes with open tasks, newest first, by title.
final class NotesTaskGroupsTests: XCTestCase {
    func testGroupsAreNewestFirstByTitleWithOpenTasksOnly() {
        var index = NotesIndex()
        index.set("Old.md", text: "# Old plan\n- [ ] a", modified: Date(timeIntervalSince1970: 1))
        index.set("Work/New.md", text: "- [ ] b\n- [x] done\n- [-] dropped", modified: Date(timeIntervalSince1970: 2))
        index.set("Done.md", text: "- [x] all done", modified: Date(timeIntervalSince1970: 3))
        let groups = NotesTaskGroups.make(index)
        XCTAssertEqual(groups.map(\.path), ["Work/New.md", "Old.md"])
        XCTAssertEqual(groups.map(\.title), ["New", "Old plan"])
        XCTAssertEqual(groups.first?.folder, "Work")
        XCTAssertEqual(groups.first?.tasks.map(\.text), ["b"])
    }

    /// NOTE-G10: the vault's tasks narrowed by their words, or by their
    /// note's title or path — a note left with none goes.
    func testTheVaultsTasksAreFilteredByWordsOrNote() {
        var index = NotesIndex()
        index.set("Work/Plan.md", text: "# Release\n- [ ] ship the Café build\n- [ ] write notes", modified: Date(timeIntervalSince1970: 2))
        index.set("Home.md", text: "- [ ] buy milk", modified: Date(timeIntervalSince1970: 1))
        let all = NotesTaskGroups.all(index)
        XCTAssertEqual(NotesTaskGroups.filtered(all, by: "  "), all)
        let ship = NotesTaskGroups.filtered(all, by: "cafe SHIP")
        XCTAssertEqual(ship.map(\.path), ["Work/Plan.md"])
        XCTAssertEqual(ship.first?.tasks.map(\.text), ["ship the Café build"], "only the tasks that match")
        XCTAssertEqual(NotesTaskGroups.filtered(all, by: "release").first?.tasks.count, 2, "the note's title: every task in it")
        XCTAssertEqual(NotesTaskGroups.filtered(all, by: "work/").map(\.path), ["Work/Plan.md"], "its path too")
        XCTAssertTrue(NotesTaskGroups.filtered(all, by: "nothing").isEmpty)
    }

    /// NOTE-G10: a task's dates as the Tasks plugin and Dataview write them,
    /// taken off its text; due before today is overdue.
    func testATasksDatesAreRead() {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "UTC")!
        let day = { (text: String) -> Date in
            let formatter = DateFormatter()
            formatter.calendar = calendar
            formatter.timeZone = calendar.timeZone
            formatter.locale = Locale(identifier: "en_US_POSIX")
            formatter.dateFormat = "yyyy-MM-dd"
            return formatter.date(from: text)!
        }
        let tasks = NoteTaskDates("ship it 📅 2026-03-07 ⏳ 2026-03-05 ✅ 2026-03-06", calendar: calendar)
        XCTAssertEqual(tasks.due, day("2026-03-07"))
        XCTAssertEqual(tasks.scheduled, day("2026-03-05"))
        XCTAssertEqual(tasks.done, day("2026-03-06"))
        XCTAssertEqual(tasks.text, "ship it")
        let dataview = NoteTaskDates("call [due:: 2026-01-02] back (scheduled:: 2026-01-01)", calendar: calendar)
        XCTAssertEqual(dataview.due, day("2026-01-02"))
        XCTAssertEqual(dataview.scheduled, day("2026-01-01"))
        XCTAssertEqual(dataview.text, "call back")
        let plain = NoteTaskDates("nothing dated 2026-03-07", calendar: calendar)
        XCTAssertNil(plain.due)
        XCTAssertEqual(plain.text, "nothing dated 2026-03-07")
        let today = day("2026-03-07").addingTimeInterval(3600)
        XCTAssertFalse(tasks.isOverdue(today: today, calendar: calendar), "due today isn't overdue")
        XCTAssertTrue(tasks.isOverdue(today: today.addingTimeInterval(86400), calendar: calendar))
        XCTAssertEqual(tasks.label(done: false, today: today, calendar: calendar), "due today")
        XCTAssertEqual(tasks.label(done: true, today: today, calendar: calendar), "done Mar 6")
        XCTAssertEqual(dataview.label(done: false, today: today, calendar: calendar), "due Jan 2")
        XCTAssertNil(plain.label(done: false, today: today, calendar: calendar))
    }

    func testATasksMarkdownReadsAsText() {
        XCTAssertEqual(String(NotesTaskGroups.inline("Click **Run now** in `app` for [[Plan|the plan]]").characters), "Click Run now in app for the plan")
        XCTAssertEqual(String(NotesTaskGroups.inline("see [[Plan]]").characters), "see Plan")
    }
}

/// NOTE-U12: Find… in the reading view — the menu's action read from its
/// tag, and what the bar says.
final class NoteReaderFindTests: XCTestCase {
    func testTheFindActionIsReadFromTheMenusTag() {
        XCTAssertEqual(NoteFindAction(tag: NSTextFinder.Action.showFindInterface.rawValue), .show)
        XCTAssertEqual(NoteFindAction(tag: NSTextFinder.Action.nextMatch.rawValue), .next)
        XCTAssertEqual(NoteFindAction(tag: NSTextFinder.Action.previousMatch.rawValue), .previous)
        XCTAssertEqual(NoteFindAction(tag: NSTextFinder.Action.hideFindInterface.rawValue), .hide)
        XCTAssertEqual(NoteFindAction(tag: 0), .show, "a sender with no tag shows the bar")
    }

    func testTheBarSaysOnlyWhatItDidntFind() {
        XCTAssertEqual(NoteFindAction.status(query: "", found: false), "")
        XCTAssertEqual(NoteFindAction.status(query: "word", found: nil), "")
        XCTAssertEqual(NoteFindAction.status(query: "word", found: true), "")
        XCTAssertEqual(NoteFindAction.status(query: "word", found: false), "Not found")
    }
}

/// NOTE-U10: the vault's tasks say when the list holds notes back, and a
/// tag's notes say their folder.
@MainActor
final class NotesListsTests: XCTestCase {
    func testTheVaultsTasksSayWhatTheyHoldBack() {
        var index = NotesIndex()
        for i in 0..<3 { index.set("N\(i).md", text: "- [ ] task \(i)", modified: Date(timeIntervalSince1970: Double(i))) }
        index.set("Done.md", text: "- [x] done", modified: Date())
        XCTAssertEqual(NotesTaskGroups.all(index).count, 3, "a note with no open task isn't counted")
        XCTAssertEqual(NotesTaskGroups.make(index, limit: 2).map(\.path), ["N2.md", "N1.md"])
        XCTAssertEqual(NotesTaskGroups.more(shown: 2, of: 3), "1 more note with open tasks")
        XCTAssertEqual(NotesTaskGroups.more(shown: 60, of: 75), "15 more notes with open tasks")
        XCTAssertNil(NotesTaskGroups.more(shown: 3, of: 3))
    }

    func testATagsNotesSayTheirFolder() throws {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("notes-tags-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        for path in ["Work/Deep/Plan.md", "Top.md"] {
            let url = dir.appendingPathComponent(path)
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try "#tag".write(to: url, atomically: true, encoding: .utf8)
        }
        let tree = NoteFiles.tree(of: NotesVault(root: dir))
        let tagged = Set(tree.allNotes.map { $0.url.standardizedFileURL.path })
        let rows = NotesPanelView.rows(tree, query: "", expanded: [], tagged: tagged)
        XCTAssertEqual(rows.map { "\($0.item.name) \($0.folder ?? "nil")" }, ["Plan Work/Deep", "Top "])
        XCTAssertEqual(NotesRowMenu.accessibilityLabel(rows[0]), "Note Plan, in Work/Deep")
        XCTAssertNil(NotesPanelView.rows(tree, query: "", expanded: []).first?.folder, "the tree says no folder: it is the tree")
    }
}

/// NOTE-U11: what can't be done is said in a sentence, a drop's clashes
/// in one.
final class NotesSaidTests: XCTestCase {
    func testWhatCantBeDoneIsSaid() {
        XCTAssertTrue(NotesSaid.taskMoved("ship it", in: "Plan").hasPrefix("“ship it” is no longer in “Plan”"))
        XCTAssertTrue(NotesSaid.taskMoved(nil, in: "Plan").hasPrefix("The task is no longer in “Plan”"))
        XCTAssertTrue(NotesSaid.noBranch("repo").contains("detached"))
        XCTAssertTrue(NotesSaid.imageNotSaved(in: "Attachments", because: "The disk is full.").hasSuffix("“Attachments”: The disk is full."))
        XCTAssertTrue(NotesSaid.linkNotOpened(URL(string: "x-evil://run")!).contains("“x-evil”"))
    }

    func testADropsClashesAreSaidOnce() {
        XCTAssertNil(NotesSaid.dropConflicts([], in: "Projects"))
        XCTAssertEqual(NotesSaid.dropConflicts(["Plan.md"], in: "Projects"), "There is a “Plan.md” in “Projects” already; it wasn't moved.")
        XCTAssertEqual(
            NotesSaid.dropConflicts(["A.md", "B.md"], in: ""), "The vault's top already has “A.md” and “B.md”; they weren't moved.")
        let many = (1...7).map { "N\($0).md" }
        XCTAssertTrue(NotesSaid.dropConflicts(many, in: "X")?.contains("“N5.md” and 2 more") == true, NotesSaid.dropConflicts(many, in: "X") ?? "")
    }
}

/// NOTE-U6: the eye says what it shows for each kind of file, and a note's
/// mode is read from its two switches.
final class NoteModeTests: XCTestCase {
    func testTheEyeSaysEachKindInItsOwnWords() {
        XCTAssertEqual(PreviewKind.markdown.title(showing: false), "Preview Markdown")
        XCTAssertEqual(PreviewKind.note.title(showing: false), "Reading View")
        XCTAssertEqual(PreviewKind.note.title(showing: true), "Back to Editing the Note")
        XCTAssertEqual(PreviewKind.drawing.title(showing: false), "Show the Drawing")
        XCTAssertEqual(PreviewKind.request.title(showing: false), "Back to the request")
        for kind in [PreviewKind.note, .drawing] { XCTAssertFalse(kind.title(showing: false).contains("Markdown")) }
    }

    func testANotesModeComesFromItsSwitches() {
        XCTAssertEqual(NoteMode.of(showsPreview: true, livePreview: true), .reading)
        XCTAssertEqual(NoteMode.of(showsPreview: true, livePreview: false), .reading)
        XCTAssertEqual(NoteMode.of(showsPreview: false, livePreview: true), .live)
        XCTAssertEqual(NoteMode.of(showsPreview: false, livePreview: false), .source)
        XCTAssertEqual(NoteMode.allCases.map(\.label), ["Source", "Live", "Reading"])
    }
}

/// NOTE-U5: the notes' commands that were only ⌘K's rows are menu items
/// and bindable commands, with no key by default.
@MainActor
final class NotesCommandsTests: XCTestCase {
    func testTheNotesCommandsAreInTheMenuWithNoDefaultKey() {
        _ = NSApplication.shared
        let view = MainMenu.build().items.first { $0.submenu?.title == "View" }?.submenu
        let notes = view?.items.first { $0.submenu?.title == "Notes" }?.submenu
        func item(_ id: String) -> NSMenuItem? { notes?.items.first { $0.identifier?.rawValue == id } }
        let expected: [(String, Selector)] = [
            ("notes.new", #selector(TerminalWindowController.newNote(_:))),
            ("notes.branchNote", #selector(TerminalWindowController.showBranchNote(_:))),
            ("notes.outputToDaily", #selector(TerminalWindowController.lastOutputToNote(_:))),
            ("notes.askAgent", #selector(TerminalWindowController.askAgentAboutNote(_:))),
            ("notes.livePreview", #selector(TerminalWindowController.toggleNoteLivePreview(_:))),
        ]
        for (id, action) in expected {
            XCTAssertEqual(item(id)?.action, action, id)
            XCTAssertEqual(item(id)?.title, KeyCommands.byID[id]?.title, id)
            XCTAssertNotNil(KeyCommands.byID[id], id)
            XCTAssertNil(KeyCommands.byID[id]?.defaultKey, "\(id) takes no key by default (D-21)")
        }
    }
}
