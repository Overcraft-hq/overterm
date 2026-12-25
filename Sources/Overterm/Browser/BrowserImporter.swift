import Foundation

/// Settings ▸ Browser ▸ Import's work (daily driver): which profiles a
/// browser has under `AppEnvironment.browserImportHome`, and an import —
/// read on a GCD thread (never a Swift-concurrency one, never the main
/// thread), then the pages into history and the bookmarks into Saved for
/// the Overterm profile picked. Started only by the person's press, after
/// the sheet named the folder it reads.
@MainActor
package enum BrowserImporter {
    /// What one import reads.
    package struct Plan: Sendable {
        package var source: BrowserImport.Source
        package var history: URL?
        package var bookmarks: URL?
        /// The Overterm profile it goes into.
        package var profile: String
        /// Visits older than this are left: history keeps no more (`browser.historyDays`).
        package var since: Date?

        package init(source: BrowserImport.Source, history: URL?, bookmarks: URL?, profile: String, since: Date?) {
            self.source = source
            self.history = history
            self.bookmarks = bookmarks
            self.profile = profile
            self.since = since
        }
    }

    /// The browser's profiles: Chromium's folders, or Safari's one —
    /// offered even where macOS hides it, the read saying why.
    package static func profiles(_ source: BrowserImport.Source, home: URL = AppEnvironment.browserImportHome) -> [BrowserImport.Profile] {
        let root = source.root(home: home)
        if source.isChromium { return BrowserImport.chromiumProfiles(root: root) }
        return [
            BrowserImport.Profile(
                folder: root, name: "Safari", history: root.appendingPathComponent("History.db"), bookmarks: root.appendingPathComponent("Bookmarks.plist"))
        ]
    }

    /// What the plan reads, off the main thread: pages and bookmarks.
    package nonisolated static func read(_ plan: Plan) throws -> (pages: [BrowserImport.Page], bookmarks: [BrowserImport.Bookmark]) {
        var visits: [BrowserImport.Visit] = []
        var bookmarks: [BrowserImport.Bookmark] = []
        var failure: BrowserImportReader.Failure?
        if let history = plan.history {
            do {
                visits = plan.source.isChromium ? try BrowserImportReader.chromiumVisits(history, since: plan.since) : try BrowserImportReader.safariVisits(history, since: plan.since)
            } catch let error as BrowserImportReader.Failure {
                failure = error
            }
        }
        if let file = plan.bookmarks {
            do {
                let data = try BrowserImportReader.read(file)
                bookmarks = plan.source.isChromium ? BrowserImport.chromiumBookmarks(data) : BrowserImport.safariBookmarks(data)
            } catch let error as BrowserImportReader.Failure {
                // A profile with no bookmarks file is no failure.
                if error != .notFound { failure = failure ?? error }
            }
        }
        if let failure, visits.isEmpty, bookmarks.isEmpty { throw failure }
        return (BrowserImport.pages(from: visits, since: plan.since), bookmarks)
    }

    /// An exported file — Safari's Export Browsing Data zip, its
    /// `History.json`, or a bookmarks HTML — read off the main thread.
    package nonisolated static func readExport(_ file: URL, since: Date?) throws -> (pages: [BrowserImport.Page], bookmarks: [BrowserImport.Bookmark]) {
        let fileManager = FileManager.default
        var visits: [BrowserImport.Visit] = []
        var bookmarks: [BrowserImport.Bookmark] = []
        func take(_ item: URL) {
            switch item.pathExtension.lowercased() {
            case "json": if let data = try? Data(contentsOf: item) { visits += BrowserImport.safariExportedHistory(data) }
            case "html", "htm": if let text = try? String(contentsOf: item, encoding: .utf8) { bookmarks += BrowserImport.netscapeBookmarks(text) }
            default: break
            }
        }
        if file.pathExtension.lowercased() == "zip" {
            let folder = BrowserImportReader.copyFolder()
            try fileManager.createDirectory(at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
            defer { try? fileManager.removeItem(at: folder) }
            let unzip = Process()
            unzip.executableURL = URL(fileURLWithPath: "/usr/bin/ditto")
            unzip.arguments = ["-x", "-k", file.path, folder.path]
            unzip.standardOutput = FileHandle.nullDevice
            unzip.standardError = FileHandle.nullDevice
            do { try unzip.run() } catch { throw BrowserImportReader.Failure.unreadable("the archive couldn't be opened") }
            unzip.waitUntilExit()
            guard unzip.terminationStatus == 0 else { throw BrowserImportReader.Failure.unreadable("the archive couldn't be opened") }
            let items = fileManager.enumerator(at: folder, includingPropertiesForKeys: nil)?.allObjects.compactMap { $0 as? URL } ?? []
            for item in items.prefix(200) { take(item) }
        } else {
            guard fileManager.fileExists(atPath: file.path) else { throw BrowserImportReader.Failure.notFound }
            take(file)
        }
        guard !visits.isEmpty || !bookmarks.isEmpty else { throw BrowserImportReader.Failure.unreadable("no history or bookmarks in it") }
        return (BrowserImport.pages(from: visits, since: since), bookmarks)
    }

    /// What was read, taken in: the pages into history, the bookmarks into Saved.
    package static func take(
        pages: [BrowserImport.Page], bookmarks: [BrowserImport.Bookmark], profile: String, done: @escaping @MainActor (BrowserImport.Result) -> Void
    ) {
        let saved = BrowserAddressStore.shared.pinAll(
            bookmarks.compactMap { mark in URL(string: mark.url).map { (url: $0, title: mark.title) } }, profile: profile)
        guard !pages.isEmpty else { return done(BrowserImport.Result(pages: 0, bookmarks: saved.saved, bookmarksSkipped: saved.skipped)) }
        BrowserHistoryService.shared.importPages(pages, profile: profile) { taken in
            done(BrowserImport.Result(pages: taken, bookmarks: saved.saved, bookmarksSkipped: saved.skipped))
        }
    }

    /// A plan run whole: read on a GCD thread, taken in on the main one.
    package static func run(_ plan: Plan, done: @escaping @MainActor (Swift.Result<BrowserImport.Result, BrowserImportReader.Failure>) -> Void) {
        perform({ try read(plan) }, profile: plan.profile, done: done)
    }

    /// An exported file run whole.
    package static func runExport(
        _ file: URL, profile: String, since: Date?, done: @escaping @MainActor (Swift.Result<BrowserImport.Result, BrowserImportReader.Failure>) -> Void
    ) {
        perform({ try readExport(file, since: since) }, profile: profile, done: done)
    }

    private static func perform(
        _ reading: @escaping @Sendable () throws -> (pages: [BrowserImport.Page], bookmarks: [BrowserImport.Bookmark]), profile: String,
        done: @escaping @MainActor (Swift.Result<BrowserImport.Result, BrowserImportReader.Failure>) -> Void
    ) {
        DispatchQueue.global(qos: .userInitiated).async(
            execute: { @Sendable in
                let outcome: Swift.Result<(pages: [BrowserImport.Page], bookmarks: [BrowserImport.Bookmark]), BrowserImportReader.Failure>
                do {
                    outcome = .success(try reading())
                } catch let failure as BrowserImportReader.Failure {
                    outcome = .failure(failure)
                } catch {
                    outcome = .failure(.unreadable(error.localizedDescription))
                }
                DispatchQueue.main.async(
                    execute: { @Sendable in
                        MainActor.assumeIsolated {
                            switch outcome {
                            case .success(let read): take(pages: read.pages, bookmarks: read.bookmarks, profile: profile) { done(.success($0)) }
                            case .failure(let failure): done(.failure(failure))
                            }
                        }
                    } as @Sendable () -> Void)
            } as @Sendable () -> Void)
    }
}
