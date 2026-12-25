import SQLite3
import XCTest

@testable import Overterm
@testable import OvertermCore

/// Daily driver: Settings ▸ Browser ▸ Import — Chromium's and Safari's
/// history and bookmarks read from fixtures made here (never a real
/// browser's profile), the copy deleted, folded into pages and taken into
/// history twice without doubling.
@MainActor
final class BrowserImportTests: XCTestCase {
    private var home: URL!

    override func setUp() {
        super.setUp()
        home = FileManager.default.temporaryDirectory.appendingPathComponent("import-home-\(UUID().uuidString)", isDirectory: true)
        try? FileManager.default.createDirectory(at: home, withIntermediateDirectories: true)
    }

    override func tearDown() {
        try? FileManager.default.removeItem(at: home)
        super.tearDown()
    }

    private func database(_ file: URL, _ sql: String) {
        try? FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        var db: OpaquePointer?
        XCTAssertEqual(sqlite3_open(file.path, &db), SQLITE_OK)
        XCTAssertEqual(sqlite3_exec(db, sql, nil, nil, nil), SQLITE_OK, String(cString: sqlite3_errmsg(db)))
        sqlite3_close(db)
    }

    private func copies() -> Set<String> {
        Set(((try? FileManager.default.contentsOfDirectory(atPath: FileManager.default.temporaryDirectory.path)) ?? []).filter { $0.hasPrefix("overterm-import-") })
    }

    func testTestsNeverLookInARealHome() {
        XCTAssertTrue(AppEnvironment.isIsolated)
        XCTAssertTrue(AppEnvironment.browserImportHome.path.hasPrefix(AppEnvironment.supportDirectory.path), AppEnvironment.browserImportHome.path)
        XCTAssertEqual(
            BrowserImport.Source.chrome.root(home: home).path, home.appendingPathComponent("Library/Application Support/Google/Chrome").path)
        XCTAssertEqual(BrowserImport.Source.arc.root(home: home).lastPathComponent, "User Data")
        XCTAssertEqual(BrowserImport.Source.safari.root(home: home).path, home.appendingPathComponent("Library/Safari").path)
    }

    func testChromiumProfilesAreNamedFromLocalState() throws {
        let root = BrowserImport.Source.chrome.root(home: home)
        for folder in ["Default", "Profile 2", "Profile 10", "System Profile", "Guest Profile"] {
            try FileManager.default.createDirectory(at: root.appendingPathComponent(folder), withIntermediateDirectories: true)
        }
        for folder in ["Default", "Profile 2", "Profile 10", "System Profile"] {
            FileManager.default.createFile(atPath: root.appendingPathComponent("\(folder)/Bookmarks").path, contents: Data("{}".utf8))
        }
        let state = #"{"profile":{"info_cache":{"Default":{"name":"Personal"},"Profile 2":{"name":"Work"}}}}"#
        FileManager.default.createFile(atPath: root.appendingPathComponent("Local State").path, contents: Data(state.utf8))
        let profiles = BrowserImport.chromiumProfiles(root: root)
        XCTAssertEqual(profiles.map(\.name), ["Personal", "Work", "Profile 10"], "Default first, then by number; others left out")
        XCTAssertNil(profiles[0].history, "no History file there")
        XCTAssertNotNil(profiles[0].bookmarks)
    }

