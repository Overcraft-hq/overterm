import AppKit

/// Is there a newer Overterm? The latest GitHub release of `repository`
/// (private: asked through the user's gh), compared with this build's
/// version; its DMG downloaded into ~/Downloads and opened on request.
@MainActor
package final class UpdateChecker: ObservableObject {
    package static let shared = UpdateChecker()

    /// Where releases are published (the Release workflow).
    package static let repository = "Overcraft-hq/overterm"

    package struct Release: Equatable {
        package let version: String
        package let url: URL?
        package let dmgName: String?
    }

    package enum State: Equatable {
        case idle, checking
        case upToDate
        case available(Release)
        case downloading(Release)
        case downloaded(URL)
        case failed(String)
    }

    @Published package private(set) var state: State = .idle

    /// This build's version (CFBundleShortVersionString, i.e. VERSION).
    package var currentVersion: String { Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0.0.0" }

    /// The newer release, if the last check found one.
    package var available: Release? {
        if case .available(let release) = state { return release }
        return nil
    }

    #if E2E
    /// A scenario's newer release, as a check would have found it — the
    /// update chip, in the place What's New shares (onboarding 7.9) —
    /// or none (nil), without asking GitHub.
    package func scenarioRelease(_ version: String?) {
        if let version {
            state = .available(Release(version: version, url: nil, dmgName: nil))
        } else {
            state = .idle
        }
    }
    #endif

    package func check() async {
        state = .checking
        do {
            let data = try await GitHub.run(["api", "repos/\(Self.repository)/releases/latest"], in: FileManager.default.homeDirectoryForCurrentUser)
            let release = try Self.parse(latest: data)
            ghProblem = nil
            state = Self.isNewer(release.version, than: currentVersion) ? .available(release) : .upToDate
        } catch GitHub.Failure.failed(let message) where message.contains("404") || message.contains("Not Found") {
            ghProblem = nil
            state = .upToDate  // no release published yet
        } catch {
            ghProblem = Self.ghProblem(for: error)
            state = .failed(error.localizedDescription)
        }
    }

    // MARK: Without gh, and with Homebrew (SET-U12)

    /// Why the check can't ask GitHub: gh not installed, or not signed in.
    package enum GHProblem: Equatable, Sendable {
        case missing, signedOut
    }

    /// What the last check's failure said of gh; nil after one that reached GitHub.
    @Published package private(set) var ghProblem: GHProblem?

    /// gh's problem now: not installed is known without asking (no gh where
    /// it is installed — looked at each time About is drawn), signed out
    /// only from a check that failed so.
    package var ghProblemNow: GHProblem? { Self.ghProblem(last: ghProblem, installed: GitHub.executable != nil) }

    /// gh's problem from the last check's and whether gh is there now: a
    /// "missing" from before gh was installed is forgotten — signed in or
    /// not is the next check's to say. Pure.
    package nonisolated static func ghProblem(last: GHProblem?, installed: Bool) -> GHProblem? {
        guard installed else { return .missing }
        return last == .missing ? nil : last
    }

    /// A check's failure as gh's problem, or nil for any other. Pure.
    package nonisolated static func ghProblem(for error: Error) -> GHProblem? {
        switch error as? GitHub.Failure {
        case .notInstalled: return .missing
        case .failed(let message):
            let text = message.lowercased()
            return text.contains("gh auth login") || text.contains("not logged") ? .signedOut : nil
        case nil: return nil
        }
    }

    /// A failed check's own message, said in red under the switches — or
    /// nil when gh's problem now is said beside them instead (`ghSaid`):
    /// both read gh's problem now, so a failure is said once, and a
    /// "missing" forgotten once gh is installed shows the failure again. Pure.
    package nonisolated static func failureSaid(_ message: String, problemNow: GHProblem?) -> String? {
        problemNow == nil ? message : nil
    }

    /// What Settings ▸ About says of it, once, beside the switch. Pure.
    package nonisolated static func ghSaid(_ problem: GHProblem) -> String {
        switch problem {
        case .missing:
            "Updates aren't checked: the GitHub CLI (gh) isn't installed. Install it (brew install gh), then run gh auth login."
        case .signedOut: "Updates aren't checked: gh isn't signed in to GitHub. Run gh auth login in a terminal."
        }
    }

    /// The line that updates a Homebrew install — typed into a tab, never run.
    package nonisolated static let brewUpgrade = "brew upgrade --cask overterm"

    /// Where Homebrew's cask keeps an installed Overterm, the first that
    /// `exists`: Apple silicon's prefix, then Intel's. nil: not installed by
    /// the cask. Pure.
    package nonisolated static func caskroom(exists: (String) -> Bool) -> String? {
        ["/opt/homebrew/Caskroom/overterm", "/usr/local/Caskroom/overterm"].first(where: exists)
    }

    /// Whether `bundle`, the running app's path, is the one the cask
    /// manages: Homebrew moves it to /Applications (or ~/Applications, its
    /// `--appdir`) as Overterm.app, or links it from `caskroom`. A copy run
    /// from anywhere else — a download, a build — isn't, even with the
    /// cask installed: its upgrade would update the other one. Pure.
    package nonisolated static func isCaskApp(_ bundle: String, caskroom: String, home: String) -> Bool {
        let places = ["/Applications/Overterm.app", (home as NSString).appendingPathComponent("Applications/Overterm.app")]
        return places.contains(bundle) || bundle.hasPrefix(caskroom + "/")
    }

    /// A scenario's Caskroom; an isolated run looks at none of the Mac's.
    @Published package var caskroomOverride: String?

    /// The Caskroom folder when this Overterm, the one running, was
    /// installed by the cask.
    package var homebrewCask: String? {
        if let caskroomOverride { return caskroomOverride }
        guard !AppEnvironment.isIsolated, let caskroom = Self.caskroom(exists: { FileManager.default.fileExists(atPath: $0) }) else {
            return nil
        }
        let bundle = Bundle.main.bundleURL
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        let paths = [bundle.standardizedFileURL.path, bundle.resolvingSymlinksInPath().path]
        return paths.contains { Self.isCaskApp($0, caskroom: caskroom, home: home) } ? caskroom : nil
    }

    /// Once a day at launch, when Settings allows it; quiet unless newer.
    package func checkIfDue(defaults: UserDefaults = AppEnvironment.defaults, now: Date = Date()) {
        guard Settings.shared.checkForUpdates, !AppEnvironment.isIsolated else { return }
        let key = FirstRun.lastUpdateCheckKey
        if let last = defaults.object(forKey: key) as? Date, now.timeIntervalSince(last) < 24 * 3600 { return }
        defaults.set(now, forKey: key)
        Task { await check() }
    }

    // MARK: What's new (SET-G2, onboarding 7.9)

    /// The version whose chip was opened or put away, in the app's own
    /// defaults (onboarding 7.10): never offered again for it.
    package static let whatsNewSeenKey = "onboarding.whatsNewSeen"
    /// The version an update came from, written on the update's launch and
    /// kept: the chip waits through later launches of the same version
    /// until it is opened or put away, and About lists every version since
    /// it. "" for an update from a version before the keys (none known).
    package static let whatsNewFromKey = "onboarding.whatsNewFrom"

    /// This version, on the first launch after an update: the strip's
    /// "What's new in …" chip, until it is opened or put away.
    @Published package private(set) var whatsNew: String?
    /// The version that ran before this launch, when it was an update with
    /// one remembered: Settings ▸ About lists every version's entry after it.
    /// nil otherwise — About then lists only this version's.
    @Published package private(set) var updatedFrom: String?
    /// The changelog this launch was decided by: the bundled one, or a
    /// scenario's. nil until `noteLaunch` — About then reads the bundled one.
    private var changelog: String?

    /// After the window shows, with what `FirstRun` decided: the chip after
    /// an update, with `updates.whatsNew` on, for a version not seen yet
    /// whose changelog has lines since the version it came from. That
    /// version is kept (`whatsNewFromKey`), so a chip neither opened nor
    /// put away is there again at the next launch, which is `.same`.
    package func noteLaunch(
        _ launch: FirstRun.Launch, changelog: String? = nil, enabled: Bool? = nil, defaults: UserDefaults = AppEnvironment.defaults
    ) {
        let text = changelog ?? Changelog.bundled
        self.changelog = text
        let seen = defaults.string(forKey: Self.whatsNewSeenKey)
        let from = Self.pendingFrom(launch: launch, remembered: defaults.string(forKey: Self.whatsNewFromKey), seen: seen, current: currentVersion)
        if let from {
            defaults.set(from, forKey: Self.whatsNewFromKey)
        } else {
            defaults.removeObject(forKey: Self.whatsNewFromKey)
        }
        updatedFrom = from.flatMap { $0.isEmpty ? nil : $0 }
        whatsNew = Self.whatsNew(
            from: from, seen: seen, changelog: text, current: currentVersion, enabled: enabled ?? Settings.shared.whatsNewAfterUpdate)
    }

    /// The chip opened or put away: not offered again for this version.
    package func dismissWhatsNew(defaults: UserDefaults = AppEnvironment.defaults) {
        guard let version = whatsNew else { return }
        defaults.set(version, forKey: Self.whatsNewSeenKey)
        whatsNew = nil
    }

    /// What About lists under "What's new": every version's entry after the
    /// one run before this launch, through this one — the versions skipped
    /// too —; this one's alone when none is remembered.
    package var changes: [Changelog.Entry] {
        guard let text = changelog ?? Changelog.bundled else { return [] }
        return Changelog.entries(after: updatedFrom, through: currentVersion, in: text)
    }

    /// `current` when the chip is due: an update, the setting on, `current`
    /// not seen yet, and the changelog has lines for a version after the
    /// last run (only `current`'s when none is remembered — `from` nil).
    /// nil on a fresh install, the same version again, or an older one run
    /// after a newer. Pure.
    package nonisolated static func whatsNew(launch: FirstRun.Launch, seen: String?, changelog: String?, current: String, enabled: Bool) -> String? {
        whatsNew(from: pendingFrom(launch: launch, remembered: nil, seen: seen), seen: seen, changelog: changelog, current: current, enabled: enabled)
    }

    /// The same from the version the update came from, as `pendingFrom`
    /// keeps it: nil, no update known; "", one from before the keys. Pure.
    package nonisolated static func whatsNew(from: String?, seen: String?, changelog: String?, current: String, enabled: Bool) -> String? {
        guard enabled, let from, seen != current, let changelog else { return nil }
        return Changelog.entries(after: from.isEmpty ? nil : from, through: current, in: changelog).isEmpty ? nil : current
    }

    /// The version this launch's update came from, as it is kept
    /// (`whatsNewFromKey`): an update's own (`""` when none is known); the
    /// one `remembered` on a later launch of the same version; nothing on a
    /// fresh install. An update over one whose chip was never opened nor
    /// put away (`seen` isn't the version it came from) keeps the older
    /// version, so the versions skipped since are listed too — only going
    /// forward: an older version run after a newer (`current` before `from`)
    /// keeps the update's own, which lists nothing. Pure.
    package nonisolated static func pendingFrom(launch: FirstRun.Launch, remembered: String?, seen: String?, current: String? = nil) -> String? {
        switch launch {
        case .fresh: return nil
        case .same: return remembered
        case .upgraded(let from):
            guard let from else { return "" }
            let forward = current.map { current in isNewer(current, than: from) } ?? true
            if forward, let remembered, !remembered.isEmpty, seen != from, isNewer(from, than: remembered) { return remembered }
            return from
        }
    }

    /// The release's DMG into ~/Downloads (through gh: the repository is
    /// private), then opened — Finder mounts it; the app goes to Applications.
    package func download(_ release: Release, into folder: URL = FileManager.default.urls(for: .downloadsDirectory, in: .userDomainMask)[0]) async {
        state = .downloading(release)
        do {
            _ = try await GitHub.run(
                ["release", "download", "v\(release.version)", "-R", Self.repository, "-p", "*.dmg", "-D", folder.path, "--clobber"],
                in: FileManager.default.homeDirectoryForCurrentUser, timeout: nil)
            let dmg = folder.appendingPathComponent(release.dmgName ?? "Overterm-\(release.version).dmg")
            state = .downloaded(dmg)
            if !AppEnvironment.isIsolated { NSWorkspace.shared.open(dmg) }
        } catch {
            // As a check's: gh gone or signed out since is said beside the
            // switch, once, not in red too.
            ghProblem = Self.ghProblem(for: error)
            state = .failed(error.localizedDescription)
        }
    }

    // MARK: Pure

    /// `gh api …/releases/latest`: tag_name "v1.2.3", html_url, assets[].name.
    package nonisolated static func parse(latest data: Data) throws -> Release {
        struct Asset: Decodable { let name: String }
        struct Latest: Decodable {
            let tag_name: String
            let html_url: String?
            let assets: [Asset]?
        }
        let latest = try JSONDecoder().decode(Latest.self, from: data)
        let version = latest.tag_name.hasPrefix("v") ? String(latest.tag_name.dropFirst()) : latest.tag_name
        return Release(
            version: version, url: latest.html_url.flatMap(URL.init), dmgName: latest.assets?.first { $0.name.hasSuffix(".dmg") }?.name)
    }

    /// SemVer's MAJOR.MINOR.PATCH, compared as numbers (1.10.0 > 1.9.0).
    package nonisolated static func isNewer(_ candidate: String, than current: String) -> Bool {
        func parts(_ version: String) -> [Int] {
            version.split(separator: ".").prefix(3).map { Int($0.prefix { $0.isNumber }) ?? 0 } + [0, 0, 0]
        }
        let a = parts(candidate), b = parts(current)
        for i in 0..<3 where a[i] != b[i] { return a[i] > b[i] }
        return false
    }
}

/// CHANGELOG.md, bundled in the app (make-app.sh copies it).
package enum Changelog {
    package static var bundled: String? {
        Bundle.main.url(forResource: "CHANGELOG", withExtension: "md").flatMap { try? String(contentsOf: $0, encoding: .utf8) }
    }

    /// A version's lines: "## 1.14.0 — 2026-09-26" up to the next heading.
    package static func entry(for version: String, in text: String) -> [String] {
        var lines: [String] = []
        var inside = false
        for line in text.components(separatedBy: "\n") {
            if line.hasPrefix("## ") {
                if inside { break }
                inside = line.dropFirst(3).split(separator: " ").first.map(String.init) == version
                continue
            }
            if inside, line.hasPrefix("- ") { lines.append(String(line.dropFirst(2))) }
        }
        return lines
    }

    /// One version's lines.
    package struct Entry: Equatable, Sendable {
        package let version: String
        package let lines: [String]

        package init(version: String, lines: [String]) {
            self.version = version
            self.lines = lines
        }
    }

    /// Every version's lines after `last` through `current`, newest first,
    /// as the file has them — the versions an update skipped too. Versions
    /// compare as numbers, so a `last` the file doesn't name still counts;
    /// a version with no lines is left out. Only `current`'s when `last` is
    /// nil. Where `current` is the older one, nothing.
    package static func entries(after last: String?, through current: String, in text: String) -> [Entry] {
        guard let last else {
            let lines = entry(for: current, in: text)
            return lines.isEmpty ? [] : [Entry(version: current, lines: lines)]
        }
        var found: [Entry] = []
        var version: String?
        var lines: [String] = []
        func close() {
            guard let version, !lines.isEmpty, UpdateChecker.isNewer(version, than: last), !UpdateChecker.isNewer(version, than: current) else { return }
            found.append(Entry(version: version, lines: lines))
        }
        for line in text.components(separatedBy: "\n") {
            if line.hasPrefix("## ") {
                close()
                version = line.dropFirst(3).split(separator: " ").first.map(String.init)
                lines = []
                continue
            }
            if version != nil, line.hasPrefix("- ") { lines.append(String(line.dropFirst(2))) }
        }
        close()
        return found
    }

    /// Where About's "What's new" begins: Settings opens scrolled to it.
    package static let whatsNewAnchor = "about.whatsNew"
}
