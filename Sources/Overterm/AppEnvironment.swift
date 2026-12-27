import Foundation

/// Where Overterm keeps its state, and whether this run must keep its hands
/// off the real state.
///
/// An isolated run — the end-to-end tests (`OVERTERM_E2E`) or the layout
/// dump (`OVERTERM_DUMP_LAYOUT`) — shares the bundle id, and so the real
/// app's defaults, with the user's Overterm. It gets its own defaults suite
/// (wiped at launch), its own support directory, no notifications, no
/// focus stealing, no saved divider positions and no saved window frame
/// (macOS keeps it in the standard defaults: the window opens at a fixed
/// frame instead, `TerminalWindowController.placeIsolatedWindow`).
package enum AppEnvironment {
    package static let env = ProcessInfo.processInfo.environment

    /// The app's bundle id (Scripts/make-app.sh writes the same one): its
    /// defaults domain, log subsystem, caches folder, pasteboards.
    package static let bundleIdentifier = "io.github.overcraft-hq.overterm"
    /// The ids it has had, newest first; settings are carried over from the
    /// newest one that has any, once. It was Terminus until 2026-10-14, and
    /// published under another name again before 2026-09-26.
    package static let formerBundleIdentifiers = ["io.github.terminus-app.terminus", "ai.promptrails.terminus"]
    private static let migratedKey = "migratedFromFormerBundleIdentifier"

    /// The end-to-end scenario to run, if any.
    package static let e2eScenario = env["OVERTERM_E2E"]

    /// The unit tests too: `Settings.shared` read the user's settings.json
    /// in them, so a test passed or failed by what the person running it had
    /// switched off (Browser off: twelve of BrowserMCPTests failed).
    package static let isUnderTest = env["XCTestConfigurationFilePath"] != nil || NSClassFromString("XCTestCase") != nil

    package static let isIsolated = e2eScenario != nil || env["OVERTERM_DUMP_LAYOUT"] != nil || isUnderTest

    /// What the browser's per-checkout stores' identifiers are made from
    /// (`BrowserDataStores`, BROW-G8): an isolated run's are its own, this
    /// run's alone, never the user's.
    package static let browserDataStoreNamespace: String = isIsolated ? "isolated-\(UUID().uuidString)" : "user"

    /// session.json and snippets.json live here. OVERTERM_SUPPORT_DIR
    /// overrides (a test hands in a prepared session); an isolated run
    /// without it gets a fresh temporary directory.
    package static let supportDirectory: URL = {
        if let dir = env["OVERTERM_SUPPORT_DIR"] { return URL(fileURLWithPath: dir, isDirectory: true) }
        if isIsolated {
            // A unit test process removes its own at exit: run in parallel,
            // there is one a test. The app's isolated runs remove theirs as
            // they end (TerminalWindowController, E2ERunner).
            if isUnderTest, e2eScenario == nil { atexit { AppEnvironment.removeOwnSupportDirectory() } }
            return FileManager.default.temporaryDirectory.appendingPathComponent("overterm-isolated-\(UUID().uuidString)", isDirectory: true)
        }
        let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        let ours = support.appendingPathComponent("Overterm", isDirectory: true)
        // It was named after the app, and the app has been renamed: the
        // session, the snippets, the settings and the command history move
        // with the name — once, and only where nothing of ours is yet.
        let former = support.appendingPathComponent("Terminus", isDirectory: true)
        if !FileManager.default.fileExists(atPath: ours.path), FileManager.default.fileExists(atPath: former.path) {
            try? FileManager.default.moveItem(at: former, to: ours)
        }
        return ours
    }()

    /// Whether the support directory is this run's own temporary one, to
    /// remove at its end — not one a test handed in.
    package static var ownsSupportDirectory: Bool { isIsolated && env["OVERTERM_SUPPORT_DIR"] == nil }

    private static func removeOwnSupportDirectory() {
        guard ownsSupportDirectory else { return }
        try? FileManager.default.removeItem(at: supportDirectory)
    }

    /// Files dropped onto a terminal as promises (Photos, Safari, the
    /// screenshot thumbnail write theirs only when asked) land here, a
    /// folder per drop. The caches, where macOS may clear them in time; an
    /// isolated run keeps them in its own support directory.
    package static let dropsDirectory: URL = {
        if isIsolated || env["OVERTERM_SUPPORT_DIR"] != nil {
            return supportDirectory.appendingPathComponent("Drops", isDirectory: true)
        }
        return FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("\(bundleIdentifier)/Drops", isDirectory: true)
    }()

    /// Screenshots taken with a pane's camera button (the browser's, the
    /// simulator's): files to drag out, kept until the app quits
    /// (`PaneScreenshot.removeAll`, at the end of the run). This run's own
    /// folder in the temporary directory, so two Overterms never remove
    /// each other's; an isolated run keeps them in its support directory.
    package static let screenshotsDirectory: URL = {
        if isIsolated || env["OVERTERM_SUPPORT_DIR"] != nil {
            return supportDirectory.appendingPathComponent("Screenshots", isDirectory: true)
        }
        return FileManager.default.temporaryDirectory
            .appendingPathComponent("\(bundleIdentifier).screenshots-\(getpid())", isDirectory: true)
    }()

    /// Where a stored 3D file is copied to be read from, a folder each, gone
    /// again once it was: this run's own, as the screenshots'.
    package static let modelCopiesDirectory: URL = {
        if isIsolated || env["OVERTERM_SUPPORT_DIR"] != nil {
            return supportDirectory.appendingPathComponent("Models", isDirectory: true)
        }
        return FileManager.default.temporaryDirectory
            .appendingPathComponent("\(bundleIdentifier).models-\(getpid())", isDirectory: true)
    }()

    /// The consoles of database connections that aren't saved, removed at
    /// quit: this run's own folder, as the screenshots'.
    package static let runConsolesDirectory: URL = {
        if isIsolated || env["OVERTERM_SUPPORT_DIR"] != nil {
            return supportDirectory.appendingPathComponent("RunConsoles", isDirectory: true)
        }
        return FileManager.default.temporaryDirectory
            .appendingPathComponent("\(bundleIdentifier).consoles-\(getpid())", isDirectory: true)
    }()

    /// Where the browser's downloads go (browser plan, Stage 2): the
    /// person's Downloads folder; an isolated run's own folder instead.
    package static let downloadsDirectory: URL = {
        if isIsolated { return supportDirectory.appendingPathComponent("Downloads", isDirectory: true) }
        return FileManager.default.urls(for: .downloadsDirectory, in: .userDomainMask).first
            ?? FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Downloads", isDirectory: true)
    }()

    /// Claude Code's session transcripts: ~/.claude/projects, or
    /// $CLAUDE_CONFIG_DIR/projects. An isolated run gets an empty one of its
    /// own — the changes pane reads transcripts, and a scenario must never
    /// read the user's — until a scenario points ClaudeUsageReader at the
    /// transcripts it wrote.
    package static let claudeProjectsDirectory: URL = {
        if isIsolated { return supportDirectory.appendingPathComponent("claude-projects", isDirectory: true) }
        if let dir = env["CLAUDE_CONFIG_DIR"] { return URL(fileURLWithPath: dir).appendingPathComponent("projects") }
        return FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".claude/projects")
    }()

    /// Where Claude Code says which conversation each of its processes
    /// has: `<pid>.json` with its `sessionId` — ~/.claude/sessions, or
    /// $CLAUDE_CONFIG_DIR/sessions. An isolated run reads one of its own.
    package static let claudeProcessSessionsDirectory: URL = {
        if isIsolated { return supportDirectory.appendingPathComponent("claude-sessions", isDirectory: true) }
        if let dir = env["CLAUDE_CONFIG_DIR"] { return URL(fileURLWithPath: dir).appendingPathComponent("sessions") }
        return FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".claude/sessions")
    }()

    /// The themes bundled with the app: Ghostty's own, and the rest of
    /// iTerm2-Color-Schemes beside them (Scripts/fetch-themes.sh). Ghostty
    /// resolves `theme = "<name>"` here itself; Settings ▸ Themes reads the
    /// files to draw each one.
    package static var bundledThemesDirectory: URL? {
        Bundle.main.resourceURL?.appendingPathComponent("ghostty/themes", isDirectory: true)
    }

    /// The user's own themes, where Ghostty looks for them too. An isolated
    /// run has an empty one of its own: a scenario must not depend on what
    /// the user has put there, nor write a theme into it.
    package static var userThemesDirectory: URL? {
        if isIsolated { return supportDirectory.appendingPathComponent("ghostty-themes", isDirectory: true) }
        if let config = env["XDG_CONFIG_HOME"], !config.isEmpty {
            return URL(fileURLWithPath: config, isDirectory: true).appendingPathComponent("ghostty/themes", isDirectory: true)
        }
        return FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".config/ghostty/themes", isDirectory: true)
    }

    /// The user's own Ghostty config file, if there is one: it applies in
    /// Overterm as it is, which ⌘K's first tip says (onboarding T3). The
    /// first of `ghosttyConfigFiles` that is there — XDG's, then macOS's
    /// Application Support ones. Only its existence is looked at. None in
    /// an isolated run — a scenario must not depend on what the user has.
    package static var ghosttyConfigFile: URL? {
        ghosttyConfigFiles.first { file in FileManager.default.fileExists(atPath: file.path) }
    }

    /// The Ghostty config Settings opens ("Open Your Ghostty Config") and
    /// makes only on Create: the first of `ghosttyConfigFiles` that is
    /// there, else XDG's `ghostty/config`. An isolated run's is a file in
    /// its own support folder — never the user's, opened or made.
    package static var editableGhosttyConfig: URL {
        if isIsolated { return supportDirectory.appendingPathComponent("ghostty-config/config") }
        return ghosttyConfigFile ?? ghosttyConfigFiles.first
            ?? FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".config/ghostty/config")
    }

    /// Every file libghostty loads by default (`ghostty_config_load_default_files`),
    /// whether or not it is there: XDG's `ghostty/config` and `config.ghostty`,
    /// then macOS's Application Support ones. What a fresh install reads to
    /// leave a theme the person chose in Ghostty alone (`FreshInstall`). None
    /// in an isolated run — a scenario must not depend on what the user has.
    package static var ghosttyConfigFiles: [URL] {
        guard !isIsolated else { return [] }
        let home = FileManager.default.homeDirectoryForCurrentUser
        let base: URL
        if let config = env["XDG_CONFIG_HOME"], !config.isEmpty {
            base = URL(fileURLWithPath: config, isDirectory: true)
        } else {
            base = home.appendingPathComponent(".config", isDirectory: true)
        }
        let support = home.appendingPathComponent("Library/Application Support/com.mitchellh.ghostty", isDirectory: true)
        return ["config", "config.ghostty"].map { name in base.appendingPathComponent("ghostty/" + name) }
            + ["config", "config.ghostty"].map { name in support.appendingPathComponent(name) }
    }

    /// Claude Code's other config folders on this Mac, beside the one above:
    /// `CLAUDE_CONFIG_DIR` points one launch at another folder — an alias
    /// per account, `~/.claude-work` — and a GUI app never sees that
    /// variable. Each `~/.claude-*` folder with sessions in it counts. None
    /// in an isolated run.
    package static var otherClaudeConfigDirectories: [URL] {
        guard !isIsolated else { return [] }
        let home = FileManager.default.homeDirectoryForCurrentUser
        // ~/.claude too: the main folder is CLAUDE_CONFIG_DIR's when it is set.
        var found: [URL] = [home.appendingPathComponent(".claude", isDirectory: true)]
        if let dir = env["CLAUDE_CONFIG_DIR"] { found.append(URL(fileURLWithPath: dir, isDirectory: true)) }
        let names = (try? FileManager.default.contentsOfDirectory(atPath: home.path)) ?? []
        for name in names.sorted() where name.hasPrefix(".claude-") || name.hasPrefix(".claude.") {
            let dir = home.appendingPathComponent(name, isDirectory: true)
            var folder: ObjCBool = false
            if FileManager.default.fileExists(atPath: dir.appendingPathComponent("projects").path, isDirectory: &folder), folder.boolValue {
                found.append(dir)
            }
        }
        let main = claudeProjectsDirectory.resolvingSymlinksInPath().path
        var seen = Set<String>()
        return found.filter { dir in
            let projects = dir.appendingPathComponent("projects").resolvingSymlinksInPath().path
            return projects != main && FileManager.default.fileExists(atPath: projects) && seen.insert(projects).inserted
        }
    }

    /// A config folder's state file: `~/.claude`'s lives beside it, as
    /// `~/.claude.json`; any other folder keeps its own inside.
    package static func claudeConfigFile(of directory: URL) -> URL {
        let home = FileManager.default.homeDirectoryForCurrentUser
        if directory.standardizedFileURL.path == home.appendingPathComponent(".claude").standardizedFileURL.path {
            return home.appendingPathComponent(".claude.json")
        }
        return directory.appendingPathComponent(".claude.json")
    }

    /// Claude Code's own state file, where it caches what the API told it
    /// about your limits (Settings ▸ Usage reads it; nobody writes it).
    /// An isolated run points at its own, so a scenario never reads the
    /// developer's real quota.
    package static var claudeConfigFile: URL {
        if isIsolated { return supportDirectory.appendingPathComponent("claude.json") }
        if let dir = env["CLAUDE_CONFIG_DIR"] { return URL(fileURLWithPath: dir).appendingPathComponent(".claude.json") }
        return FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".claude.json")
    }

    /// Whether this process is a unit test's (`isUnderTest`): isolated too,
    /// its support folder a temporary one.
    package static var isUnitTest: Bool { isUnderTest }

    /// Whether the person's own git configuration and `gh` login are out of
    /// bounds: a unit test (`Git.run`, `GitHub.executable`). Not a
    /// scenario's app, which may have XCTest's variables from its harness.
    package static let guardsGit = isUnderTest && e2eScenario == nil

    /// Whether the user's own kubeconfig is out of bounds: an isolated run
    /// or a unit test. This Mac's current context is production.
    package static var guardsKubeconfig: Bool { isIsolated || isUnitTest }

    /// Whether Terraform must keep off the user's own — their terraform,
    /// shell environment, credentials, CLI config, plugin cache: an
    /// isolated run or a unit test (analysis 4.5, 5.13 rule 8). Terraform
    /// changes real infrastructure.
    package static var guardsTerraform: Bool { isIsolated || isUnitTest }

    /// Whether Activity's signal path keeps to this run's own processes: an
    /// isolated run or a unit test (docs/design/activity/analysis.md, 6.10
    /// step 11, 9.9). `ProcessSignals` then changes only what the run
    /// registered as its own child (`ActivitySignalGate`) or what runs
    /// under a `login` its own panes spawned — never the person's real
    /// processes during `make e2e` or `make test`.
    package static var guardsSignals: Bool { isIsolated || isUnitTest }

    /// Whether Activity ▸ Disk's Move to Trash keeps to this run's own
    /// folders (docs/design/disk/analysis.md, 6.8, `DiskGate`): an isolated
    /// run or a unit test moves only what is under `diskHome` or the
    /// support directory, and into `diskTrashDirectory`, never the person's
    /// Trash.
    package static var guardsDisk: Bool { isIsolated || isUnitTest }

    /// The Trash of a guarded run (`guardsDisk`): a folder of its own.
    package static var diskTrashDirectory: URL { supportDirectory.appendingPathComponent("DiskTrash", isDirectory: true) }

    /// The user's LaunchAgents folder, whose plists name a launchd job by
    /// the program it runs (docs/design/activity/analysis.md, 6.8 rule 8;
    /// `LaunchdJobs`): none in an isolated run or a unit test (9.9) — a
    /// test hands its own fixtures to `LaunchdJobs.agents(in:)`.
    package static var launchAgentsDirectory: URL? {
        guard !isIsolated, !isUnitTest else { return nil }
        return FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent("Library/LaunchAgents", isDirectory: true)
    }

    /// The folders whose plists name launchd's socket-activated jobs
    /// (`LaunchdSockets`, 6.8 rule 9): the system's and the user's
    /// LaunchAgents; in an isolated run or a unit test only a test's own
    /// (`LaunchdSockets.standIn`), else none (9.9).
    package static var launchdSocketFolders: [LaunchdSockets.Folder] {
        guard !isIsolated, !isUnitTest else { return LaunchdSockets.standIn ?? [] }
        return LaunchdSockets.defaultFolders(home: FileManager.default.homeDirectoryForCurrentUser)
    }

    /// The terraform Overterm runs: guarded, `OVERTERM_TERRAFORM`'s (a
    /// scenario's recording wrapper) when it is an absolute path to an
    /// executable, else none; else the user's, searched for by
    /// `TerraformCLI` — the variable ignored there.
    package static var terraformBinary: TerraformGuards.Binary {
        TerraformGuards.binary(variable: env["OVERTERM_TERRAFORM"], guarded: guardsTerraform)
    }

    /// The credential variables, by name, a scenario run refuses to start
    /// with (`AppDelegate`, before any pane): its panes would inherit them
    /// (analysis 4.5). Empty outside a scenario.
    package static var terraformRefusedCredentials: [String] {
        TerraformGuards.refusedCredentials(scenario: e2eScenario, environment: env)
    }

    /// Terraform's folder of Overterm's: the plugin cache Overterm offers
    /// its own runs, and the scratch HOME validate, agents' reads and
    /// terraform-ls get. The caches — `~/Library/Caches/<bundle id>/Terraform`;
    /// a guarded run's own support directory, so a scenario never writes
    /// provider executables into the real cache.
    package static let terraformDirectory: URL = {
        if guardsTerraform { return supportDirectory.appendingPathComponent("Terraform", isDirectory: true) }
        return FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("\(bundleIdentifier)/Terraform", isDirectory: true)
    }()

    /// `TF_PLUGIN_CACHE_DIR` for Overterm's own runs, when the person took
    /// the offer (analysis 4.13). Never `~/.terraformrc`'s.
    package static var terraformCacheDirectory: URL { terraformDirectory.appendingPathComponent("plugins", isDirectory: true) }

    /// A HOME and a CLI config with nothing of the user's in them
    /// (`TerraformGuards.prepareScratch`): every guarded run's, and in the
    /// user's app validate's and terraform-ls's HOME.
    package static var terraformScratchDirectory: URL { terraformDirectory.appendingPathComponent("scratch", isDirectory: true) }

    /// Where the per-process plan folder goes (`$TMPDIR/ot-tf-<uid>-<pid>`,
    /// analysis 4.4): the temporary directory, never the support folder; a
    /// guarded run's under its own support directory, so a scenario never
    /// touches the user's app's runs — nor its sweep the scenario's.
    package static var terraformRunsBase: URL {
        if guardsTerraform { return supportDirectory.appendingPathComponent("terraform-runs", isDirectory: true) }
        return FileManager.default.temporaryDirectory
    }

    /// `TerraformRootStore`'s file: var files and workspaces chosen per
    /// checkout and root, and the states marked production — names
    /// only, never a value. In the support directory, an isolated run's own.
    package static var terraformRootsFile: URL { supportDirectory.appendingPathComponent("terraform-roots.json") }

    /// What an apply printed whose state could be saved nowhere else
    /// (`TerraformUnsavedState`): the person's to delete.
    package static var terraformUnsavedDirectory: URL { supportDirectory.appendingPathComponent("Terraform Unsaved States", isDirectory: true) }

    /// The pull request inbox's "last looked": each pull request's id and
    /// the `updatedAt` it had when looked at — nothing of its content
    /// (`PullRequestInboxSeen`). In the support directory, an isolated run's own.
    package static var pullRequestInboxFile: URL { supportDirectory.appendingPathComponent("pull-request-inbox.json") }

    /// `APIEnvironmentMarks`' file: the API environments marked production
    /// by hand, by collection and environment name (API-G1) — never in the
    /// collection, whose files are Bruno's. In the support directory, an
    /// isolated run's own.
    package static var apiEnvironmentsFile: URL { supportDirectory.appendingPathComponent("api-environments.json") }

    /// `APIEnvironmentOverrides`' file: an environment's variables given
    /// another value in one checkout (API-N5) — a worktree's server on its
    /// own port — never in the collection's files.
    package static var apiOverridesFile: URL { supportDirectory.appendingPathComponent("api-overrides.json") }

    /// `MCPSavedCalls`' file: the MCP inspector's named tool calls, by
    /// server (API-N10); a secret argument's value in the keychain.
    package static var mcpCallsFile: URL { supportDirectory.appendingPathComponent("API/MCPCalls.json") }

    /// `TaskSetupStore`'s file: each repository's New Task setup — the
    /// untracked files copied into a new worktree, by path only, and the
    /// command typed in its tab (D-7 (a): never in the repository). In the
    /// support directory, an isolated run's own.
    package static var taskSetupsFile: URL { supportDirectory.appendingPathComponent("task-setups.json") }

    /// `TaskPortReservations`' file: the port block each New Task checkout
    /// holds (ACT-N1) — its folder, its ports, the variables named. In the
    /// support directory, an isolated run's own.
    package static var taskPortsFile: URL { supportDirectory.appendingPathComponent("task-ports.json") }

    /// `TaskPresetStore`'s file: each repository's named New Task presets
    /// (GIT-N10) — From, agent and arguments, copies, setup command, stack,
    /// context, the task's text, layout. Never in the repository. In the
    /// support directory, an isolated run's own.
    package static var taskPresetsFile: URL { supportDirectory.appendingPathComponent("task-presets.json") }

    /// `TaskRecords`' file: each New Task's record (ERA-N1) — its text,
    /// branch, worktree, agent, conversation and pull request, one a
    /// worktree — so a task outlives its tab. Never in the repository. In
    /// the support directory, an isolated run's own.
    package static var taskRecordsFile: URL { supportDirectory.appendingPathComponent("tasks.json") }

    /// `SavedLayouts`' file: the layouts saved from an island (TERM-N2) —
    /// tabs, panes, folders relative to the checkout, agents, startup
    /// commands. Never in a repository. In the support directory, an
    /// isolated run's own.
    package static var layoutsFile: URL { supportDirectory.appendingPathComponent("layouts.json") }

    /// `WorkingSetStore`'s file: each checkout's working set (FLOW-N5) —
    /// pages, API environment, database, compose project. An isolated
    /// run's own.
    package static var workingSetsFile: URL { supportDirectory.appendingPathComponent("working-sets.json") }

    /// `BrowserAddressStore`'s file: the browser's pinned addresses, the
    /// ones visited lately and the pages closed lately (browser Stage 4) —
    /// never a Private Page's. In the support directory, an isolated run's own.
    package static var browserAddressesFile: URL { supportDirectory.appendingPathComponent("browser-addresses.json") }
    /// The browser's history (`BrowserHistoryStore`): SQLite, 0600.
    package static var browserHistoryFile: URL { supportDirectory.appendingPathComponent("BrowserHistory.sqlite") }
    /// `BrowserSitePermissionStore`'s file: each profile's decisions per
    /// site — camera, microphone, screen, notifications, location. 0600, an
    /// isolated run's own.
    /// Where Settings ▸ Browser ▸ Import looks for other browsers' data
    /// (`BrowserImport.Source.root`): the person's home — in an isolated run
    /// or a unit test a folder of the run's own, so no test ever reads a
    /// real browser's profile.
    package static var browserImportHome: URL {
        isIsolated ? supportDirectory.appendingPathComponent("import-home", isDirectory: true) : FileManager.default.homeDirectoryForCurrentUser
    }
    package static var browserSitePermissionsFile: URL { supportDirectory.appendingPathComponent("browser-site-permissions.json") }
    /// The browser's saved logins' index (`BrowserLogins`): each login's
    /// site, name and profile, and the never-save sites — 0600, never a
    /// password (those are the keychain's alone).
    package static var browserLoginsFile: URL { supportDirectory.appendingPathComponent("browser-logins.json") }

    /// `RecentFilesStore`'s file: each checkout's files last shown in the
    /// editor (EDIT-N3), paths relative to the checkout. In the support
    /// directory, an isolated run's own.
    package static var recentFilesFile: URL { supportDirectory.appendingPathComponent("recent-files.json") }

    /// The clipboard history's SQLite file (`ClipboardStore`), 0600 in a
    /// 0700 folder, made only once `clipboard.history` is on. In the
    /// support directory, an isolated run's own.
    package static var clipboardHistoryFile: URL { supportDirectory.appendingPathComponent("Clipboard/history.sqlite") }

    /// The home Activity's Disk reads (its caches, Big Files' first
    /// folder, Downloads' old installers): the person's; an isolated run's
    /// or a unit test's own folder in its support directory, which a
    /// scenario fills — never the user's home.
    package static var diskHome: URL {
        if isIsolated || isUnitTest { return supportDirectory.appendingPathComponent("DiskHome", isDirectory: true) }
        return FileManager.default.homeDirectoryForCurrentUser
    }

    /// Where Folders keeps its earlier scans — sizes and relative paths
    /// only — to say what grew, for a folder inside a known checkout only
    /// (D-14; any other is compared in memory, for the session), and What
    /// Grew its checkpoints (`checkpoints.json`: bytes by checkout and
    /// class, tool and agent — no folder's name below a class). In the
    /// support directory, an isolated run's own.
    package static var diskScansDirectory: URL { supportDirectory.appendingPathComponent("Disk", isDirectory: true) }

    /// Whether the user configures Terraform's CLI themselves, so the
    /// plugin cache isn't offered: `~/.terraformrc` checked for existence,
    /// never opened. A guarded run never looks.
    package static func terraformUserConfiguresCLI(shell: [String: String]) -> Bool {
        TerraformGuards.userConfiguresCLI(
            environment: shell, home: FileManager.default.homeDirectoryForCurrentUser, guarded: guardsTerraform,
            exists: { FileManager.default.fileExists(atPath: $0) })
    }

    /// Codex's rollouts: ~/.codex/sessions, or $CODEX_HOME/sessions. Every
    /// turn ends with the quota the server reported.
    package static var codexSessionsDirectory: URL {
        if isIsolated { return supportDirectory.appendingPathComponent("codex-sessions", isDirectory: true) }
        if let dir = env["CODEX_HOME"] { return URL(fileURLWithPath: dir).appendingPathComponent("sessions", isDirectory: true) }
        return FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".codex/sessions", isDirectory: true)
    }

    /// An isolated run's suite is a file in its own support directory (a
    /// suite named by an absolute path is that plist), not a name in
    /// ~/Library/Preferences. cfprefsd shares a named suite between
    /// processes: with one name for every isolated run, each test process
    /// `swift test --parallel` starts wiped the others' values mid-test (an
    /// environment picked, then read back as none: APIMCPTests' "Undefined
    /// variables"). Named one a process instead, each left an empty plist
    /// behind in ~/Library/Preferences — cfprefsd writes it after a removed
    /// domain, after the process is gone; this one goes with its directory.
    private static var isolatedSuite: String { supportDirectory.appendingPathComponent("isolated-defaults").path }

    /// UserDefaults.standard, or a throwaway suite for an isolated run,
    /// wiped at launch.
    package nonisolated(unsafe) static let defaults: UserDefaults = {
        guard isIsolated else { return .standard }
        try? FileManager.default.createDirectory(at: supportDirectory, withIntermediateDirectories: true)
        guard let suite = UserDefaults(suiteName: isolatedSuite) else { return .standard }
        suite.removePersistentDomain(forName: isolatedSuite)
        return suite
    }()

    /// Once, on the first launch under the new bundle id: the old id's
    /// settings (window frame, divider positions, panels, the app files
    /// open in) are copied over. Before the window is built — it reads them.
    /// Privacy grants belong to the id and are asked for again; the session
    /// and snippets live in Application Support/Overterm and never moved.
    package static func carryOverFormerDefaults() {
        guard !isIsolated, !defaults.bool(forKey: migratedKey) else { return }
        for id in formerBundleIdentifiers {
            let former = UserDefaults.standard.persistentDomain(forName: id) ?? [:]
            guard !former.isEmpty else { continue }
            carryOver(former, into: defaults)
            break
        }
        defaults.set(true, forKey: migratedKey)
    }

    /// Copies what `into` doesn't already have: a setting made under the new
    /// id wins over the old one. A key naming the app the window and the
    /// dividers were saved under ("NSWindow Frame TerminusMainWindow") is
    /// renamed with it, or the window opens where it never was.
    package static func carryOver(_ former: [String: Any], into defaults: UserDefaults) {
        for (key, value) in former {
            let key = key.replacingOccurrences(of: "Terminus", with: "Overterm")
            guard defaults.object(forKey: key) == nil else { continue }
            defaults.set(value, forKey: key)
        }
    }
}