    func testChromiumHistoryIsReadFromACopyThatIsDeleted() throws {
        let file = BrowserImport.Source.brave.root(home: home).appendingPathComponent("Default/History")
        let now = Date()
        let recent = BrowserImport.chromiumMicroseconds(now.addingTimeInterval(-3600))
        let older = BrowserImport.chromiumMicroseconds(now.addingTimeInterval(-7200))
        let ancient = BrowserImport.chromiumMicroseconds(now.addingTimeInterval(-400 * 86_400))
        database(
            file,
            """
            CREATE TABLE urls(id INTEGER PRIMARY KEY, url TEXT, title TEXT);
            CREATE TABLE visits(id INTEGER PRIMARY KEY, url INTEGER, visit_time INTEGER, transition INTEGER);
            INSERT INTO urls VALUES(1, 'https://docs.example/guide', 'Guide'), (2, 'https://user:pw@mail.example/', 'Mail'), (3, 'chrome://settings', 'Settings'), (4, 'https://old.example/', 'Old');
            INSERT INTO visits VALUES(1, 1, \(recent), 805306369), (2, 1, \(older), 805306368), (3, 2, \(recent), 0), (4, 3, \(recent), 1), (5, 4, \(ancient), 1);
            """)
        let before = copies()
        let visits = try BrowserImportReader.chromiumVisits(file, since: now.addingTimeInterval(-90 * 86_400))
        XCTAssertEqual(copies(), before, "the copy is deleted")
        XCTAssertEqual(visits.count, 4, "the 400-day-old visit is left")
        XCTAssertEqual(visits.filter(\.typed).map(\.url), ["https://docs.example/guide", "chrome://settings"], "TYPED is the core transition")
        XCTAssertLessThan(abs(visits[0].time.timeIntervalSince(now.addingTimeInterval(-3600))), 1)

        let pages = BrowserImport.pages(from: visits)
        XCTAssertEqual(Set(pages.map(\.url)), ["https://docs.example/guide", "https://mail.example/"], "the web's only, no credentials")
        let guide = try XCTUnwrap(pages.first { $0.url == "https://docs.example/guide" })
        XCTAssertEqual(guide.visitCount, 2)
        XCTAssertEqual(guide.typedCount, 1)
        XCTAssertEqual(guide.title, "Guide")
        XCTAssertEqual(guide.visits.count, 2)
        XCTAssertGreaterThan(guide.visits[0], guide.visits[1], "newest first")
    }

    func testAMissingOrForeignFileSaysSo() {
        XCTAssertThrowsError(try BrowserImportReader.chromiumVisits(home.appendingPathComponent("nope/History"), since: nil)) { error in
            XCTAssertEqual(error as? BrowserImportReader.Failure, .notFound)
        }
        let junk = home.appendingPathComponent("History")
        FileManager.default.createFile(atPath: junk.path, contents: Data("not sqlite at all, not even close".utf8))
        XCTAssertThrowsError(try BrowserImportReader.chromiumVisits(junk, since: nil))
        XCTAssertTrue(BrowserImportReader.Failure.noAccess.sentence.contains("Full Disk Access"))
    }

