#if E2E
import AppKit
import SQLite3

/// Daily driver: Settings ▸ Browser ▸ Import, against fixtures this run
/// makes in its own import home (`AppEnvironment.browserImportHome`) —
/// never a real browser's profile. A Chromium profile's history and
/// bookmarks land in this run's history and Saved for the profile picked;
/// Safari's folder unreadable says Full Disk Access; and the copy is gone.
extension E2ERunner {
    package func browserImportChecks() async {
        let home = AppEnvironment.browserImportHome
        check("import looks only in this run's own folder", home.path.hasPrefix(AppEnvironment.supportDirectory.path), home.path)
        let root = BrowserImport.Source.chrome.root(home: home)
        let folder = root.appendingPathComponent("Default", isDirectory: true)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: home) }
        let state = #"{"profile":{"info_cache":{"Default":{"name":"Fixture"}}}}"#
        FileManager.default.createFile(atPath: root.appendingPathComponent("Local State").path, contents: Data(state.utf8))
        let when = BrowserImport.chromiumMicroseconds(Date().addingTimeInterval(-600))
        var db: OpaquePointer?
        sqlite3_open(folder.appendingPathComponent("History").path, &db)
        sqlite3_exec(
            db,
            """
            CREATE TABLE urls(id INTEGER PRIMARY KEY, url TEXT, title TEXT);
            CREATE TABLE visits(id INTEGER PRIMARY KEY, url INTEGER, visit_time INTEGER, transition INTEGER);
            INSERT INTO urls VALUES(1, 'https://imported.example/page', 'Imported page');
            INSERT INTO visits VALUES(1, 1, \(when), 1);
            """, nil, nil, nil)
        sqlite3_close(db)
        let bookmarks = #"{"roots":{"bookmark_bar":{"type":"folder","children":[{"type":"url","name":"Imported mark","url":"https://marked.example/"}]}}}"#
        FileManager.default.createFile(atPath: folder.appendingPathComponent("Bookmarks").path, contents: Data(bookmarks.utf8))

        let profiles = BrowserImporter.profiles(.chrome)
        check("the fixture's Chrome profile is found, named from Local State", profiles.map(\.name) == ["Fixture"], "\(profiles.map(\.name))")
        guard let profile = profiles.first else { return }
        let plan = BrowserImporter.Plan(source: .chrome, history: profile.history, bookmarks: profile.bookmarks, profile: BrowserProfile.defaultID, since: nil)
        var outcome: Result<BrowserImport.Result, BrowserImportReader.Failure>?
        BrowserImporter.run(plan) { outcome = $0 }
        _ = await eventually(10) { outcome != nil }
        check("the import ends", (try? outcome?.get()) == BrowserImport.Result(pages: 1, bookmarks: 1), "\(String(describing: outcome))")
        await BrowserHistoryService.shared.flush()
        var listed: [BrowserHistory.Entry] = []
        BrowserHistoryService.shared.recent(profile: BrowserProfile.defaultID, search: "imported") { listed = $0 }
        _ = await eventually(3) { !listed.isEmpty }
        check("the imported page is in this run's history", listed.contains { $0.url == "https://imported.example/page" && $0.title == "Imported page" })
        check(
            "…and the bookmark in Saved",
            BrowserAddressStore.shared.book.isPinned(URL(string: "https://marked.example/"), profile: BrowserProfile.defaultID))
        check(
            "no copy of the database is left",
            !((try? FileManager.default.contentsOfDirectory(atPath: FileManager.default.temporaryDirectory.path)) ?? []).contains {
                $0.hasPrefix("overterm-import-")
            })
        BrowserAddressStore.shared.unpin(URL(string: "https://marked.example/")!)

        // Safari's folder macOS won't open: Full Disk Access is said.
        let safari = BrowserImport.Source.safari.root(home: home)
        try? FileManager.default.createDirectory(at: safari, withIntermediateDirectories: true)
        FileManager.default.createFile(atPath: safari.appendingPathComponent("History.db").path, contents: Data())
        chmod(safari.path, 0)
        defer { chmod(safari.path, 0o700) }
        guard let safariProfile = BrowserImporter.profiles(.safari).first else { return check("Safari's profile is offered", false) }
        var refused: Result<BrowserImport.Result, BrowserImportReader.Failure>?
        BrowserImporter.run(
            .init(source: .safari, history: safariProfile.history, bookmarks: safariProfile.bookmarks, profile: BrowserProfile.defaultID, since: nil)
        ) { refused = $0 }
        _ = await eventually(10) { refused != nil }
        if case .failure(let failure)? = refused {
            check("Safari's folder refused: Full Disk Access is the answer", failure == .noAccess && failure.sentence.contains("Full Disk Access"), "\(failure)")
        } else {
            check("Safari's folder refused: Full Disk Access is the answer", false, "\(String(describing: refused))")
        }
    }
}
#endif