    func testChromiumBookmarksAreEveryURLUnderTheRoots() {
        let json = #"""
            {"roots":{"bookmark_bar":{"type":"folder","children":[{"type":"url","name":"Docs","url":"https://docs.example/"},
            {"type":"folder","name":"Dev","children":[{"type":"url","name":"Local","url":"http://localhost:3000/"}]}]},
            "other":{"type":"folder","children":[{"type":"url","name":"News","url":"https://news.example/"}]},"synced":{"type":"folder","children":[]}}}
            """#
        XCTAssertEqual(
            BrowserImport.chromiumBookmarks(Data(json.utf8)),
            [
                .init(url: "https://docs.example/", title: "Docs"), .init(url: "http://localhost:3000/", title: "Local"),
                .init(url: "https://news.example/", title: "News"),
            ])
        XCTAssertEqual(BrowserImport.chromiumBookmarks(Data("garbage".utf8)), [])
    }

    func testSafarisHistoryAndBookmarksPlist() throws {
        let root = BrowserImport.Source.safari.root(home: home)
        let now = Date()
        database(
            root.appendingPathComponent("History.db"),
            """
            CREATE TABLE history_items(id INTEGER PRIMARY KEY, url TEXT, visit_count INTEGER);
            CREATE TABLE history_visits(id INTEGER PRIMARY KEY, history_item INTEGER, visit_time REAL, title TEXT);
            INSERT INTO history_items VALUES(1, 'https://apple.example/', 3);
            INSERT INTO history_visits VALUES(1, 1, \(now.timeIntervalSinceReferenceDate - 60), 'Apple'), (2, 1, \(now.timeIntervalSinceReferenceDate - 120), NULL);
            """)
        let visits = try BrowserImportReader.safariVisits(root.appendingPathComponent("History.db"), since: nil)
        XCTAssertEqual(visits.map(\.url), ["https://apple.example/", "https://apple.example/"])
        XCTAssertEqual(visits[0].title, "Apple")
        XCTAssertEqual(visits[1].title, "")

        let plist: [String: Any] = [
            "WebBookmarkType": "WebBookmarkTypeList",
            "Children": [
                [
                    "WebBookmarkType": "WebBookmarkTypeList", "Title": "BookmarksBar",
                    "Children": [["WebBookmarkType": "WebBookmarkTypeLeaf", "URLString": "https://swift.example/", "URIDictionary": ["title": "Swift"]]],
                ],
                ["WebBookmarkType": "WebBookmarkTypeLeaf", "URLString": "https://read.example/later", "URIDictionary": ["title": "Later"]],
            ],
        ]
        let data = try PropertyListSerialization.data(fromPropertyList: plist, format: .binary, options: 0)
        XCTAssertEqual(BrowserImport.safariBookmarks(data), [.init(url: "https://swift.example/", title: "Swift"), .init(url: "https://read.example/later", title: "Later")])

        let profiles = BrowserImporter.profiles(.safari, home: home)
        XCTAssertEqual(profiles.map(\.name), ["Safari"])
        let plan = BrowserImporter.Plan(source: .safari, history: profiles[0].history, bookmarks: profiles[0].bookmarks, profile: "default", since: nil)
        let read = try BrowserImporter.read(plan)
        XCTAssertEqual(read.pages.map(\.url), ["https://apple.example/"], "no Bookmarks.plist is no failure")
    }

    func testSafarisExportAndABookmarksPage() throws {
        let json = #"{"metadata":{"browser_name":"Safari"},"history":[{"url":"https://a.example/","title":"A","time_usec":1766000000000000,"visit_count":2}]}"#
        let visits = BrowserImport.safariExportedHistory(Data(json.utf8))
        XCTAssertEqual(visits.map(\.url), ["https://a.example/"])
        XCTAssertEqual(visits[0].time.timeIntervalSince1970, 1_766_000_000, accuracy: 0.001)
        let html = #"<DL><p><DT><A HREF="https://b.example/?a=1&amp;b=2" ADD_DATE="1">B &amp; Co</A><DT><a href="https://c.example/">C</a></DL>"#
        XCTAssertEqual(
            BrowserImport.netscapeBookmarks(html), [.init(url: "https://b.example/?a=1&b=2", title: "B & Co"), .init(url: "https://c.example/", title: "C")])

        // The zip Safari's Export Browsing Data makes.
        let folder = home.appendingPathComponent("export", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try Data(json.utf8).write(to: folder.appendingPathComponent("History.json"))
        try Data(html.utf8).write(to: folder.appendingPathComponent("Bookmarks.html"))
        let zip = home.appendingPathComponent("Safari Export.zip")
        let ditto = Process()
        ditto.executableURL = URL(fileURLWithPath: "/usr/bin/ditto")
        ditto.arguments = ["-c", "-k", folder.path, zip.path]
        try ditto.run()
        ditto.waitUntilExit()
        let before = copies()
        let read = try BrowserImporter.readExport(zip, since: nil)
        XCTAssertEqual(copies(), before, "the unzipped copy is deleted")
        XCTAssertEqual(read.pages.map(\.url), ["https://a.example/"])
        XCTAssertEqual(read.bookmarks.count, 2)
    }

    func testPagesAreFoldedWithTheLatestTitleAndCapped() {
        let base = Date(timeIntervalSince1970: 1_000_000)
        var visits = (0..<15).map { BrowserImport.Visit(url: "https://x.example/", title: "T\($0)", time: base.addingTimeInterval(Double($0))) }
        visits.append(.init(url: "https://x.example/", title: "", time: base.addingTimeInterval(100)))
        visits.append(.init(url: "https://y.example/", title: "Y", time: base.addingTimeInterval(-10)))
        let pages = BrowserImport.pages(from: visits, since: base.addingTimeInterval(-5))
        XCTAssertEqual(pages.map(\.url), ["https://x.example/"], "before `since` left out")
        XCTAssertEqual(pages[0].title, "T14", "the latest title, an empty one passed over")
        XCTAssertEqual(pages[0].visitCount, 16)
        XCTAssertEqual(pages[0].visits.count, BrowserImport.visitsKept)
        XCTAssertEqual(BrowserImport.pages(from: visits, limit: 1).count, 1)
    }

    func testImportingTwiceDoesntDoubleAndStaysInItsProfile() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("history-import-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        let store = BrowserHistoryStore(url: folder.appendingPathComponent("BrowserHistory.sqlite"))
        let now = Date()
        store.record(url: "https://docs.example/guide", title: "Mine", profile: "work", at: now.addingTimeInterval(-60))
        let pages = BrowserImport.pages(from: [
            .init(url: "https://docs.example/guide", title: "Guide", time: now.addingTimeInterval(-3600), typed: true),
            .init(url: "https://docs.example/guide", title: "Guide", time: now.addingTimeInterval(-7200)),
            .init(url: "https://new.example/", title: "New", time: now.addingTimeInterval(-10)),
        ])
        XCTAssertEqual(store.importPages(pages, profile: "work", now: now), 2)
        XCTAssertEqual(store.importPages(pages, profile: "work", now: now), 2)
        let rows = store.recent(profile: "work")
        XCTAssertEqual(Set(rows.map(\.url)), ["https://docs.example/guide", "https://new.example/"])
        let guide = try XCTUnwrap(rows.first { $0.url == "https://docs.example/guide" })
        XCTAssertEqual(guide.title, "Mine", "a title already here stays")
        XCTAssertEqual(guide.visitCount, 2, "the larger count, not the sum — and twice is once")
        XCTAssertEqual(guide.typedCount, 1)
        XCTAssertGreaterThan(guide.frecency, 0)
        XCTAssertTrue(store.recent(profile: "default").isEmpty, "the profile picked only")
        XCTAssertEqual(store.suggestions(for: "new", profile: "work", now: now).first?.url, "https://new.example/", "the address field suggests it")
    }

    func testTheQuestionNamesTheFilesAndWhatIsNeverRead() {
        let folder = BrowserImport.Source.chrome.root(home: home).appendingPathComponent("Default")
        let profile = BrowserImport.Profile(
            folder: folder, name: "Personal", history: folder.appendingPathComponent("History"), bookmarks: folder.appendingPathComponent("Bookmarks"))
        let text = BrowserImportSheet.detail(profile, history: true, bookmarks: true, home: home, into: "Work")
        XCTAssertTrue(text.contains("~/Library/Application Support/Google/Chrome/Default/History"), text)
        XCTAssertTrue(text.contains("Bookmarks") && text.contains("Work") && text.contains("Never cookies, passwords"), text)
        XCTAssertEqual(BrowserImportSheet.title(.edge), "Import History from Edge?")
        XCTAssertEqual(BrowserImport.Result(pages: 3, bookmarks: 1).sentence, "Imported 3 pages of history and 1 bookmark into Saved.")
        XCTAssertTrue(BrowserImport.Result(pages: 0, bookmarks: 0, bookmarksSkipped: 4).sentence.contains("4 more didn't fit"))
    }
}
