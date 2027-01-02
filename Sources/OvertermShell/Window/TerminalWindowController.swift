import AppKit
import Combine
import GhosttyKit
import SwiftUI
import os

/// One Overterm window: the tab strip in the title bar; below it the
/// collapsible sidebar and the selected tab's terminal. Every tab's
/// TerminalView stays alive in the container (hidden and occluded when not
/// selected) so its pty and scrollback survive tab switches.
@MainActor
package final class TerminalWindowController: NSWindowController, NSWindowDelegate, NSToolbarDelegate {
    package let store = TabStore()
    private let container = NSView()
    /// Each tab's panes, laid out; only the selected tab's is visible.
    private var hosts: [Tab.ID: SplitHostView] = [:]
    package private(set) var tree = FileTreeModel()
    package private(set) var worktrees = WorktreeModel()
    /// Which panel the sidebar shows — the window's, not the view's, so
    /// Overgit can be told when to read git and when to stop.
    package let sidebarPanel = SidebarModel()
    /// Which vault this window's Notes panel shows: the app's, or a checkout's docs (NOTE-N10).
    package let notesVaults = NotesVaultChoice()
    /// The checkout's history, branches, stashes, tags and remotes.
    package let overgit = OvergitModel()
    package let snippets = SnippetStore()
    /// The selected tab's repository's own snippets (EDIT-N6).
    package let repoSnippets = RepoSnippets()
    package private(set) var palette = PaletteModel()
    package private(set) var paletteView: NSView?
    /// What had the keyboard when ⌘K opened: a menu command chosen there
    /// is validated and sent from it, as the menu would (Save, Find…).
    private weak var paletteOpener: NSResponder?
    /// The menu's and the settings' rows, built once a showing — the
    /// palette is rebuilt on every keystroke, and they don't change with it.
    private var paletteFixedRows: [PaletteItem]?
    /// The page's selected row's verbs as ⌘K rows, made once as the palette
    /// opens (a verb's guard may read): ranked again as you type, never
    /// asked for again.
    private var paletteSelectionRows: [PaletteItem]?
    /// ⌘K's Web History rows for the query typed, read off the main thread.
    var paletteWebHistory: [PaletteItem] = []
    package private(set) var tabBarView: NSView?
    private var rightClickMonitor: Any?
    /// The pages' lists' single-letter keys (each page's `ResourceKey`
    /// table — DockerKey, for Docker's).
    package var pageKeys: Any?
    /// What the engine's events say went wrong (DockerAttention).
    package var dockerAttention = DockerAttention()
    /// The last connection a database container or pod was opened in the
    /// Database panel's form with — its password only in an isolated run,
    /// and only while the form shows (the scenarios' check).
    package var databaseDraft: DockerDatabaseGuess.Guess?
    /// Containers' files open in the editor, by their local copy's path.
    package var dockerFileCopies: [String: DockerFileCopy] = [:]
    package var dockerSaveHooked = false
    /// Copies made to be read (a resolved compose config), by path: each
    /// removed when its editor tab closes, or the window does.
    package var dockerReadCopies: Set<String> = []
    private var dragMonitor: Any?
    /// The find bar, over the terminal's top-right corner; shows the
    /// selected terminal's search while it is active.
    package private(set) var searchBar: NSHostingView<AnyView>?
    /// settings.json's security settings changed outside the page, waiting
    /// for Keep or Revert (`Settings.held`); hidden while none is.
    package private(set) var settingsHeldBanner: NSHostingView<SettingsHeldBanner>?
    /// The tip under the title bar (onboarding 7.6, D-3): hidden while no
    /// tip shows (TerminalWindowController+Start).
    package var tipBanner: TipBannerHostingView?
    /// The notice for a tab out of sight that starts waiting while
    /// Overterm is in front (AGT-U9; TerminalWindowController+InAppNotice).
    package let inAppNotice = InAppNoticeModel()
    package var inAppNoticeView: InAppNoticeHostingView?
    /// The first of two keys, held (TerminalWindowController+KeySequence).
    package let keySequence = KeySequenceModel()
    package var keySequenceView: KeySequenceHostingView?
    var keySequenceKeys: Any?
    /// Whether Overterm is in front: a scenario's say (its window is never key).
    package var appIsActive: () -> Bool = { NSApp.isActive }
    /// The welcome sheet while it shows (`Welcome`; TerminalWindowController+Start).
    package var welcomeSheet: NSWindow?
    /// Notifications as macOS said when T1 took its place.
    package let tipModel = TipBannerModel()
    /// What the tip banner hears from NotificationCenter — the app in
    /// front, a sheet, the window key —, removed when the window closes.
    package var tipObservers: [any NSObjectProtocol] = []
    /// What covers the tip's place as `updateTipRoom` worked it out, while
    /// it tells `Start`: a tip placed then is shown or hidden by that, not
    /// by `Settings.held`, which a `$held` sink reads before it changes.
    var tipRoomBlocked: Bool?
    private var searchSubscription: AnyCancellable?
    /// The ⌘F overlay over the terminal (terminal + files + contents).
    package let spotlight = SpotlightModel()
    /// ⌘F's results kept open in the right slot (EDIT-N8).
    package let searchResults = SearchResultsModel()
    package private(set) var spotlightView: NSView?
    /// This window wants the census's light tick for its tabs: it is on
    /// screen (`updateLightTick`, TerminalWindowController+Activity).
    package var lightTickWanted = false
    /// A scenario's say over whether the window counts as on screen for
    /// the light tick; nil follows the window.
    package var lightTickVisibility: Bool?
    /// Each tab's agent's folder as the light tick last decided it against
    /// the tab's shell: the folder, the shell's then, and what the tab
    /// follows — decided again only when either moved.
    package var lightTickAgents: [UUID: (folder: String, shell: String?, following: String?)] = [:]
    /// The screen check's loop (`TerminalWindowController+AgentScreen`).
    package var agentScreenLoop: Task<Void, Never>?
    /// The agent containers' listeners' reads, while a pane is in one
    /// that publishes ports (`TerminalWindowController+AgentContainerRuntime`).
    package var agentContainerPortsLoop: Task<Void, Never>?
    /// What each container's listeners were at the last read, by name.
    package var agentContainerListening: [String: AgentContainerPortRead] = [:]
    /// Its per-pane state, by `processTag`.
    package var agentScreenPanes: [String: AgentScreenPane] = [:]
    /// A round still reading: the next one skips.
    package var agentScreenInFlight = false
    /// What each pane's agent's hooks last said, by `processTag` (ERA-G2,
    /// `TerminalWindowController+AgentHooks`).
    package var agentHookPanes: [String: AgentHookPane] = [:]
    /// The prompt queues' next scheduled time (`+PromptQueue`): looked at
    /// again then, and at every wake.
    package var promptQueueTimer: Timer?
    /// Told each time a pane's hooks move it on (the prompt queue's turn end).
    package var agentHookChanged: ((Tab, TerminalView, AgentHookPane) -> Void)?
    /// A quiet agent's log, as last stat'd (AGT-N8, `+AgentQuiet`), by tab.
    package var agentQuietLogs: [UUID: AgentQuietLog] = [:]
    /// The quiet spell each tab was last told about (its `since`).
    package var agentQuietTold: [UUID: Date] = [:]
    /// A scenario's "long", in seconds — a minute is the setting's least.
    package var quietAfterOverride: TimeInterval?
    /// This window's readers' lookups in the app's census (`ProcessInspector`,
    /// docs/design/activity/analysis.md 7.8). It keeps nothing of its own:
    /// the CPU baselines and what was read of each process live with the
    /// census, every reader's.
    private let inspector = ProcessInspector()
    /// The strip's width in the toolbar (`sizeStrip`).
    package var stripWidth: NSLayoutConstraint?
    /// Kept across popovers: transcripts are re-read only where they grew.
    private let claudeReader = ClaudeUsageReader()
    package private(set) var infoPopover: NSPopover?
    package private(set) var infoModel: TabInfoModel?
    package private(set) var theme: ChromeTheme?
    /// The body's four insets from the window (the card gap).
    private var bodyInsets: [NSLayoutConstraint] = []
    /// While presenting (⇧⌃⌘P): what it shut (TerminalWindowController+Presentation).
    package var presentation: Presentation?
    /// The theme the window was last dressed in for the selected tab.
    package var lastWindowTheme: String?
    /// A press on a tab that may become a drag: the tab and where it began.
    private var pressedTab: (tab: Tab, x: CGFloat)?
    /// A chip pressed in the strip: dragging it moves the whole island.
    private var pressedGroup: (group: TabGroup, x: CGFloat)?
    /// A tab dragged down out of the strip, over the panes.
    private var dropZones: NSHostingView<DropZonesView>?
    private var dropZone: DropZone?
    // Readable (not writable) outside so the E2E scenarios can check them.
    package private(set) var split = WideDividerSplitViewController()
    package private(set) var sidebarItem: NSSplitViewItem?
    /// Reads the checkout's Claude transcripts for why each file changed.
    package private(set) var diff = DiffModel(transcripts: [ClaudeEditsReader(), CodexEditsReader()])
    /// The right pane's switch (Changes / Pull Request) and the PR it shows.
    package let rightPane = RightPane()
    /// ⇧⌘A: every tab as a card.
    package let overview = AgentOverviewModel()
    /// The Sessions panel's Claude conversations.
    package let sessions = SessionsModel()
    /// The session whose transcript the right slot shows (AGT-N5).
    package let sessionTranscript = SessionTranscriptModel()
    /// Finish Task's worktree, in the right slot (AGT-N2).
    package let finishTaskModel = FinishTaskModel()
    /// The panes a task's run or archive command was typed in (#61).
    package let taskScripts = TaskScriptWatch()
    /// The Run… sheet's model while it shows (EDIT-N5).
    package let runOnFileHolder = RunOnFileHolder()
    /// Try with…'s siblings, in the right slot (ERA-N9).
    package let agentComparison = AgentComparisonModel()
    package var agentComparisonWired = false
    /// Its reads wired, once.
    package var finishTaskWired = false
    /// The API panel's collections, and the requests open in the editor.
    package let apiWorkspace = APIWorkspace()
    /// Agents in tabs on other checkouts than the panel's: theirs, by path.
    package var agentAPIWorkspaces: [String: APIWorkspace] = [:]
    package private(set) var overviewView: NSView?
    private var overviewPoll: Timer?
    /// The Settings tab's page (Warp's): over the window's body while it shows.
    package let settingsPage = SettingsPageModel()
    /// The pages that cover the body (WorkspaceOverlay): what each is
    /// declared to do, and its view.
    package let pages = WorkspacePages()
    package var settingsView: NSView? { pages.view(.settings) }
    package var dockerView: NSView? { pages.view(.docker) }
    /// The Docker page's own state; its view is made the first time it opens.
    package let dockerPage = DockerPageModel()
    /// The rail's Docker panel and the container it put on the right.
    package let dockerPanel = DockerPanelModel()
    /// Whether this window's panel holds the model's poll.
    package var dockerPanelShown = false
    /// Whether this window holds `DockerModel.show()` for its page.
    package var dockerPageHeld = false
    /// The Kubernetes page's own state; its view is made the first time it opens.
    package let kubernetesPage = KubernetesPageModel()
    /// The rail's Kubernetes panel (the selected tab's checkout's binding)
    /// and the pod it put on the right.
    package let kubernetesPanel = KubernetesPanelModel()
    /// The rail's Terraform panel (analysis 6.1): the selected tab's checkout's roots.
    package let terraformPanel = TerraformPanelModel()
    /// The Terraform page (TF-N9): every open checkout's roots.
    package let terraformPage = TerraformRootsPageModel()
    /// The right slot's Terraform tab: the plan shown (analysis 6.3).
    package let terraformPlanPane = TerraformPlanPaneModel()
    /// The changes pane's hunks marked with the plan rows they lead to (TF-G2).
    package let changesHunkMarks = DiffHunkMarks()
    /// Whether this window holds `KubernetesModel.show()` for its page.
    package var kubernetesPageHeld = false
    /// The Activity page's own state; its view is made the first time it opens.
    package let activityPage = ActivityPageModel()
    /// The Disk page (⌥⌘V): what takes space and what can go.
    package let diskPage = DiskPageModel()
    /// The Setup page's facts, read only while it shows (onboarding 7.7).
    package let setupPage = SetupPageModel()
    /// A scenario's: what Put in a New Tab on the Setup page would type, recorded instead.
    package var setupTabRecorder: ((String) -> Void)?
    /// A scenario's: the tab the Settings page would open, recorded instead —
    /// the request the real path opens, its `run` flag included.
    package var settingsTabRecorder: ((ActivityTerminalRequest) -> Void)?
    /// The ⌃⌘A switcher's hold and rows, while the palette shows it.
    package let activitySwitcher = ActivitySwitcher()
    /// What an isolated run would have opened in the default browser (an Ingress).
    package var kubernetesOpenedExternally: [URL] = []
    /// …and for the ⌃⌘J switcher, while the palette shows it.
    package var kubernetesSwitcherHeld = false
    /// The review tabs' page: the one showing, over the body as the pages are.
    package var reviewView: ReviewHostingView?
    /// ⌃⌘F: while focusing on one island, the other groups' notices wait.
    package let focus = GroupFocus()
    /// ⌥⌘I: one line typed into every tab of an island.
    package let broadcast = BroadcastModel()
    /// Mirror Keys (TERM-N8): keys typed in one pane go live to the others.
    package let keyMirror = KeyMirrorModel()
    /// The broadcast and focus bars, under the terminal.
    package private(set) var groupBars: NSHostingView<GroupBarsView>?
    /// ⌃⌘G: the islands and their tabs.
    package private(set) var switcherView: GroupSwitcherHostingView<GroupSwitcherView>?
    /// Esc / the arrows while the switcher shows, wherever the keyboard is.
    private var switcherKeys: Any?
    /// Three fingers down (or ⇧⌘E): every tab's live terminal as a card.
    package private(set) lazy var peek = TabPeekController(container: container)
    package private(set) var peekView: TabPeekHostingView<TabPeekView>?
    /// Esc / the arrows while the peek shows, wherever the keyboard is —
    /// as the overview's, and for the same reason.
    private var peekKeys: Any?
    /// Esc while the overview shows, wherever the keyboard is: its host
    /// having it was not enough (a click, or the terminal behind, took it).
    private var overviewEscape: Any?
    package let pullRequest = PullRequestModel()
    /// Asks GitHub again every minute: CI moves while nothing local changes.
    private var pullRequestPoll: Timer?
    private var finalSaveDone = false
    /// What the last save of this window kept — its session and the saved
    /// texts it points at — once the save at quit or close was made: the
    /// other windows' saves write it again (TERM-G3), and its panes are gone.
    private var finalSession: (state: SessionState, files: Set<String>)?
    /// Where this window's session goes (`autosaveSession`): one file for
    /// every window.
    private var sessionURL = SessionState.defaultURL
    /// Which of the app's window places this one holds (`WindowList`): its
    /// frame and its columns' widths are kept under its slot.
    package let slot: Int
    /// The tabs closed in this window, to reopen (TERM-G4): memory only.
    package var closedTabs = ClosedTabs()
    /// Fires when the next closed tab's grace is out (`+CloseGrace`).
    package var graceTimer: Timer?
    package private(set) var editor: EditorViewController?
    /// The file the tree last followed the editor to (EDIT-U2): only a new
    /// one moves it, so a folder closed by hand stays closed while you type.
    package var lastRevealedInTree: URL?
    /// Opens files in the app picked for them (the file tree, the editor's ↗).
    package let opener = ExternalOpener()
    package private(set) var editorItem: NSSplitViewItem?
    /// The terminal's column: collapsed only while the editor is zoomed.
    package private(set) var terminalColumn: NSSplitViewItem?
    /// The browser column: the selected tab's browser (Browser/).
    package private(set) var browser: BrowserViewController?
    /// The browser column: the browser, or the simulator in its place.
    package private(set) var browserColumn: BrowserColumnController?
    package private(set) var browserItem: NSSplitViewItem?
    /// The window's own browser, the Browser Page's (`WorkspaceOverlay.browser`):
    /// no tab's, so no agent's.
    package let browserPageHost = BrowserPageHost()
    /// Each tab's browser (its pages), made when first used.
    package var browserWorkspaces: [UUID: BrowserWorkspace] = [:]
    /// A restored tab's pages, loaded when its browser is first shown.
    package var pendingBrowserPages: [UUID: BrowserSavedPages] = [:]
    /// The window's kept pages from the last session (BROW-N8), and whether
    /// one of them showed: put in the first browser the column shows.
    package var pendingKeptBrowserPages: (pages: BrowserSavedPages, showing: Bool)?
    /// What a restored pane's agent would have been started with, in an
    /// isolated run — recorded there, never typed: a session file of a
    /// scenario must not start the real `claude` or `codex` on this Mac.
    package var restoredAgentCommands: [ObjectIdentifier: String] = [:]
    /// The scenario whose shells know a stand-in agent alone: it types them.
    package var startsRestoredAgents = false
    /// An isolated run's record of what each pane a layout opened types first (TERM-N2).
    package var layoutStartInputs: [ObjectIdentifier: String] = [:]
    /// A scenario's record of each follow's end and the tab it marked (K8S-N1).
    package var kubernetesFollowRecorder: ((KubeFollow, KubeFollowEnd, Tab) -> Void)?
    package var browserObservers: Set<AnyCancellable> = []
    /// The selected tab's ports, followed for the empty browser column's
    /// list (BROW-U4).
    package var browserPortsObserver: AnyCancellable?
    /// The rail's Browser panel (browser Stage 4): built only while on screen.
    package let browserPanel = BrowserPanelModel()
    /// The selected tab's servers and pages, followed for the panel.
    package var browserPanelTabObserver: AnyCancellable?
    /// The title bar's globe.
    package let browserButton = BrowserButtonState()
    /// Which column fills the window, and how the others were.
    /// The zoomed column, what the others were, and its own width before (0: it was shut).
    private var columnZoom: (column: ZoomedColumn, restore: [(item: NSSplitViewItem, collapsed: Bool)], width: CGFloat)?
    /// Which of the two right-hand panes gave up the slot to the other, so
    /// it comes back when that one closes (`RightSlot`).
    package var displacedSlot: RightSlot?
    /// While the editor is zoomed: each other column's state before it.
    package private(set) var diffItem: NSSplitViewItem?
    /// Not private: the Overgit extension subscribes too.
    package var cancellables: Set<AnyCancellable> = []
    /// Terminal in this context: the pins' folder watched while a pane of
    /// this window is pinned, and the contexts' list, so each pane's label
    /// and band follow what its plain kubectl reaches (`followKubernetesPins`).
    package var kubePinWatcher: DirectoryWatcher?
    package var kubePinContexts: AnyCancellable?
    /// A scenario's: a pod's command (a shell, a log followed) isn't typed
    /// — its tab opens pinned, and the line that would be typed (the pin's
    /// `export KUBECONFIG=…; ` first) is handed here with it.
    package var kubernetesCommandRecorder: ((String, Tab) -> Void)?
    /// A scenario's: a Docker link (a port pill's) handed here instead of
    /// the browser.
    package var dockerLinkRecorder: ((URL) -> Void)?
    /// A scenario's: a Terraform refusal said, and the HCP link beside it (TF-G6).
    package var terraformRefusalRecorder: ((String, URL?) -> Void)?
    /// The pull requests as the last poll said them, by branch (`applyCI`).
    package var ciSeen: [String: PullRequestSummary] = [:]
    /// What takes the keyboard in the sidebar's panel on screen (A11Y-U2):
    /// its list's key view; set as the panel shows.
    package var sidebarKeyTarget: (() -> NSView?)?
    /// Space on a Files or Notes row (`SidebarQuickLook`).
    package private(set) lazy var quickLook = SidebarQuickLook(window: self)
    /// The note each tab was marked with for an agent's MCP write it asks
    /// (MCPApprovals), until that request is answered.
    package var mcpMarked: [UUID: String] = [:]
    /// A scenario's: a pull request write's question answered here, not in
    /// a sheet; a pull request opened, by its number; a write GitHub refused.
    package var pullRequestWriteRecorder: ((PullRequestWrite) -> Bool)?
    package var pullRequestCreatedRecorder: ((Int) -> Void)?
    package var pullRequestProblemRecorder: ((String) -> Void)?
    /// A scenario's: Check Out in a New Worktree's question answered here.
    package var pullRequestCheckoutRecorder: ((PullRequestCheckout) -> Bool)?
    /// A scenario's: what a review's Send or Address This Thread would
    /// type, and the agent tabs it found in the checkout.
    package var reviewNotesRecorder: ((String, [Tab]) -> Void)?
    /// A scenario's: where a conflict would open in the editor (path, line).
    package var conflictOpenRecorder: ((String, Int?) -> Void)?
    /// A scenario's: Restack's, Push Stack's and Retarget's questions
    /// answered here — the text typed, nil for Cancel — and what they said.
    package var stackQuestionRecorder: ((WriteConfirmation) -> String?)?
    package var stackOutcomeRecorder: ((String, String) -> Void)?
    /// The tests' stand-in for `m`'s menu: the titles it would show (GIT-U1).
    package var sidebarMenuRecorder: (([String]) -> Bool)?

    /// What Overgit asks of the window — its rows, its keyboard's menu.
    package var overgitActions: OvergitActions {
        OvergitActions(
            showCommit: { [weak self] in self?.showCommit($0) },
            checkOut: { [weak self] in self?.checkOut($0) },
            newWorktree: { [weak self] in self?.newTask(base: $0.name) },
            showPullRequest: { [weak self] in self?.showPullRequest(nil) },
            openPullRequest: { if let url = $0.url { NSWorkspace.shared.open(url) } },
            showPullRequestNumber: { [weak self] in self?.showPullRequest(number: $0) },
            applyStash: { [weak self] in self?.applyStash($0) },
            dropStash: { [weak self] in self?.dropStash($0) },
            showChanges: { [weak self] in self?.showChanges(nil) },
            showChangedFile: { [weak self] in self?.showChangedFile($0) },
            compare: { [weak self] base, head in self?.showCompare(base: base, head: head) },
            reviewCommits: { [weak self] from, to in self?.reviewCommits(from: from, to: to) },
            reviewBranch: { [weak self] in self?.reviewBranchRef($0) },
            reviewPullRequest: { [weak self] in self?.reviewPullRequest($0) },
            git: { [weak self] command in Task { await self?.overgit(command) } },
            createPullRequest: { [weak self] in self?.createPullRequest(nil) }
        ).with(showStash: { [weak self] in self?.showStash($0) })
            .with(showRef: { [weak self] in self?.showRef($0) })
            .with(stacks: stackActions)
            .with(newTaskFromPullRequest: { [weak self] pr in
                self?.checkOutPullRequest(number: pr.number, branch: pr.branch, fork: pr.crossRepository)
            })
            .with(
                openConflict: { [weak self] in self?.openConflict($0) }, askToResolve: { [weak self] in self?.askToResolveConflicts() },
                conflictAgent: { [weak self] in self?.conflictAgentName() })
    }

    /// A scenario's: ⌘L's "nothing selected" said here, not on a sheet.
    package var askAgentHintRecorder: ((String) -> Void)?
    /// A scenario's: the pane's commands list's rows, instead of the sheet (TERM-N1).
    package var paneCommandsRecorder: (([CommandBlock]) -> Void)?
    /// A scenario's: Submit Review's question answered here — the decision
    /// and summary, nil for Cancel.
    package var reviewSubmitRecorder: (([ReviewDraftComment]) -> (ReviewComments.Event, String)?)?
    /// A scenario's: a New Task text not sent is said here, not in a sheet.
    package var taskTextRecorder: ((TaskTextOutcome) -> Void)?
    /// A scenario's: the stand-in typed in place of a new task's agent.
    package var taskStandInAgent: String?
    /// What opening a task again typed to start its agent (ERA-N1), for the scenarios.
    package var taskReopenRecorder: ((String?) -> Void)?
    /// A scenario's: what New Task's setup didn't copy, said here.
    package var taskSetupRecorder: ((TaskSetupCopy.Report) -> Void)?
    /// The scenarios' ear for New Task's Clone Dependencies, in place of its alert.
    package var dependencyCloneRecorder: ((TaskDependencyClone.Report) -> Void)?
    /// Where an agent's CLI is, as a new tab's shell would find it
    /// (`AgentFinder`); a scenario's facts in its place.
    package var findAgent: (Agent) -> AgentFinder.Result = { AgentFinder.find($0) }
    /// A scenario's: an agent tab opened anyway is said here, not opened —
    /// its command would reach whatever `claude` the run's PATH has.
    package var agentTabRecorder: ((Agent, URL) -> Void)?
    /// A scenario's: a link `openLink` would open — a pane pill's, Tab
    /// Info's — handed here with whether Settings ▸ Browser opens it in
    /// the browser column, instead of either browser.
    package var linkRecorder: ((URL, _ inside: Bool) -> Void)?
    /// A scenario's: a Free on the Activity page — its owner's verb —
    /// handed here; only a container's Stop also acts (on the run's fake
    /// engine), nothing else reaches a forward, a tunnel, launchd or System
    /// Settings.
    package var activityFreeRecorder: ((ActivityPortHolder.Step) -> Void)?
    /// A scenario's: what the Activity page would open in a new tab — a
    /// folder, a command typed, run or not — handed here instead.
    package var activityTerminalRecorder: ((ActivityTerminalRequest) -> Void)?
    /// Ask Why on a tab's mark, in a scenario: the brief handed here
    /// instead of the sheet.
    package var kubernetesBriefRecorder: ((KubeAgentBrief, Tab) -> Void)?
    /// A scenario's: Terraform's Ask Why briefs land here instead of the sheet.
    package var terraformBriefRecorder: ((TerraformAgentBrief) -> Void)?
    /// A scenario's: the workspace chip's menu (TF-U12) handed here — its
    /// entries, and whether it would open under the chip — instead of shown.
    package var terraformWorkspaceMenuRecorder: (([TerraformWorkspaces.MenuEntry], Bool) -> Void)?
    /// A scenario's: the terraform `workspace list` runs (a recording wrapper).
    package var terraformWorkspaceBinary: URL?
    /// A scenario's: the questions before a plan or an init (5.3, 5.5) answered here instead of the sheet.
    package var terraformPlanQuestionRecorder: ((TerraformPlanGate.Question) -> Bool)?
    /// A scenario's: the pull requests an apply's result may be posted to
    /// (TF-N8), in place of the window's own list.
    package var terraformPullRequestsOverride: (() -> [PullRequestSummary])?
    /// A scenario's: Var Files…' sheet answered here — the root's files and
    /// those chosen now in, what is ticked out (nil for Cancel).
    package var terraformVarFilesRecorder: (([String], [String]) -> [String]?)?
    /// Each Terraform run's end followed, by its id (TF-U6).
    package var terraformRunWatches: [String: AnyCancellable] = [:]
    /// The changes pane's Terraform line: the roots the changes touch (TF-G1).
    package let changesTerraform = TerraformReviewModel()
    /// A scenario's: a run's end as said — its words, the tab, whether looked at.
    package var terraformRunEndRecorder: ((TerraformRunEnd, Tab, Bool) -> Void)?
    /// A scenario's: the plugin cache's offer (4.13) answered here.
    package var terraformCacheOfferRecorder: (() -> Bool)?
    /// A scenario's: an apply's sheets (5.4) answered here — what was
    /// typed, or nil for Cancel — instead of on the window.
    package var terraformApplyQuestionRecorder: ((TerraformApplySheet) -> String?)?
    /// The terraform writes a close's Interrupt signalled, until they stop (4.8).
    package var terraformInterrupted: [TerraformCloseGuard.Running] = []
    /// What Ask Why on a mark couldn't do, said (the scenario reads it).
    package var kubernetesAttentionProblem: String?
    /// Save Snapshot…'s text as last shown (K8S-N8): an isolated run shows
    /// no sheet, its scenario reads this and presses for it.
    package var kubernetesSnapshotShown: KubeBriefSnapshot?
    /// Cluster failures told under another mark (an agent waiting): the scenario's count.
    package var clusterNotices = 0
    /// Follows the selected tab's cwd into the file tree.
    private var cwdSubscription: AnyCancellable?
    /// The selected tab's agents, for the changes pane's why (`DiffModel.agents`).
    private var agentsSubscription: AnyCancellable?

    /// What this machine has run, for the palette.
    package let history = CommandHistory()

    /// Handing a selection to an agent (⌘L).
    package let askAgent = AskAgentModel()
    private var selectionBar: NSHostingView<SelectionBar>?

    /// What the agents have spent and what is left of their quotas, in the
    /// right pane and on the strip's gauge.
    package let usage = UsageModel()
    /// The commit picked in Overgit, shown in the right pane.
    package let commitDetail = CommitDetailModel()
    /// Two branches, tags or commits compared (Overgit ▸ Compare).
    package let compare = CompareModel()
    /// A stored file opened from the Database panel.
    package let storageObject = StorageObjectModel()
    package let redisSlot = RedisSlotModel()
    /// A database connection's Server or Users page, in the right slot.
    package let databaseSlot = DatabaseSlotModel()
    /// A Kubernetes manifest's diff with its cluster (the editor's Diff with Cluster).
    package let kubernetesManifest = KubeManifestPane()
    /// Everything waiting on you (⌘I), as its own column on the right.
    package let inbox = InboxModel()
    package private(set) var inboxItem: NSSplitViewItem?
    private var inboxPoll: Timer?

    /// What each pane has run (`CommandLedger`), kept for as long as the
    /// pane is. Keyed by the view because a pane outlives nothing else.
    var paneBlocks = PaneLedgers()

    /// A new island's settings, under its chip (`showGroupPopover`).
    package var groupPopover: NSPopover?
    /// "Does this tab belong in the island?", when nothing in the strip
    /// answers it (`askNewTabGroup`).
    package var newTabPopover: NSPopover?
    /// A pinned tab's popover — ⌘W's note or its rename
    /// (`TerminalWindowController+PinnedTab`, TERM-U12).
    package var pinnedTabPopover: NSPopover?
    /// The pinned tab's rename, while its popover is open.
    package var pinnedRename: PinnedRenameModel?
    /// Quick Note's field, while it is open (`TerminalWindowController+QuickNote`).
    package var quickNotePopover: NSPopover?
    /// Where Quick Note wrote last and whether as a task: offered again next time.
    package var quickNoteChoice: (target: QuickNote.Target, task: Bool) = (.today, false)

    private static let sidebarVisibleKey = "sidebarVisible"
    private static let diffVisibleKey = "diffVisible"

    /// An isolated run's first window: the same frame every time, 1400×880
    /// (or the screen's visible area, if smaller) in its middle — the frame
    /// the scenarios were written at. A later window opens as a second
    /// window always did, its default size, centred: the autosave name is
    /// the first window's.
    private static var isolatedWindowPlaced = false
    /// The size it was given, against the visible area of then: on CI's
    /// virtual Mac the Dock comes later, and the area read again is smaller.
    package private(set) static var isolatedWindowSize: CGSize?
    private static func placeIsolatedWindow(_ window: NSWindow) {
        guard !isolatedWindowPlaced, let area = (window.screen ?? NSScreen.main)?.visibleFrame else { return }
        isolatedWindowPlaced = true
        let size = CGSize(width: min(1_400, area.width), height: min(880, area.height))
        isolatedWindowSize = size
        window.setFrame(NSRect(x: area.midX - size.width / 2, y: area.midY - size.height / 2, width: size.width, height: size.height), display: false)
    }

    package init() {
        // The sizes everything below is built at.
        ChromeMetrics.apply()
        slot = WindowList.freeSlot()
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1100, height: 720),
            styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
            backing: .buffered,
            defer: false
        )
        window.titleVisibility = .hidden
        window.titlebarAppearsTransparent = true
        window.titlebarSeparatorStyle = .none
        // The window ground is what shows between the cards, never behind a
        // terminal — so it is the chrome's `win`, not the terminal's colour.
        window.backgroundColor =
            ChromeTheme(
                background: GhosttyRuntime.shared.backgroundColor,
                foreground: GhosttyRuntime.shared.foregroundColor
            ).winNS
        // The title bar is the one thing AppKit paints itself (the unified
        // toolbar's material under a transparent title bar), and it paints
        // it in the window's appearance — the system's, unless told. A dark
        // terminal under a daylight-white header was the result.
        window.appearance = NSAppearance(named: GhosttyRuntime.shared.backgroundColor.brightnessComponent < 0.5 ? .darkAqua : .aqua)
        window.tabbingMode = .disallowed
        window.center()
        if AppEnvironment.isIsolated {
            // Never the autosaved frame: macOS keeps it in the standard
            // defaults — the user's — so a run read the user's window and
            // wrote its own back, and each scenario opened at whatever the
            // one before had left (full screen's 1000×640, and the page's
            // text read off the window no longer fit).
            Self.placeIsolatedWindow(window)
        } else {
            // The old name, kept for the first window: it is where macOS
            // has the window's size. A later window's is its slot's.
            window.setFrameAutosaveName(WindowList.frameAutosaveName(slot: slot))
        }
        super.init(window: window)
        WindowList.add(self)
        window.delegate = self
        buildLayout(in: window)

        applySettingsAsTheyChange()
        store.$selectedID
            .dropFirst()
            .sink { [weak self] _ in
                // Another terminal tab chosen (⌘T, ⇧⌘], a click): it comes
                // out from under the Settings tab — and from under a zoomed
                // editor.
                self?.hideOverlay(focus: false)
                self?.hideReviewPage(focus: false)
                self?.setEditorZoomed(false)
            }
            .store(in: &cancellables)
        store.$selectedID
            .sink { [weak self] _ in
                // @Published fires before the value lands; read it next turn.
                DispatchQueue.main.async { self?.showSelectedTab() }
            }
            .store(in: &cancellables)
    }

    package required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    private func buildLayout(in window: NSWindow) {
        let runtime = GhosttyRuntime.shared
        let theme = ChromeTheme(background: runtime.backgroundColor, foreground: runtime.foregroundColor)
        self.theme = theme
        opener.window = window
        let tabBar = TabStripHostingView(
            rootView: TabBarView(
                store: store,
                diff: diff,
                worktrees: worktrees,
                updates: .shared,
                usageChip: { [usage] action in AnyView(UsageChip(model: usage, theme: theme, action: action)) },
                theme: theme,
                browser: browserButton,
                actions: TabBarActions(
                    select: { [weak self] tab in
                        // The terminal tab under a page (Settings) is still the
                        // selected one: clicking it only uncovers it.
                        self?.hideOverlay()
                        self?.hideReviewPage()
                        self?.store.select(tab)
                    },
                    close: { [weak self] in self?.closeTab($0) },
                    newTab: { [weak self] in self?.newTab(from: self?.store.selected?.terminal) },
                    newAgentTab: { [weak self] in self?.newAgentTab($0) },
                    newTask: { [weak self] in self?.newTask(nil) },
                    toggleDiff: { [weak self] in self?.toggleDiffFromBadge() },
                    showPullRequest: { [weak self] in self?.showPullRequest(nil) },
                    showUsage: { [weak self] in self?.showUsage(nil) },
                    showUpdate: { [weak self] in self?.openSettings(.about) },
                    showOverlay: { [weak self] in self?.showOverlay($0) },
                    closeOverlay: { [weak self] in self?.closeOverlay($0) },
                    showReview: { [weak self] in self?.showReview($0) },
                    closeReview: { [weak self] in self?.closeReview($0) },
                    renameEnded: { [weak self] in self?.focusSelectedTerminal() },
                    setPinned: { [weak self] tab, pinned in self?.store.setPinned(tab, pinned) },
                    toggleBrowser: { [weak self] in self?.toggleBrowserFromGlobe() },
                    toggleSimulator: { [weak self] in self?.toggleSimulator(nil) },
                    resume: { [weak self] in self?.resumeTab($0) },
                    resumeAll: { [weak self] in self?.store.tabs.filter(\.isSuspended).forEach { self?.resumeTab($0) } },
                    reopenClosing: { [weak self] in _ = self?.bringBack($0) },
                    endClosing: { [weak self] in self?.endClosingNow($0) },
                    press: { [weak self] subject, event, phase in self?.stripPress(subject, event, phase) }
                ).with(
                    showWhatsNew: { [weak self] in self?.showWhatsNew() },
                    dismissWhatsNew: { UpdateChecker.shared.dismissWhatsNew() }
                ).with(hover: { [weak self] tab, view, inside in self?.tabHovered(tab, over: view, inside: inside) }),
                groupActions: TabGroupActions(
                    select: { [weak self] group in self?.selectGroup(group) },
                    toggleCollapsed: { [weak self] group in self?.toggleGroupCollapsed(group) },
                    rename: { [weak self] group in self?.store.renamingGroupID = group.id },
                    setColor: { group, color in group.color = color },
                    newTab: { [weak self] group in self?.newTab(in: group) },
                    broadcast: { [weak self] group in self?.beginBroadcast(to: group) },
                    closeIdle: { [weak self] group in self?.closeIdleTabs(in: group) },
                    focus: { [weak self] group in self?.toggleFocus(on: group) },
                    stash: { [weak self] group in self?.stashGroup(group) },
                    restore: { [weak self] group in self?.restoreGroup(group) },
                    ungroup: { [weak self] group in self?.store.ungroup(group) },
                    close: { [weak self] group in self?.closeGroup(group) },
                    setRestoresOnLaunch: { group, value in group.restoresOnLaunch = value },
                    peek: { [weak self] group in self?.peekGroup(group) },
                    renameEnded: { [weak self] in self?.focusSelectedTerminal() },
                    press: { [weak self] subject, event, phase in self?.stripPress(subject, event, phase) }
                )
            )
            .background(StripGround(theme: theme))
            // The strip sits in the title bar on purpose; without this SwiftUI
            // pads it down by the title bar's safe-area inset.
            .ignoresSafeArea()
        )

        // Sidebar | terminal. A plain split item, not the sidebar kind: that
        // one paints its own translucent material over our theme colour.
        let sidebar = NSHostingController(
            rootView: SidebarView(
                sidebar: sidebarPanel,
                tree: tree,
                worktrees: worktrees,
                overgit: overgit,
                diff: diff,
                snippets: snippets,
                repoSnippets: repoSnippets,
                history: history,
                sessions: sessions,
                api: apiWorkspace,
                notesVaults: notesVaults,
                database: DatabaseModel.shared,
                dockerPanel: dockerPanel,
                kubernetesPanel: kubernetesPanel,
                terraformPanel: terraformPanel,
                browserPanel: browserPanel,
                store: store,
                opener: opener,
                theme: theme,
                actions: fileTreeActions,
                worktreeActions: WorktreeActions(
                    open: { [weak self] in self?.openWorktree($0) },
                    newTab: { [weak self] in self?.newTab(in: $0.path) },
                    newAgentTab: { [weak self] worktree, agent in self?.newAgentTab(agent, in: worktree.path) },
                    remove: { [weak self] in self?.removeWorktree($0) },
                    attach: { [weak self] in self?.attach($0) },
                    detach: { [weak self] in self?.detach() },
                    newTask: { [weak self] in self?.newTask(nil) },
                    cleanUp: { [weak self] in self?.cleanUpMergedWorktrees(nil) },
                    showPullRequest: { [weak self] in self?.showPullRequest(nil) },
                    openFolder: { [weak self] in self?.openFolder(nil) }
                ).with { actions in
                    actions.updateFromBase = { [weak self] in self?.updateWorktreeFromBase($0) }
                    actions.push = { [weak self] in self?.pushWorktree($0) }
                    actions.openPullRequest = { [weak self] in self?.openWorktreePullRequest($0) }
                    actions.review = { [weak self] in self?.reviewWorktree($0) }
                    actions.finish = { [weak self] in self?.finishTask($0) }
                    actions.archive = { [weak self] in self?.archiveTask($0) }
                    actions.runCommand = { [weak self] in self?.taskRunCommand(in: $0.path) }
                    actions.run = { [weak self] in self?.runTaskRunCommand(in: $0.path) }
                    actions.openBranchNote = { [weak self] in self?.openBranchNote(of: $0) }
                    actions.stack = { [weak self] in self?.worktreeStack($0) }
                    actions.openInContainer = { [weak self] in self?.openInContainer($0) }
                    actions.offersContainer = { [weak self] in self?.offersContainer($0) ?? false }
                },
                overgitActions: overgitActions,
                snippetActions: snippetActions,
                historyActions: historyActions,
                sessionActions: sessionActions,
                apiActions: makeAPIActions(),
                notesActions: notesActions,
                databaseActions: databaseActions,
                dockerActions: dockerActions,
                terraformActions: terraformPanelActions,
                browserActions: browserPanelActions,
                openKubernetesPage: { [weak self] in self?.toggleKubernetesPage(nil) },
                railAction: { [weak self] in self?.performRailAction($0) },
                startAction: { [weak self] in self?.performStartAction($0) },
                onKey: { [weak self] in self?.sidebarKey($0) ?? false },
                keyView: { [weak self] view in self?.sidebarKeyTarget = { [weak view] in view } },
                openTab: { [weak self] tab in self?.reveal(tabID: tab.id) }
            ))
        sidebar.sizingOptions = []
        // A click on an Overgit row puts the keyboard there (GIT-U1).
        overgit.takeKeyboard = { [weak self] in _ = self?.focusColumn(.sidebar) }
        terraformPanel.takeKeyboard = { [weak self] in _ = self?.focusColumn(.sidebar) }
        dockerPanel.takeKeyboard = { [weak self] in _ = self?.focusColumn(.sidebar) }
        // …and on a Files row (EDIT-U1).
        tree.takeKeyboard = { [weak self] in _ = self?.focusColumn(.sidebar) }
        apiWorkspace.takeKeyboard = { [weak self] in _ = self?.focusColumn(.sidebar) }
        Self.installPaneMenu()
        Self.installPaneAccessibility()
        let sidebarItem = NSSplitViewItem(
            viewController: CardColumnController(sidebar, fill: .panel, theme: theme))
        sidebarItem.canCollapse = true
        // The rail is chrome of a fixed width, so the column's minimum is
        // the rail plus a panel that can still be read.
        Self.sizeSidebar(sidebarItem, panelHidden: sidebarPanel.panelHidden)
        sidebarItem.holdingPriority = .defaultLow + 10
        // Shown on first launch; after that, as the user left it.
        sidebarItem.isCollapsed = !(AppEnvironment.defaults.object(forKey: Self.sidebarVisibleKey) as? Bool ?? true)
        sidebarPanel.columnOpen = !sidebarItem.isCollapsed && !sidebarPanel.panelHidden
        let terminalPane = NSViewController()
        terminalPane.view = CardColumn(content: container, fill: .terminal, theme: theme)

        let searchBar = NSHostingView(rootView: AnyView(EmptyView()))
        searchBar.translatesAutoresizingMaskIntoConstraints = false
        searchBar.isHidden = true
        container.addSubview(searchBar)
        NSLayoutConstraint.activate([
            searchBar.topAnchor.constraint(equalTo: container.topAnchor, constant: 8),
            searchBar.trailingAnchor.constraint(equalTo: container.trailingAnchor, constant: -12),
        ])
        self.searchBar = searchBar

        // Over the selection it is about. Positioned by hand rather than
        // constrained: where it goes is where libghostty says the
        // selection starts.
        let selectionBar = NSHostingView(
            rootView: SelectionBar(
                theme: theme,
                actions: SelectionActions(
                    ask: { [weak self] in self?.askAboutSelection(nil) },
                    copy: { [weak self] in self?.copySelection(asMarkdown: false) },
                    copyAsMarkdown: { [weak self] in self?.copySelection(asMarkdown: true) },
                    search: { [weak self] in self?.searchTheWeb() },
                    toNote: { [weak self] in self?.selectionToNote() })))
        selectionBar.translatesAutoresizingMaskIntoConstraints = true
        selectionBar.isHidden = true
        container.addSubview(selectionBar)
        self.selectionBar = selectionBar

        spotlight.panes = { [weak self] searched in self?.spotlightPaneSources(besides: searched) ?? [] }
        let spotlightView = NSHostingView(
            rootView: SpotlightView(
                model: spotlight, theme: theme,
                onChoose: { [weak self] in self?.chooseSpotlight($0, $1) },
                onDismiss: { [weak self] in self?.hideSpotlight(keepTerminalSearch: false) },
                onOpenResults: { [weak self] in self?.openSpotlightResults() }))
        // Hidden, its 640 pt card still held the terminal's column at that
        // width (the column's own minimum is 240): it asks for no size.
        spotlightView.sizingOptions = []
        spotlightView.translatesAutoresizingMaskIntoConstraints = false
        spotlightView.isHidden = true
        container.addSubview(spotlightView)
        NSLayoutConstraint.activate([
            spotlightView.topAnchor.constraint(equalTo: container.topAnchor),
            spotlightView.leadingAnchor.constraint(equalTo: container.leadingAnchor),
            spotlightView.trailingAnchor.constraint(equalTo: container.trailingAnchor),
            spotlightView.bottomAnchor.constraint(equalTo: container.bottomAnchor),
        ])
        self.spotlightView = spotlightView

        // Tab peek draws over the terminals, inside their column: the cards
        // are the hosts themselves, scaled in place.
        let peekView = TabPeekHostingView(
            rootView: TabPeekView(
                model: peek.model, theme: theme,
                onChoose: { [weak self] in self?.peek.choose($0) },
                onClose: { [weak self] in self?.peek.closeTab($0) },
                onAnswer: { [weak self] in self?.peek.answer($1, on: $0) },
                onDismiss: { [weak self] in self?.peek.close() }))
        peekView.onEscape = { [weak self] in self?.peek.escape() }
        peekView.onKey = { [weak self] in self?.peek.handle(key: $0) ?? false }
        peekView.onTouches = { [weak self] fingers, y, ended in
            self?.peek.touched(fingers: fingers, y: y, ended: ended)
        }
        peekView.allowedTouchTypes = [.indirect]
        peekView.translatesAutoresizingMaskIntoConstraints = false
        peekView.isHidden = true
        container.addSubview(peekView)
        NSLayoutConstraint.activate([
            peekView.topAnchor.constraint(equalTo: container.topAnchor),
            peekView.leadingAnchor.constraint(equalTo: container.leadingAnchor),
            peekView.trailingAnchor.constraint(equalTo: container.trailingAnchor),
            peekView.bottomAnchor.constraint(equalTo: container.bottomAnchor),
        ])
        self.peekView = peekView
        peek.owner = self
        peek.chrome = peekView

        // Group modes live under the terminal, not over it: you work inside
        // them. They take no room while closed.
        let groupBars = NSHostingView(
            rootView: GroupBarsView(
                broadcast: broadcast, focus: focus, store: store, theme: theme,
                mirror: keyMirror, onStopMirror: { [weak self] in self?.stopKeyMirror() },
                onSend: { [weak self] in self?.broadcast.send() },
                onStopBroadcast: { [weak self] in self?.stopBroadcast() },
                onLeaveFocus: { [weak self] in self?.leaveFocus() },
                onIncludeProduction: { [weak self] context in self?.includeBroadcastProduction(context) }))
        groupBars.translatesAutoresizingMaskIntoConstraints = false
        // Out of the layout entirely while no group mode is on, so an empty
        // bar can never take part in sizing the column.
        groupBars.isHidden = true
        container.addSubview(groupBars)
        // All four edges, as the peek's host and the ⌘F overlay are. Pinned
        // only to the bottom, its height was its content's — and SwiftUI
        // then offered a fitting *width* too, which decided the terminal
        // column's: the sidebar came up 458 pt wide instead of 184 and the
        // whole window looked wrong. Filling the column instead, the bars
        // sit at the bottom from inside (GroupBarsView).
        NSLayoutConstraint.activate([
            groupBars.topAnchor.constraint(equalTo: container.topAnchor),
            groupBars.leadingAnchor.constraint(equalTo: container.leadingAnchor),
            groupBars.trailingAnchor.constraint(equalTo: container.trailingAnchor),
            groupBars.bottomAnchor.constraint(equalTo: container.bottomAnchor),
        ])
        self.groupBars = groupBars

        // Editor to the right of the terminal, opened from the file tree.
        let editor = EditorViewController(
            theme: theme, background: runtime.backgroundColor, foreground: runtime.foregroundColor, opener: opener)
        let editorItem = NSSplitViewItem(
            viewController: CardColumnController(editor, fill: .terminal, theme: theme))
        editorItem.canCollapse = true
        editorItem.isCollapsed = true
        editorItem.minimumThickness = 280
        editorItem.holdingPriority = .defaultLow + 5
        editor.onClose = { [weak self] in self?.closeEditor() }
        editor.onToggleZoom = { [weak self] in
            guard let self else { return }
            self.setEditorZoomed(!self.isEditorZoomed)
        }
        editor.workspaceRoot = { [weak self] in self?.diff.root ?? self?.tree.root }
        editor.onNotesMentioning = { [weak self] path in self?.searchNoteContents(path) }
        pullRequest.onReviewNote = { [weak self] number in self?.openReviewNote(number: number) }
        editor.onShowCommit = { [weak self] folder, sha in self?.showCommit(sha: sha, in: folder) }
        editor.onFileHistory = { [weak self] in self?.showFileHistory($0) }
        editor.onRunFile = { [weak self] url, line, selection in self?.runOnFile(url, line: line, selection: selection) }
        wireEditorConflicts(editor)
        editor.kubernetesHost = self
        editor.terraformHost = self
        self.editor = editor
        self.editorItem = editorItem

        // Changes pane on the far right, as in Warp; opened from the ± badge
        // in the title bar, View ▸ Changes or ⌥⌘D.
        let diffPanel = NSHostingController(
            rootView: RightPaneView(
                pane: rightPane, diff: diff, worktrees: worktrees, detail: commitDetail, apiRunner: apiWorkspace.runner, theme: theme,
                changes: DiffPanelView(
                    model: diff, theme: theme,
                    onClose: { [weak self] in self?.toggleDiff(nil) },
                    onDetach: { [weak self] in self?.detach() },
                    onOpen: { [weak self] in self?.openInEditor($0) },
                    onReview: { [weak self] scope in
                        if scope == .uncommitted { self?.reviewUncommitted(nil) } else { self?.reviewBranch(nil) }
                    },
                    accessory: AnyView(
                        TerraformChangesLine(model: changesTerraform, theme: theme) { [weak self] root in self?.planChangedTerraformRoot(root) }),
                    marks: changesHunkMarks),
                pullRequest: PullRequestView(
                    model: pullRequest, theme: theme,
                    onClose: { [weak self] in self?.toggleDiff(nil) },
                    onOpenFile: { [weak self] path, line in
                        guard let self, let root = self.diff.root else { return }
                        self.openInEditor(root.appendingPathComponent(path), line: line)
                    },
                    onReview: { [weak self] in self?.reviewPullRequest($0) },
                    onCreate: { [weak self] in self?.createPullRequest(nil) },
                    onCheckOut: { [weak self] in self?.checkOutShownPullRequest() },
                    onWrite: { [weak self] write in Task { @MainActor in await self?.performPullRequestWrite(write) } },
                    onAddress: { [weak self] thread in self?.addressShownPullRequestThread(thread) },
                    // As a port pill's link: the browser column or the system's, by Settings ▸ Browser (GIT-U12).
                    onOpenLink: { [weak self] url in self?.openPullRequestLink(url) }),
                usage: UsageView(
                    model: usage, theme: theme, settings: .shared, onClose: { [weak self] in self?.toggleDiff(nil) }),
                commit: CommitDetailView(
                    model: commitDetail, theme: theme,
                    onClose: { [weak self] in self?.toggleDiff(nil) },
                    onOpen: { [weak self] path in
                        guard let self, let root = self.diff.root else { return }
                        self.openInEditor(root.appendingPathComponent(path))
                    },
                    onReview: { [weak self] in self?.reviewCommits(from: $0, to: $0) }),
                runner: APIRunnerView(
                    runner: apiWorkspace.runner, workspace: apiWorkspace, theme: theme,
                    open: { [weak self] in self?.openInEditor($0) },
                    runWithBru: { [weak self] in self?.runAPIWithBru() }),
                compare: CompareView(
                    model: compare, theme: theme,
                    onClose: { [weak self] in self?.toggleDiff(nil) },
                    onCommit: { [weak self] in self?.showCommit($0) },
                    onOpen: { [weak self] path in
                        guard let self, let root = self.diff.root else { return }
                        self.openInEditor(root.appendingPathComponent(path))
                    },
                    onReview: { [weak self] base, head in self?.reviewRange(base: base, head: head) }),
                object: StorageObjectView(model: storageObject, theme: theme, actions: storageObjectActions),
                container: DockerSlotView(panel: dockerPanel, docker: .shared, theme: theme, actions: dockerActions),
                redis: RedisSlotView(model: redisSlot, theme: theme, actions: redisSlotActions),
                database: DatabaseSlotView(model: databaseSlot, theme: theme, actions: databaseSlotActions),
                mcp: MCPPageView(inspector: apiWorkspace.mcp, theme: theme, close: { [weak self] in self?.toggleDiff(nil) }),
                graph: NotesGraphHost(choice: notesVaults, theme: theme, open: { [weak self] in self?.openNote($0) }),
                manifest: KubeManifestDiffView(
                    pane: kubernetesManifest, page: kubernetesPage, theme: theme, onClose: { [weak self] in self?.toggleDiff(nil) },
                    onOpen: { [weak self] in self?.openInEditor($0) }, onShowPage: { [weak self] in self?.showKubernetesExpandedSource($0) }),
                kubernetes: KubeSlotView(panel: kubernetesPanel, theme: theme, runInTerminal: { [weak self] in self?.runDockerCommand($0, in: nil) }),
                terraformPlan: TerraformPlanPaneView(pane: terraformPlanPane, theme: theme, actions: terraformPlanActions, stateActions: terraformStateActions),
                session: SessionTranscriptView(
                    model: sessionTranscript, theme: theme, resume: { [weak self] in self?.resume($0) },
                    resumeInNewTab: { [weak self] in self?.resume($0, inNewTab: true) }),
                finish: FinishTaskView(model: finishTaskModel, theme: theme),
                agents: AgentComparisonView(model: agentComparison, theme: theme),
                search: SearchResultsView(
                    model: searchResults, theme: theme, onOpen: { [weak self] in self?.openSearchResult($0) },
                    onClose: { [weak self] in self?.closeSearchResults() }),
                close: { [weak self] in self?.closeRightPane() }))
        diffPanel.sizingOptions = []
        let diffItem = NSSplitViewItem(
            viewController: CardColumnController(diffPanel, fill: .panel, theme: theme))
        diffItem.canCollapse = true
        diffItem.minimumThickness = 320
        diffItem.holdingPriority = .defaultLow + 5
        let showDiff = AppEnvironment.defaults.bool(forKey: Self.diffVisibleKey)
        diffItem.isCollapsed = !showDiff
        diff.panelVisible = showDiff
        self.diffItem = diffItem
        // Dragged open from collapsed: the pane must have its content again
        // (it renders nothing while hidden). Only ever on — dragged shut, it
        // just keeps rendering, as it always did.
        split.onResize = { [weak self] in
            guard let self else { return }
            // The sidebar dragged open or shut: Overgit's reads and the
            // Start card's probe follow it, as they do the toggle.
            self.updateOvergitVisibility()
            guard let item = self.diffItem, !item.isCollapsed, !self.diff.panelVisible else { return }
            self.diff.panelVisible = true
            // Dragged open on the usage or the pull request: that model has
            // to be told it is showing, or the pane stays blank.
            self.updateRightPaneVisibility()
        }
        watchPullRequests()
        wireCIAttention()

        // Everything waiting on you, to the right of the terminal and left
        // of the changes pane: it is about the tabs, not about this one.
        let inboxView = InboxHostingView(
            rootView: InboxView(
                model: inbox, theme: theme,
                actions: InboxActions(
                    // Its cards are every window's tabs (TERM-G3): each
                    // press goes to the window holding the card's tab.
                    answer: { [weak self] id, choice in self?.answerFromInbox(choice, in: id) },
                    reply: { [weak self] id, text in self?.replyFromInbox(text, in: id) ?? false },
                    open: { [weak self] id in self?.holder(of: id).reveal(tabID: id) },
                    askWhy: { [weak self] id in
                        guard let owner = self?.holder(of: id), let tab = owner.store.tabs.first(where: { $0.id == id }) else { return }
                        owner.askWhy(onMarkOf: tab)
                    },
                    showLeftBehind: { [weak self] id in self?.holder(of: id).showLeftBehind(of: id) },
                    showInDisk: { [weak self] id in self?.holder(of: id).showDiskPage(.tools) },
                    showCILog: { [weak self] id in self?.holder(of: id).showCILog(on: id) },
                    fixCI: { [weak self] id in self?.holder(of: id).askAgentToFixCI(on: id) },
                    dismiss: { [weak self] id in self?.dismissInboxEntry(id) },
                    clearFinished: { [weak self] in self?.clearFinishedInboxEntries() },
                    close: { [weak self] in self?.toggleInbox(nil) })))
        inboxView.onKey = { [weak self] key in self?.inboxKey(key) ?? false }
        let inboxPanel = NSViewController()
        inboxPanel.view = inboxView
        let inboxItem = NSSplitViewItem(
            viewController: CardColumnController(inboxPanel, fill: .panel, theme: theme))
        inboxItem.canCollapse = true
        inboxItem.isCollapsed = true
        inboxItem.minimumThickness = 360
        inboxItem.maximumThickness = 520
        inboxItem.holdingPriority = .defaultLow + 5
        self.inboxItem = inboxItem

        // The terminal pane never gives up all its width to the panels
        // beside it (it had no minimum and could be dragged to 0).
        let terminalColumn = NSSplitViewItem(viewController: terminalPane)
        terminalColumn.minimumThickness = 240
        self.terminalColumn = terminalColumn
        split.addSplitViewItem(sidebarItem)
        split.addSplitViewItem(terminalColumn)
        split.addSplitViewItem(editorItem)
        let browser = BrowserViewController(chrome: theme, background: runtime.backgroundColor)
        let browserColumn = BrowserColumnController(
            browser: browser, simulator: SimulatorViewController(chrome: theme, background: runtime.backgroundColor))
        let browserItem = NSSplitViewItem(viewController: CardColumnController(browserColumn, fill: .terminal, theme: theme))
        browserItem.canCollapse = true
        browserItem.isCollapsed = true
        browserItem.minimumThickness = 420
        browserItem.holdingPriority = .defaultLow + 5
        self.browser = browser
        self.browserColumn = browserColumn
        self.browserItem = browserItem
        split.addSplitViewItem(browserItem)
        wireBrowser()
        wireOvergit()
        wireStacks()
        wireRepoSnippets()
        wireTabThemes()
        wireGroupFocus()
        wireAPI()
        wireNotes()
        wireEditorBeside()
        wireDatabase()
        declarePage(settingsWorkspacePage())
        wireDockerPage()
        wireKubernetesPage()
        wireActivityPage()
        wireDiskPage()
        declarePage(setupWorkspacePage())
        declarePage(browserWorkspacePage())
        wireDockerPanel()
        wireKubernetesPanel()
        wireTerraformPanel()
        wireBrowserPanel()
        wireTerraformPage()
        wirePullRequestInbox()
        wireDockerPorts()
        wireDockerAttention()
        wireKubernetesAttention()
        wireTerraformAgents()
        wireTerraformRunEnds()
        wireChangesTerraform()
        wireMCPApprovals()
        wireActivityMCP()
        wireDiskAgents()
        wireGitMCP()
        wireTerraformPlan()
        watchDockerPalette().store(in: &cancellables)
        watchKubernetesPalette().store(in: &cancellables)
        installPageKeys()
        split.addSplitViewItem(inboxItem)
        split.addSplitViewItem(diffItem)
        // A diagnostic run shares the real app's defaults: it must not save
        // (or restore) divider positions. The key changes whenever a column's
        // width means something new (v3: the cards and their 10 pt gaps), so
        // old positions aren't misapplied (v4: the inbox is a column).
        if !AppEnvironment.isIsolated { split.splitView.autosaveName = WindowList.columnsAutosaveName(slot: slot) }
        self.sidebarItem = sidebarItem

        // Its natural size only, never a required minimum: with every tab's
        // width as a minimum it outgrew the toolbar as tabs were added, and
        // the bar put the whole strip in its overflow menu (a lone »).
        tabBar.sizingOptions = [.intrinsicContentSize]
        tabBarView = tabBar
        installTabRightClick()
        installTabDragging()
        watchLightTick()
        watchActivityContext()
        startAgentScreenCheck()
        listenToAgentHooks()
        watchPromptQueueWake()

        let content = NSView()
        let body = split.view
        body.translatesAutoresizingMaskIntoConstraints = false
        content.addSubview(body)
        // The strip is the title bar: the toolbar's one item (`installToolbar`),
        // and the body starts under it — where the window says its content
        // may begin.
        window.contentView = content
        installToolbar(in: window)
        let titleBottom = (window.contentLayoutGuide as? NSLayoutGuide)?.topAnchor ?? content.topAnchor
        // The title bar's ground, in the strip's colour: the strip paints only
        // its item, and the traffic lights stood on the darker window.
        let titleBand = NSHostingView(rootView: TitleBand(theme: theme))
        titleBand.translatesAutoresizingMaskIntoConstraints = false
        content.addSubview(titleBand, positioned: .below, relativeTo: body)
        NSLayoutConstraint.activate([
            titleBand.topAnchor.constraint(equalTo: content.topAnchor),
            titleBand.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            titleBand.trailingAnchor.constraint(equalTo: content.trailingAnchor),
            titleBand.bottomAnchor.constraint(equalTo: titleBottom),
        ])
        // The cards keep the same 10 pt from the window on all four
        // sides as they keep from each other — under the strip too,
        // which is a panel of its own now and would otherwise run
        // straight into the terminal. Sideways each card already keeps
        // half of it, so the window only owes the other half. Kept, so a
        // gap changed in Settings moves them (`applyMetrics`).
        bodyInsets = [
            body.topAnchor.constraint(equalTo: titleBottom),
            body.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            body.trailingAnchor.constraint(equalTo: content.trailingAnchor),
            body.bottomAnchor.constraint(equalTo: content.bottomAnchor),
        ]
        setBodyInsets()
        NSLayoutConstraint.activate(bodyInsets)

        // The pages (Settings's tab) cover the body, under the title bar
        // where the tab strip is.
        pages.add(
            .settings,
            SettingsPageView.hostingView(model: settingsPage, settings: .shared, keybindings: .shared, theme: theme),
            in: content, below: titleBottom)
        settingsPage.typeInNewTab = { [weak self] line in self?.typeFromSettings(line) }

        // A review tab's page, the same way.
        let reviewView = ReviewHostingView(rootView: ReviewPageView(store: store, theme: theme, actions: reviewActions))
        reviewView.review = { [weak self] in self?.shownReview }
        reviewView.translatesAutoresizingMaskIntoConstraints = false
        reviewView.isHidden = true
        content.addSubview(reviewView)
        NSLayoutConstraint.activate([
            reviewView.topAnchor.constraint(equalTo: titleBottom),
            reviewView.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            reviewView.trailingAnchor.constraint(equalTo: content.trailingAnchor),
            reviewView.bottomAnchor.constraint(equalTo: content.bottomAnchor),
        ])
        self.reviewView = reviewView

        // Security settings changed in settings.json outside the page: over
        // the body and the pages alike, under the title bar, until answered.
        let heldBanner = NSHostingView(rootView: SettingsHeldBanner(settings: .shared, theme: theme))
        heldBanner.translatesAutoresizingMaskIntoConstraints = false
        heldBanner.isHidden = Settings.shared.held.isEmpty
        content.addSubview(heldBanner)
        NSLayoutConstraint.activate([
            heldBanner.topAnchor.constraint(equalTo: titleBottom, constant: 14),
            heldBanner.centerXAnchor.constraint(equalTo: content.centerXAnchor),
            heldBanner.widthAnchor.constraint(lessThanOrEqualTo: content.widthAnchor, constant: -40),
        ])
        // `@Published` emits before the value lands: the emitted one decides.
        Settings.shared.$held
            .map(\.isEmpty)
            .removeDuplicates()
            .sink { [weak heldBanner] empty in heldBanner?.isHidden = empty }
            .store(in: &cancellables)
        settingsHeldBanner = heldBanner
        // A tip: in the held banner's place, under it — a tip waits while
        // the held banner shows, which stands alone.
        installTipBanner(in: content, top: titleBottom, under: heldBanner, theme: theme)
        installInAppNotice(in: content, top: titleBottom, theme: theme)
        installKeySequences(in: content, theme: theme)
        installWelcome()

        // The palette floats over everything, hidden until ⌘P.
        let paletteView = NSHostingView(
            rootView: PaletteView(
                model: palette,
                theme: theme,
                onChoose: { [weak self] item, run in self?.choosePaletteItem(item, run: run) },
                onDismiss: { [weak self] in
                    // Esc from a setting's values goes back to the rows first.
                    guard let self, !self.palette.stopChoosing() else { return }
                    self.hidePalette()
                }
            ))
        // The themes, read once a launch when ⌘K first opens: their rows
        // join the palette showing when they arrive.
        ThemeCatalog.shared.$isLoaded
            .dropFirst()
            .filter { $0 }
            .receive(on: DispatchQueue.main)
            .sink { [weak self] _ in
                guard let self, self.paletteView?.isHidden == false else { return }
                self.paletteFixedRows = nil
                self.restockPalette()
            }
            .store(in: &cancellables)
        // History is ranked against what has been typed, so its rows have
        // to be rebuilt as you type — the rest of the sources are fixed.
        palette.$query
            .removeDuplicates()
            .sink { [weak self] query in
                // A row's own choices don't change with the rows they came from.
                guard let self, self.paletteView?.isHidden == false, self.palette.choosing == nil else { return }
                self.palette.restock(self.paletteItems(matching: query))
                self.readPaletteWebHistory(query)
            }
            .store(in: &cancellables)
        paletteView.translatesAutoresizingMaskIntoConstraints = false
        paletteView.isHidden = true
        content.addSubview(paletteView)
        NSLayoutConstraint.activate([
            paletteView.topAnchor.constraint(equalTo: content.topAnchor),
            paletteView.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            paletteView.trailingAnchor.constraint(equalTo: content.trailingAnchor),
            paletteView.bottomAnchor.constraint(equalTo: content.bottomAnchor),
        ])
        self.paletteView = paletteView

        let overviewView = AgentOverviewHostingView(
            rootView: AgentOverviewView(
                model: overview, worktrees: worktrees, theme: theme,
                onChoose: { [weak self] in self?.chooseOverviewCard($0) },
                onActivity: { [weak self] card in
                    // 6.12: the page at the card's agent, else its tab.
                    self?.showInActivity(card.agentProcess.map { .process($0, tab: card.id) } ?? .tab(card.id))
                },
                onOpen: { [weak self] card, url in
                    guard let self else { return }
                    let owner = self.holder(of: card.id)
                    let tab = owner.store.tabs.first { $0.id == card.id }
                    self.hideAgentOverview()
                    owner.openLink(url, for: tab)
                },
                onAnswer: { [weak self] card, choice in self?.answerOverviewCard(card, choice) },
                onSaveSession: { [weak self] card in
                    guard let owner = self?.holder(of: card.id), let tab = owner.store.tabs.first(where: { $0.id == card.id }) else { return }
                    owner.saveSessionToNote(tab)
                },
                onTask: { [weak self] row in self?.chooseTaskRow(row) },
                onForgetTask: { [weak self] row in self?.forgetTask(row) },
                onArchiveTask: { [weak self] row in self?.archiveTaskRow(row) },
                onDismiss: { [weak self] in self?.hideAgentOverview() }))
        overviewView.onEscape = { [weak self] in self?.hideAgentOverview() }
        overviewView.onKey = { [weak self] in self?.overviewKey($0) }
        overviewView.translatesAutoresizingMaskIntoConstraints = false
        overviewView.isHidden = true
        content.addSubview(overviewView)
        NSLayoutConstraint.activate([
            overviewView.topAnchor.constraint(equalTo: content.topAnchor),
            overviewView.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            overviewView.trailingAnchor.constraint(equalTo: content.trailingAnchor),
            overviewView.bottomAnchor.constraint(equalTo: content.bottomAnchor),
        ])
        self.overviewView = overviewView

        let switcherView = GroupSwitcherHostingView(
            rootView: GroupSwitcherView(
                store: store, theme: theme,
                onChoose: { [weak self] in self?.chooseGroup($0) },
                onChooseTab: { [weak self] in self?.chooseGroupTab($0) },
                onMoveHere: { [weak self] in self?.moveSelectedTab(to: $0) },
                onDismiss: { [weak self] in self?.hideGroupSwitcher() }))
        switcherView.onEscape = { [weak self] in self?.escapeGroupSwitcher() }
        switcherView.onKey = { [weak self] in self?.handleSwitcher(key: $0) ?? false }
        switcherView.translatesAutoresizingMaskIntoConstraints = false
        switcherView.isHidden = true
        content.addSubview(switcherView)
        NSLayoutConstraint.activate([
            switcherView.topAnchor.constraint(equalTo: content.topAnchor),
            switcherView.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            switcherView.trailingAnchor.constraint(equalTo: content.trailingAnchor),
            switcherView.bottomAnchor.constraint(equalTo: content.bottomAnchor),
        ])
        self.switcherView = switcherView
    }

    private func titleBarHeight(of window: NSWindow) -> CGFloat {
        max(window.frame.height - window.contentLayoutRect.height, 28)
    }

    // MARK: Tabs

    /// Opens a tab after `source`'s, starting in its directory at its font
    /// size. `joining`: the island it is meant for — the island's own + and
    /// its menu say so; everything else leaves it to `NewTabGroup`.
    package func newTab(from source: TerminalView?, joining group: TabGroup.ID? = nil) {
        let inherited = source?.inheritedSettings()
        // The tab's own OSC 7 directory first: libghostty's inherited pwd can
        // lag it under load, and the new tab then opened in ~.
        let known = source?.workingDirectory
        // Settings ▸ General: new tabs in the current tab's folder, or home.
        let directory = Settings.shared.newTabDirectory == .home ? nil : known ?? inherited?.workingDirectory
        let terminal = TerminalView(workingDirectory: directory, fontSize: inherited?.fontSize)
        addTab(
            terminal, .here, after: tab(containing: source), in: directory,
            joining: group.map { .join($0) })
    }

    /// `opening`: whether a folder was asked for or just another tab
    /// (`NewTabGroup.Opening`). `in directory`: where the tab starts, for a
    /// group bound to that folder. `joining`: settled already (an island's
    /// own +, a restored session); nil leaves the island to `NewTabGroup`.
    package func addTab(
        _ terminal: TerminalView, _ opening: NewTabGroup.Opening = .here, agent: Agent? = nil, after anchor: Tab?,
        in directory: String? = nil, joining placement: NewTabGroup.Placement? = nil
    ) {
        let tab = Tab(terminal: terminal, agent: agent)
        wire(terminal, in: tab)

        installHost(for: tab)
        let placement = placement ?? store.placementForNewTab(opening, after: anchor, in: directory)
        // `.ask` opens the tab outside the island and asks afterwards: the
        // tab is what you pressed + for, and a question you can ignore
        // should never stand between you and a prompt.
        store.insert(tab, after: anchor, joining: { if case .join(let id) = placement { id } else { nil } }())
        peek.relayout()
        if case .ask(let id) = placement, let group = store.group(id) { askNewTabGroup(for: tab, in: group) }
    }

    /// The view that lays out `tab`'s panes, made and put in the body.
    package func installHost(for tab: Tab) {
        let host = SplitHostView(dividerColor: Self.paneDivider, dimColor: Self.paneDim)
        host.onRatioChange = { [weak self, weak tab] path, ratio in
            guard let self, let tab else { return }
            tab.setSplits(tab.splits.settingRatio(ratio, at: path))
            self.refreshHost(tab)
        }
        host.makeBlockFrame = { [weak self] pane in
            guard let self else { return NSView() }
            return BlockFrameView(blocks: self.blocks(of: pane), cellHeight: { [weak pane] in pane?.cellSize.height ?? 0 })
        }
        host.makeScrollMap = { [weak self] pane in
            guard let self, let theme = self.theme else { return NSView() }
            let map = NSHostingView(
                rootView: ScrollMapView(
                    blocks: self.blocks(of: pane), theme: theme,
                    scroll: { [weak pane] lines in
                        guard lines != 0 else { return }
                        pane?.perform(binding: "scroll_page_lines:\(lines)")
                    }))
            return map
        }
        host.makeHeader = { [weak self, weak tab] pane in
            guard let self, let tab, let theme = self.theme else { return NSView() }
            return NSHostingView(
                rootView: PaneHeaderView(
                    tab: tab, pane: pane, store: self.store, blocks: self.blocks(of: pane), theme: theme,
                    actions: self.paneHeaderActions(for: tab)))
        }
        host.translatesAutoresizingMaskIntoConstraints = false
        container.addSubview(host)
        NSLayoutConstraint.activate([
            host.topAnchor.constraint(equalTo: container.topAnchor),
            host.leadingAnchor.constraint(equalTo: container.leadingAnchor),
            host.trailingAnchor.constraint(equalTo: container.trailingAnchor),
            host.bottomAnchor.constraint(equalTo: container.bottomAnchor),
        ])
        hosts[tab.id] = host
        refreshHost(tab)
    }

    /// `tab`'s panes and host taken out of this window, nothing closed —
    /// the tab is going to another one (TERM-G3). Returns the panes' ledgers.
    package func releaseViews(of tab: Tab) -> [ObjectIdentifier: PaneBlocks] {
        var blocks: [ObjectIdentifier: PaneBlocks] = [:]
        for pane in tab.terminals {
            let key = ObjectIdentifier(pane)
            if let ledger = paneBlocks.remove(pane) { blocks[key] = ledger }
            pane.removeFromSuperview()
        }
        hosts[tab.id]?.removeFromSuperview()
        hosts[tab.id] = nil
        return blocks
    }

    /// A tab from another window: its ledgers kept, its panes wired to
    /// this one, a host of its own here.
    package func adoptViews(of tab: Tab, blocks: [ObjectIdentifier: PaneBlocks]) {
        for pane in tab.terminals {
            if let ledger = blocks[ObjectIdentifier(pane)] { paneBlocks[pane] = ledger }
        }
        for pane in tab.terminals { wire(pane, in: tab) }
        installHost(for: tab)
    }

    /// Connects one pane to its tab and the window. The tab's title and
    /// directory follow the focused pane; events and attention are the tab's.
    /// A pane's ledger, made the first time anything asks for it.
    package func blocks(of pane: TerminalView?) -> PaneBlocks {
        guard let pane else { return PaneBlocks() }
        if let existing = paneBlocks[pane] { return existing }
        let blocks = PaneBlocks()
        blocks.onCommandFinished = { [weak self, weak pane] block in
            self?.history.record(block, folder: pane?.workingDirectory)
            // An agent's command ending: 2 s on, one census says whether it went (6.9).
            if let pane { LeftBehindLedger.shared.commandFinished(in: pane.processTag) }
        }
        paneBlocks[pane] = blocks
        return blocks
    }

    package func wire(_ pane: TerminalView, in tab: Tab) {
        // A pane come from another tab brings what it runs.
        tab.noteCommand(paneBlocks[pane]?.ledger.running?.command, in: pane, since: nil)
        pane.onTitleChange = { [weak self, weak tab, weak pane] title in
            // Every pane's ledger, not only the focused one's: a build left
            // running in a split still wants its blocks recorded.
            self?.blocks(of: pane).titleChanged(title, cwd: pane?.workingDirectory)
            if let self, let tab, let pane { tab.noteCommand(self.blocks(of: pane).ledger.running?.command, in: pane) }
            guard let tab, tab.terminal === pane else { return }
            tab.shellTitle = title
        }
        let noteFirstLine = { [weak self, weak pane] in
            guard let self, let pane else { return }
            let line = pane.untyped.flatMap { $0.gaveUp ? $0.line : nil }
            if self.blocks(of: pane).untypedLine != line { self.blocks(of: pane).untypedLine = line }
        }
        pane.onFirstLine = noteFirstLine
        noteFirstLine()
        pane.onWorkingDirectoryChange = { [weak tab, weak pane] directory in
            guard let tab, tab.terminal === pane else { return }
            tab.workingDirectory = directory
        }
        pane.onFocus = { [weak self, weak tab, weak pane] in
            guard let self, let tab, let pane, tab.splits.contains(pane) else { return }
            tab.focus(pane)
            self.refreshHost(tab)
            if self.store.selectedID == tab.id {
                self.bindSearchBar(to: pane)
                self.noteTabVisit()
            }
            // An island's mirror follows each tab's focused pane.
            self.keyMirror.refresh()
        }
        pane.onTouches = { [weak self] fingers, y, ended in
            guard let self, self.peek.wantsTouches(fingers) else { return false }
            self.peek.touched(fingers: fingers, y: y, ended: ended)
            return true
        }
        pane.onSearchRequest = { [weak self, weak pane] needle in
            guard let self, let pane else { return }
            self.showSpotlight(for: pane, needle: needle)
        }
        pane.onSelectionChanged = { [weak self, weak pane] in
            guard let self, let pane, self.store.selected?.terminals.contains(where: { $0 === pane }) == true else {
                return
            }
            self.showSelectionBar(for: pane)
        }
        pane.onOpenLink = { [weak self, weak tab, weak pane] text in
            guard let self, let tab else { return false }
            let directories = [pane?.workingDirectory, tab.workingDirectory, self.diff.root?.path].compactMap { $0 }
            // Decided now, done a turn later: libghostty sends a ⌘-click's
            // link from inside ghostty_surface_mouse_button with the
            // surface locked (1.4), and the editor or the browser taking
            // the keyboard makes this pane resign it —
            // ghostty_surface_set_focus waits for that lock, for good.
            if let link = FileLink.resolve(text, in: directories) {
                DispatchQueue.main.async { [weak self] in self?.openInEditor(link.url, line: link.line) }
                return true
            }
            // A web link: here when Settings ▸ Browser says so.
            guard let url = URL(string: text), BrowserLinks.opensInside(url, policy: Settings.shared.browserLinks) else { return false }
            DispatchQueue.main.async { [weak self, weak tab] in
                guard let self, let tab else { return }
                // `browser.linksOpenIn`: the size the browser opens in, or its own.
                self.openLinkInBrowser(url, for: tab)
            }
            return true
        }
        pane.onEvent = { [weak self, weak tab, weak pane] event in
            guard let self, let tab else { return }
            self.blocks(of: pane).handle(event)
            if case .commandFinished = event, let pane { tab.noteCommand(self.blocks(of: pane).ledger.running?.command, in: pane) }
            // An archive command's end (#61): its exit code decides the removal.
            if case .commandFinished(let exit, _) = event, let pane { self.taskScripts.commandFinished(in: pane, exit: exit) }
            self.noteAttentionSignal(event, from: pane)
            // The pane that asks is the one the Inbox reads and answers.
            let settings = Settings.shared
            switch event {
            case .bell where settings.bellMarks, .notification: tab.askingPane = pane
            default: break
            }
            let wasWorking = tab.activity.isWorking
            defer { self.checkpointIfTurnEnded(event, in: tab, pane: pane, wasWorking: wasWorking) }
            // Assigned only when it changed: a build reporting the same
            // percentage many times a second redraws no tab.
            var activity = tab.activity
            let raised = activity.handle(
                event, visible: self.isVisible(tab), longCommand: settings.longCommandSeconds, bellMarks: settings.bellMarks)
            if activity != tab.activity { tab.activity = activity }
            if raised {
                // The pane that raised it: its header says it, going to the tab goes to it.
                if let pane { tab.marked(by: pane) }
                // While focusing on one island, another group's notice waits
                // — unless its agent is blocked on you.
                self.notifyUnlessHeld(tab)  // T1 too, by any mark
            }
            // A failure for want of space (disk 6.9): after the command's own mark.
            if case .commandFinished(let exit, _) = event, let pane { self.diskCommandFinished(exit: exit, in: pane, of: tab) }
            if event == .bell, !tab.isMuted, self.isVisible(tab), settings.bellSounds { NSSound.beep() }
            self.updateAttentionBadge()
        }
        pane.onClose = { [weak self, weak tab, weak pane] _ in
            // The shell exiting (you typed exit) closes silently; Ghostty's ⌘W
            // (close_surface) asks, and a pinned tab ignores it. libghostty
            // can call this a moment before it marks the process exited, so
            // look again shortly before deciding it was ⌘W.
            Task { @MainActor [weak self, weak tab, weak pane] in
                for attempt in 0...4 {
                    if attempt > 0 { try? await Task.sleep(nanoseconds: 50_000_000) }
                    guard let self, let tab, let pane else { return }
                    if pane.processExited {
                        self.removePane(pane, from: tab)
                        return
                    }
                }
                guard let self, let tab, let pane, !self.store.isClosing(tab) else { return }
                if tab.isSplit {
                    self.closePane(pane, in: tab)
                } else if !tab.isPinned {
                    self.closeTab(tab)
                }
            }
        }
    }

    /// The view laying out `tab`'s panes.
    package func host(of tab: Tab) -> SplitHostView? { hosts[tab.id] }

    package func refreshHost(_ tab: Tab) {
        hosts[tab.id]?.update(tree: tab.splits, focused: tab.terminal, zoomed: tab.zoomed)
    }

    /// The tab `pane` is in.
    package func tab(containing pane: TerminalView?) -> Tab? {
        guard let pane else { return nil }
        return store.liveTabs.first { $0.splits.contains(pane) }
    }

    // MARK: Splits

    /// The tab a split command acts on: `source`'s, else — none named —
    /// the selected one. A pane in no tab (a Docker page's container
    /// shell) has none: Ghostty's ⌘D there splits nothing.
    private func splitTab(_ source: TerminalView?) -> Tab? {
        guard let source else { return store.selected }
        return tab(containing: source)
    }

    /// Splits `source` (else the selected tab's focused pane): a new pane
    /// on `direction`'s side, in the same directory, with the keyboard.
    package func split(_ source: TerminalView?, _ direction: SplitTree<TerminalView>.Direction) {
        guard let tab = splitTab(source) else { return }
        let from = source.flatMap { tab.splits.contains($0) ? $0 : nil } ?? tab.terminal
        let inherited = from.inheritedSettings()
        // A pane of a Terminal in this context is pinned as its sibling is.
        // A container pane's split is another shell in its container.
        let pane =
            containerSplit(of: from, fontSize: inherited.fontSize)
            ?? TerminalView(
                workingDirectory: from.workingDirectory ?? inherited.workingDirectory, fontSize: inherited.fontSize, environment: from.environment,
                kubePin: from.kubePin, kubePinLost: from.kubePinLost)
        wire(pane, in: tab)
        tab.zoomed = nil
        tab.setSplits(tab.splits.inserting(pane, at: from, direction))
        refreshHost(tab)
        if store.selectedID == tab.id { window?.makeFirstResponder(pane) } else { tab.focus(pane) }
    }

    /// Moves the keyboard to the pane beside `source`'s. Unzooms.
    @discardableResult
    package func focusSplit(from source: TerminalView?, _ focus: SplitTree<TerminalView>.Focus) -> Bool {
        guard let tab = splitTab(source),
            let next = tab.splits.neighbor(of: source.flatMap { tab.splits.contains($0) ? $0 : nil } ?? tab.terminal, focus)
        else { return false }
        tab.zoomed = nil
        refreshHost(tab)
        window?.makeFirstResponder(next)
        return true
    }

    /// Ghostty's resize_split: `points` toward `direction`.
    package func resizeSplit(_ source: TerminalView?, toward direction: SplitTree<TerminalView>.Direction, points: Double) {
        guard let tab = splitTab(source), let host = hosts[tab.id] else { return }
        let size = direction.axis == .horizontal ? host.bounds.width : host.bounds.height
        guard size > 0 else { return }
        tab.setSplits(tab.splits.resizing(source ?? tab.terminal, toward: direction, by: points / Double(size)))
        refreshHost(tab)
    }

    package func equalizeSplits(_ source: TerminalView?) {
        guard let tab = splitTab(source) else { return }
        tab.setSplits(tab.splits.equalized())
        refreshHost(tab)
    }

    /// The focused pane alone, filling the tab — or back to all of them.
    package func toggleSplitZoom(_ source: TerminalView?) {
        guard let tab = splitTab(source), tab.isSplit else { return }
        let pane = source.flatMap { tab.splits.contains($0) ? $0 : nil } ?? tab.terminal
        tab.zoomed = tab.zoomed == nil ? pane : nil
        refreshHost(tab)
        window?.makeFirstResponder(pane)
    }

    /// ⌘W on a pane of a split tab: closes it, asking first only if
    /// something runs in it (closing the whole tab always asks).
    package func closePane(_ pane: TerminalView, in tab: Tab) {
        guard tab.isSplit else { return closeTab(tab) }
        // A terraform write in it asks whatever else is said (4.8).
        let guarded = terraformCloseGuard(tabs: [tab], panes: [pane], path: .pane) { [weak self, weak tab, weak pane] in
            guard let self, let tab, let pane else { return }
            self.removePane(pane, from: tab)
        }
        if guarded { return }
        // A pane with tagged survivors counts as needing the question (D-16).
        guard pane.needsConfirmClose || Self.hasSurvivors([pane]), let window else { return removePane(pane, from: tab) }
        Task { @MainActor [weak self, weak tab, weak pane] in
            guard let self, let tab, let pane else { return }
            let survivors = await self.closeSurvivors([pane])
            guard tab.splits.contains(pane) else { return }
            let alert = NSAlert()
            alert.messageText = "Close this pane?"
            alert.informativeText = [pane.needsConfirmClose ? "Something is still running in it. Closing kills it." : "", survivors.said]
                .filter { !$0.isEmpty }.joined(separator: "\n\n")
            alert.addButton(withTitle: "Close Pane")
            alert.addButton(withTitle: "Cancel")
            let boxes = Self.survivorBoxes(survivors)
            alert.accessoryView = boxes?.0
            alert.beginSheetModal(for: window) { [weak self, weak tab, weak pane] response in
                guard response == .alertFirstButtonReturn, let self, let tab, let pane else { return }
                self.removePane(pane, from: tab)
                self.settleSurvivors(boxes?.1 ?? [])
            }
        }
    }

    /// What a pane's header does, for `tab`'s panes: each action names its
    /// own pane or port.
    package func paneHeaderActions(for tab: Tab) -> PaneHeaderActions {
        PaneHeaderActions(
            copyOutput: { [weak self] in self?.copyOutput(of: $0) },
            freePort: { [weak self] port, pane in self?.freePort(port, in: pane) },
            rerun: { [weak self] in self?.rerun(in: $0) },
            splitRight: { [weak self] in self?.split($0, .right) },
            splitDown: { [weak self] in self?.split($0, .down) },
            zoom: { [weak self] in self?.toggleSplitZoom($0) },
            close: { [weak self] pane in
                guard let self, let tab = self.tab(containing: pane) else { return }
                self.closePane(pane, in: tab)
            },
            openPort: { [weak self, weak tab] port in
                guard let url = port.url else { return }
                self?.openLink(url, for: tab)
            },
            showForwards: { [weak self] in self?.showKubernetesForwards() },
            showInActivity: { [weak self, weak tab] port in
                // 6.12: Listening with that port selected — its holder's row.
                self?.showInActivity(.port(port.port, proto: port.proto, pid: port.pid > 0 ? port.pid : nil, tab: tab?.id))
            },
            toggleLock: { [weak self] pane in self?.setInputLock(!pane.inputLocked, on: pane) },
            stopMirror: { [weak self] in self?.stopKeyMirror() },
            copyBridgeLine: { [weak self] hint, pane in self?.copyBridgeLine(hint, in: pane) },
            startAgentAgain: { [weak self] pane in self?.startAgentAgain(in: pane) },
            typeFirstLineAgain: { [weak self] pane in
                self?.typeFirstLineAgain(in: pane)
                self?.window?.makeFirstResponder(pane)
            },
            showPromptQueue: { [weak self] pane in self?.showPromptQueue(for: pane) },
            newAPIRequest: { [weak self] port in if let url = port.url { self?.newAPIRequest(to: url) } },
            askWhy: { [weak self] pane in self?.askWhyFailed(in: pane) },
            rename: { [weak self] pane in self?.showPaneRename(for: pane) },
            allowTaskProposals: { AgentTaskMCP.allowAgain(pane: $0.processTag) },
            needs: { [weak self, weak tab] pane, need in tab.flatMap { self?.host(of: $0) }?.setNeed(need, of: pane) })
    }

    /// Takes `pane` out of `tab` — the tab itself when it was its last pane.
    /// A pane no longer in the tab is left alone: a close confirmed in a
    /// sheet, or an exit noticed late, after the pane had already gone
    /// would otherwise close the tab — and the panes left in it — unasked.
    /// Moves a running pane out of `tab` and into `target`, beside its
    /// focused pane.
    ///
    /// The only way to make a split out of something already running —
    /// ⌘D makes an empty one. The view is reparented rather than
    /// recreated: the pty, the scrollback and whatever is in it have to
    /// survive, which is the whole point.
    package func movePane(_ pane: TerminalView, from tab: Tab, into target: Tab, _ direction: SplitTree<TerminalView>.Direction) {
        guard tab !== target, target.splits.contains(target.terminal) else { return }
        let rest = tab.splits.removing(pane)
        // Out of the old tab's tree and its host before it joins another:
        // a view in two trees would be framed by both. Its command ledger
        // is keyed by the pane, so that follows it on its own.
        pane.removeFromSuperview()
        if let rest {
            tab.setSplits(rest)
            refreshHost(tab)
        } else {
            // It was the tab's only pane, so the tab goes with it — but
            // the pane itself lives on, so nothing is closed.
            store.remove(tab)
            hosts[tab.id]?.removeFromSuperview()
            hosts[tab.id] = nil
        }
        wire(pane, in: target)
        target.zoomed = nil
        target.setSplits(target.splits.inserting(pane, at: target.terminal, direction))
        store.select(target)
        refreshHost(target)
        window?.makeFirstResponder(pane)
        peek.relayout()
    }

    package func removePane(_ pane: TerminalView, from tab: Tab) {
        guard tab.splits.contains(pane) else { return }
        guard tab.isSplit, let rest = tab.splits.removing(pane) else { return removeTab(tab) }
        let wasFocused = tab.terminal === pane
        retireForLeftBehind(pane, of: tab)
        pane.close()
        pane.removeFromSuperview()
        paneBlocks.remove(pane)
        tab.setSplits(rest)
        refreshHost(tab)
        if wasFocused, store.selectedID == tab.id { window?.makeFirstResponder(tab.terminal) }
        keyMirror.refresh()
        updateGroupBars()
    }

    /// Opens a tab after the selected one, starting in `directory` — and
    /// starting `agent` in it, if given.
    /// `startAgent: false` makes an agent tab without starting the agent
    /// (the E2E scenarios use it; nothing else should).
    /// `command`: what starts the agent, when not its plain command (a resume).
    /// `setup`: New Task's setup command, typed first — the agent only once
    /// it succeeded (`TaskSetup.firstLine`).
    /// `mode`: New Task's permission mode, over Settings' (ERA-N6).
    /// `isolation`: New Task's choice (`AgentSandbox`).
    package func newTab(
        in directory: URL, agent: Agent? = nil, startAgent: Bool = true, command: String? = nil, setup: String = "", arguments: String = "",
        mode: String? = nil, isolation: AgentIsolation = .none
    ) {
        _ = openTab(
            in: directory, agent: agent, startAgent: startAgent, command: command, setup: setup, arguments: arguments, mode: mode, isolation: isolation)
    }

    /// `newTab(in:agent:…)`, saying which tab it opened.
    private func openTab(
        in directory: URL, agent: Agent?, startAgent: Bool = true, command: String? = nil, setup: String = "", arguments: String = "", mode: String? = nil,
        isolation: AgentIsolation = .none
    ) -> Tab? {
        let fontSize = store.selected?.terminal.inheritedSettings().fontSize
        let start = agent.map { agentCommand($0, base: command, in: directory, arguments: arguments, mode: mode, isolation: isolation) }
        let input = TaskSetup.firstLine(setup: setup, agent: startAgent ? start?.line : nil).map { $0 + "\n" }
        let terminal = TerminalView(workingDirectory: directory.path, initialInput: input, fontSize: fontSize)
        note(start, in: terminal)
        addTab(terminal, .folder, agent: agent, after: store.selected, in: directory.path)
        if agent != nil, startAgent { Start.shared.note(.agentTabStarted) }
        return tab(containing: terminal)
    }

    /// What starts `agent` in `directory`: its command (`base`, else its
    /// plain one) with Settings ▸ Agents' arguments, and — in a checkout
    /// with a production root — Terraform's writes denied for this launch
    /// (`TerraformAgentGuard`, analysis 3.4), and mass process kills denied
    /// (`AgentKillGuard`, ACT-N3), both in one set of rules
    /// (`AgentDenials`), with the policy profiles that apply (`AgentPolicy`,
    /// ERA-N6: the production cluster's where its kubectl reaches one —
    /// `kubePin`, the tab's pin; `kubeLost`, a pin that couldn't be
    /// restored). `arguments`: a New Task preset's, after Settings ▸
    /// Agents' (GIT-N10); `mode`: New Task's permission mode, over Settings'.
    /// `isolation`: the task's Isolation (`AgentSandbox`) — the agent's own
    /// sandbox in Overterm's `--settings` where it takes one, said by
    /// `sandbox` (the pane's chip) either way. A `base` (a resume) is made
    /// with the same launch: `sandboxedLaunch`. Refused, with nothing to
    /// type, when what is denied it can't be given to it.
    package func agentCommand(
        _ agent: Agent, base: String? = nil, in directory: URL, arguments: String = "", kubePin: KubeTerminalPin? = nil, kubeLost: Bool = false,
        mode: String? = nil, isolation: AgentIsolation = .none
    ) -> AgentStart {
        agentCommand(
            AgentStartRequest(
                agent: agent, base: base, directory: directory, arguments: arguments, kubePin: kubePin, kubeLost: kubeLost, mode: mode, isolation: isolation))
    }

    package func agentCommand(_ request: AgentStartRequest) -> AgentStart {
        let agent = request.agent
        let directory = request.directory
        let launch = TerraformAgentGuards.shared.launch(for: agent, in: directory)
        let admin = agent == .gemini && AgentLaunchFiles.geminiAdminPoliciesDefined()
        let kills = AgentKillGuard.launch(for: agent, enabled: Settings.shared.agentKillGuard, geminiAdminPolicies: admin)
        let on = Settings.shared.agentPolicyProfiles
        let profiles = AgentPolicy.applicable(
            on: on, reachesProductionCluster: on.contains(.productionClusterWrites) && agentReachesProductionCluster(pin: request.kubePin, lost: request.kubeLost))
        let policy = AgentPolicy.launch(for: agent, profiles: profiles, geminiAdminPolicies: admin)
        let extra = TaskPreset.argumentsLine(request.arguments)
        let (made, sandbox) = sandboxedLaunch(for: agent, in: directory, mode: request.mode, isolation: request.isolation, arguments: extra)
        var agentLaunch = made
        if !extra.isEmpty { agentLaunch.arguments = (agentLaunch.arguments + " " + extra).trimmingCharacters(in: .whitespaces) }
        let command = request.base ?? agent.command(agentLaunch)
        var denials = AgentDenials()
        if launch == .denied { denials = denials + TerraformAgentGuard.denials }
        if kills == .denied { denials = denials + AgentKillGuard.denials }
        if case .denied(let denied) = policy { denials = denials + AgentPolicy.denials(denied) }
        do {
            let line = try denials.line(command, agent: agent)
            return AgentStart(command: line, launch: launch, kills: kills, policy: policy, sandbox: sandbox, request: request)
        } catch {
            GhosttyRuntime.logger.error("\(agent.rawValue, privacy: .public) not started, its denials not written: \(error.why, privacy: .public)")
            return AgentStart(refused: error, request: request)
        }
    }

    /// Settings' launch of `agent`, with its own sandbox for `directory`'s
    /// checkout when `isolation` asks and the agent takes one.
    /// `arguments`: the task's own, after Settings': a flag among them that
    /// picks the agent's sandbox itself makes the launch `.conflicting`.
    package func sandboxedLaunch(for agent: Agent, in directory: URL, mode: String? = nil, isolation: AgentIsolation, arguments: String = "") -> (
        AgentLaunch, AgentSandbox.Launch
    ) {
        guard isolation == .sandbox else { return (Settings.shared.launch(for: agent, mode: mode, task: arguments), .none) }
        let profile = AgentSandbox.profile(in: directory, loopback: Settings.shared.agentSandboxLoopback)
        let line = [Settings.shared.launchArguments(for: agent, mode: mode), arguments].filter { !$0.isEmpty }.joined(separator: " ")
        let sandbox = AgentSandbox.launch(for: agent, isolation: isolation, profile: profile, arguments: line)
        guard case .sandboxed = sandbox else { return (Settings.shared.launch(for: agent, mode: mode, task: arguments), sandbox) }
        return (Settings.shared.launch(for: agent, mode: mode, sandbox: profile, task: arguments), sandbox)
    }

    /// Whether an agent started now reaches a production cluster with a
    /// plain kubectl: its pin's context, else — with Kubernetes on — the
    /// files' current context. A context is production only when marked so;
    /// with one marked and the files not read yet, yes — the safe side, as
    /// Terraform's guard — and read for the next launch.
    package func agentReachesProductionCluster(pin: KubeTerminalPin?, lost: Bool) -> Bool {
        let settings = Settings.shared
        // A pin says where it goes on its own; the files are read only with Kubernetes on.
        guard settings.kubernetesEnabled || pin != nil || lost else { return false }
        let ambient = KubeAmbientContexts.shared
        if let known = KubePaneWarning.reachesProduction(
            pin: pin, lost: lost, ambient: ambient.list, settings: settings.kubernetesContexts,
            notRead: settings.marksNotRead[SettingsMarks.contexts] != nil)
        {
            return known
        }
        Task { await ambient.readOnce() }
        return true
    }

    /// An agent's tab (or a shell's), pinned as Terminal in this context
    /// pins one: New Task's, its agent's kubectl going to `kubePin`'s context.
    package func newTab(
        in directory: URL, agent: Agent?, environment: [String: String], kubePin: KubeTerminalPin, setup: String = "", arguments: String = "",
        mode: String? = nil, isolation: AgentIsolation = .none
    ) {
        let fontSize = store.selected?.terminal.inheritedSettings().fontSize
        let start = agent.map { agentCommand($0, in: directory, arguments: arguments, kubePin: kubePin, mode: mode, isolation: isolation) }
        let terminal = TerminalView(
            workingDirectory: directory.path, initialInput: TaskSetup.firstLine(setup: setup, agent: start?.line).map { $0 + "\n" }, fontSize: fontSize,
            environment: environment, kubePin: kubePin)
        note(start, in: terminal)
        addTab(terminal, .folder, agent: agent, after: store.selected, in: directory.path)
        if agent != nil { Start.shared.note(.agentTabStarted) }
        followKubernetesPins()
    }

    /// A shell tab after the selected one, in `directory`, its shell
    /// started with `environment` over the app's own — a Terminal in this
    /// context's `KUBECONFIG` — and pinned to `kubePin`'s context.
    /// `command`, when given, is typed as soon as its shell starts.
    @discardableResult
    /// `typing`: a line typed at the prompt and left there — no Return, the person's to press.
    package func newTab(in directory: URL, environment: [String: String], kubePin: KubeTerminalPin?, running command: String? = nil, typing: String? = nil)
        -> Tab?
    {
        let fontSize = store.selected?.terminal.inheritedSettings().fontSize
        let terminal = TerminalView(
            workingDirectory: directory.path, initialInput: command.map { $0 + "\n" } ?? typing, fontSize: fontSize, environment: environment, kubePin: kubePin)
        addTab(terminal, .folder, agent: nil, after: store.selected, in: directory.path)
        if kubePin != nil { followKubernetesPins() }
        return tab(containing: terminal)
    }

    /// A shell tab after the selected one, in `directory`, that runs
    /// `command` as soon as its shell starts — as an agent tab starts its agent.
    package func newTab(in directory: URL, running command: String) {
        let fontSize = store.selected?.terminal.inheritedSettings().fontSize
        let terminal = TerminalView(workingDirectory: directory.path, initialInput: command + "\n", fontSize: fontSize)
        addTab(terminal, .folder, agent: nil, after: store.selected, in: directory.path)
    }

    /// A shell tab after the selected one, in `directory`, with `command`
    /// typed as its shell starts and left there: Return is the person's
    /// (Activity's read route, which asks for a password).
    package func newTab(in directory: URL, typing command: String) {
        let fontSize = store.selected?.terminal.inheritedSettings().fontSize
        let terminal = TerminalView(workingDirectory: directory.path, initialInput: command, fontSize: fontSize)
        addTab(terminal, .folder, agent: nil, after: store.selected, in: directory.path)
    }

    // MARK: Attention

    /// Actually in front of you: selected, in the key window, app active.
    package func isVisible(_ tab: Tab) -> Bool {
        NSApp.isActive && window?.isKeyWindow == true && store.selectedID == tab.id
    }

    /// The selected tab has been seen once the window is in front.
    private func markSelectedSeen() {
        showSelectedApproval()
        showHeldClipboard()
        guard let tab = store.selected, isVisible(tab) else { return }
        pageProblemsSeen(of: tab)
        guard tab.activity.needsAttention else { return }
        Start.shared.note(.waitingTabSelected(tab.id))
        tab.activity.seen()
        AttentionNotifier.withdraw(tab: tab)
        updateAttentionBadge()
    }

    /// A container of `tab`'s checkout went wrong on its own: marked as a
    /// failed command is, and told while you are elsewhere.
    package func markContainerFailure(_ note: String, on tab: Tab) {
        if tab.activity.containerFailed(note, visible: isVisible(tab)) { notifyUnlessHeld(tab) }
        updateAttentionBadge()
    }

    /// What `tab`'s checkout deploys failed in its bound namespace
    /// (KubeAttention): marked as a failed command is, told while you are
    /// elsewhere — Ask Why on the mark (its menu, the Inbox).
    /// A tab whose mark is something else's (an agent waiting, a failed
    /// command) keeps it, but the failure is still told — the bound
    /// checkout's agent waiting after a deploy is where it matters most.
    package func markClusterFailure(_ note: String, on tab: Tab) {
        let visible = isVisible(tab)
        if tab.activity.clusterFailed(note, visible: visible) {
            notifyUnlessHeld(tab)
        } else if tab.activity.clusterNewsUnderOtherMark(visible: visible) {
            clusterNotices += 1
            notifyUnlessHeld(tab, note: note, mark: .failed)
        }
        updateAttentionBadge()
    }

    /// An agent run in `tab` ended and left processes running (6.9, D-17):
    /// the tab's note, told while you are elsewhere — off with
    /// `activity.leftBehindNotice`.
    package func markLeftBehind(_ note: String, on tab: Tab) {
        guard Settings.shared.activityLeftBehindNotice else { return }
        if tab.activity.leftBehind(note, visible: isVisible(tab)) { notifyUnlessHeld(tab) }
        updateAttentionBadge()
    }

    /// A pane of `tab` asks for a Terraform write (3.3), or no longer does
    /// (`ask` nil): the tab marked waiting with what it asks — looked at or
    /// not — and, for an agent's ask, told while you are elsewhere; the
    /// mark goes when the ask does. Nothing answers it.
    package func markTerraformAsk(_ ask: TerraformAsk?, on tab: Tab) {
        guard tab.terraformAsk != ask else { return }
        let before = tab.terraformAsk
        tab.terraformAsk = ask
        if let ask {
            let raised = tab.activity.terraformAsked(ask.summary, visible: isVisible(tab))
            if raised, tab.agent != nil || ask.prompt.isAgents { notifyUnlessHeld(tab) }
            if raised { noteMarkRaised(on: tab) }
        } else if before != nil, tab.activity.terraformAnswered() {
            AttentionNotifier.withdraw(tab: tab)
        }
        updateAttentionBadge()
    }

    /// A cluster mark came or went: the Dock badge, the menu bar, the Inbox.
    package func kubernetesAttentionChanged() { updateAttentionBadge() }

    package func updateAttentionBadge() {
        Self.attentionCountsChanged()
        // This window's own: its card's Open Inbox opens this window's Inbox.
        let needsYou = store.tabs.contains { tab in tab.activity.needsAttention }
        if sidebarPanel.needsYou != needsYou { sidebarPanel.needsYou = needsYou }
        if inboxItem?.isCollapsed == false { refreshInbox() }
        // A turn started or ended, a tab closed: the Mac kept awake or not.
        AgentTurnAwake.shared.report(ObjectIdentifier(self), tabs: store.liveTabs)
    }

    /// Brings up a tab a notification was about — into the strip first:
    /// its island off the shelf, expanded, focus left (`TabStore.reveal`).
    package func reveal(tabID: UUID) {
        guard let tab = store.tabs.first(where: { $0.id == tabID }) else { return }
        store.reveal(tab)
        // To the pane that wants you, not only its tab (TERM-U8).
        if let pane = tab.markedTerminal ?? tab.askingPane, tab.terminals.contains(where: { $0 === pane }) {
            tab.focus(pane)
            if store.selectedID == tab.id { window?.makeFirstResponder(pane) }
            refreshHost(tab)
        }
        window?.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    // MARK: Claude sessions

    /// What the rail draws: the panels' order, and the toggles that show them.
    package static let sidebarPanelKeys: Set<String> = [
        "general.sidebarOrder", "general.sidebarRail", "general.sessions", "general.snippets", "general.verticalTabs",
    ]

    /// The column's limits, from the rail's width — which Compact changes.
    /// With the panel put away by its icon, the rail's width alone: no
    /// divider to drag out a panel that isn't there.
    private static func sizeSidebar(_ item: NSSplitViewItem, panelHidden: Bool = false) {
        item.minimumThickness = panelHidden ? SidebarRail.width : SidebarRail.minimumSidebarWidth
        item.maximumThickness = panelHidden ? SidebarRail.width : 520 + SidebarRail.width
    }

    package func sizeSidebarColumn() {
        guard let sidebarItem else { return }
        Self.sizeSidebar(sidebarItem, panelHidden: sidebarPanel.panelHidden)
    }

    /// The column's width with its panel, kept while the panel is put away
    /// by its icon — and across launches, the columns' autosave having only
    /// the rail's width then.
    private static let sidebarPanelWidthKey = "sidebarPanelWidth"

    /// The panel beside the rail is on screen: the column open and the
    /// panel not put away by its icon. What every panel's visibility asks.
    package var sidebarPanelOnScreen: Bool { sidebarItem?.isCollapsed == false && !sidebarPanel.panelHidden }

    /// The panel put away by its icon, or back: the column narrowed to the
    /// rail, or given back the width it had — then every panel told.
    package func applySidebarPanelHidden(_ hidden: Bool) {
        guard let sidebarItem else { return }
        let width = sidebarItem.viewController.view.frame.width
        if hidden, !sidebarItem.isCollapsed, width > SidebarRail.width + 1 {
            AppEnvironment.defaults.set(Double(width), forKey: Self.sidebarPanelWidthKey)
        }
        Self.sizeSidebar(sidebarItem, panelHidden: hidden)
        if !hidden, !sidebarItem.isCollapsed {
            let kept = AppEnvironment.defaults.double(forKey: Self.sidebarPanelWidthKey)
            let wanted = min(max(kept > 0 ? kept : 260, sidebarItem.minimumThickness), sidebarItem.maximumThickness)
            split.splitView.setPosition(wanted, ofDividerAt: 0)
            givePanelWidthBack(wanted)
        }
        split.splitView.layoutSubtreeIfNeeded()
        // The keyboard in the panel that went: back to the terminal.
        if hidden, focusedColumn == .sidebar, window?.firstResponder !== sidebarKeyTarget?() {
            isEditorZoomed ? editor?.focus() : focusSelectedTerminal()
        }
    }

    /// The panel's width given back again once the column has settled: a
    /// column shut by ⌘B and opened with its panel (View ▸ Overgit) is
    /// opened at the rail's width, and the split view applies that — or
    /// ⌘B's animation, still running, lands — after `setPosition`, leaving
    /// the column at its minimum. Only a column left at its minimum is
    /// moved, so a divider dragged meanwhile is never fought.
    private func givePanelWidthBack(_ wanted: CGFloat, tries: Int = 0) {
        DispatchQueue.main.asyncAfter(deadline: .now() + (tries == 0 ? 0 : 0.15)) { [weak self] in
            guard let self, let item = self.sidebarItem, !item.isCollapsed, !self.sidebarPanel.panelHidden else { return }
            let width = item.viewController.view.frame.width
            if width < wanted - 1, width <= item.minimumThickness + 1 { self.split.splitView.setPosition(wanted, ofDividerAt: 0) }
            if tries < 4 { self.givePanelWidthBack(wanted, tries: tries + 1) }
        }
    }

    /// A panel's own key (⌥⌘G, ⌥⌘N, ⌥⌘B…) pressed with that panel on
    /// screen and the keyboard in it: put away, as its icon does (VS Code's
    /// view keys toggle). Only from the menu or its key — a call from code
    /// (a row, a link, the palette) always shows.
    package func hidesShownPanel(_ panel: SidebarPanel, sender: Any?) -> Bool {
        guard sender is NSMenuItem, Settings.shared.bool("general.railTogglesPanel"), sidebarPanelOnScreen, sidebarPanel.panel == panel,
            focusedColumn == .sidebar
        else { return false }
        sidebarPanel.panelHidden = true
        return true
    }

    /// The sidebar open on its panel, whatever put it away — ⌘B or the
    /// panel's icon. What every "show this panel" goes through.
    package func openSidebarPanel() {
        guard let sidebarItem else { return }
        if sidebarPanel.panelHidden {
            // Shut with its panel put away: opened at once at the rail's
            // width, so the panel's width is given back to an open column.
            if sidebarItem.isCollapsed {
                Motion.shared.setAtOnce(sidebarItem, false)
                AppEnvironment.defaults.set(true, forKey: Self.sidebarVisibleKey)
            }
            sidebarPanel.panelHidden = false
        }
        if sidebarItem.isCollapsed { toggleFileTree(nil) } else { updateSidebarPanelsVisibility() }
    }

    /// Sessions or Snippets switched off, or the rail reordered: the panel
    /// on screen gives way to Files if it went, and the rail draws again.
    package func sidebarPanelsChanged() {
        if !sidebarPanel.panel.isEnabled { sidebarPanel.panel = .files }
        sidebarPanel.objectWillChange.send()
        if Settings.shared.sessionsEnabled { refreshSessions() }
    }

    /// Re-lists the sessions of the repository's worktrees (or, outside
    /// one, of the file tree's root).
    package func refreshSessions() {
        guard Settings.shared.sessionsEnabled else { return }
        let directories = worktrees.worktrees.isEmpty ? [tree.root?.path].compactMap { $0 } : worktrees.worktrees.map(\.path.path)
        Task { await sessions.refresh(directories: directories, tabs: store.liveTabs) }
    }

    /// The tab a session runs in, or — `inNewTab`, or not running — a new
    /// tab in its directory with its agent's resume (`claude --resume <id>`,
    /// `opencode --session <id>`). `start: false` opens the tab without
    /// typing it (the E2E scenarios; nothing else).
    package func resume(_ session: AgentSession, inNewTab: Bool = false, start: Bool = true) {
        // Its tab was closed a moment ago and it runs on: that one, not a second.
        if !inNewTab, let id = sessions.running[session.id], bringBack(id) != nil { return }
        if !inNewTab, let id = sessions.running[session.id], let tab = store.tabs.first(where: { $0.id == id }) {
            store.reveal(tab)
            focusSelectedTerminal()
            return
        }
        guard let command = session.resumeCommand(Settings.shared.launch(for: session.agent)) else { return }
        newTab(in: URL(fileURLWithPath: session.directory), agent: session.agent, startAgent: start, command: command)
    }

    /// A session's transcript in the right slot, read only (AGT-N5): it
    /// joins the slot as every pane there does.
    package func showSessionTranscript(_ session: AgentSession) {
        sessionTranscript.open(session)
        if zoomedColumn != nil { setZoomed(nil) }
        rightPane.sessionOpened = true
        rightPane.mode = .session
        if diffItem?.isCollapsed == true { toggleDiff(nil) }
        updateRightPaneVisibility()
    }

    // MARK: Clipboard confirmations

    /// A sheet is asking about a clipboard request: one at a time.
    private var askingClipboard = false

    /// A clipboard request kept unanswered for a tab out of sight
    /// (TERM-U13), until its tab is looked at or `clipboardHoldLimit`.
    private struct HeldClipboard {
        let id = UUID()
        weak var pane: TerminalView?
        let confirmation: ClipboardConfirmation
        let answer: @MainActor (Bool) -> Void
        var expiry: Task<Void, Never>?
    }
    private var heldClipboard: [HeldClipboard] = []

    /// How long a request is kept for a tab nobody looks at; a scenario
    /// shortens it to see one run out.
    package var clipboardHoldLimit = ClipboardConfirmation.holdLimit

    /// libghostty wants `confirmation` confirmed for `terminal`: a paste that
    /// could run commands, or a program reading or setting the clipboard.
    /// Asks in a sheet over the tab in front, one at a time. A request from
    /// a tab out of sight — or made while a sheet is up — is kept, said in
    /// its pane's header and on its tab, and asked when you look; refused
    /// if nobody does within `clipboardHoldLimit`. Never answered silently.
    package func confirmClipboard(_ confirmation: ClipboardConfirmation, from terminal: TerminalView, answer: @escaping @MainActor (Bool) -> Void) {
        // A pane in no tab (a Docker page's container shell) on screen here
        // is in front of the person as the selected tab's is: asked now.
        let shownOutsideTabs = tab(containing: terminal) == nil && terminal.window === window && !terminal.isHiddenOrHasHiddenAncestor
        let fromSelectedTab = (store.selected?.terminals.contains { $0 === terminal } == true || shownOutsideTabs) && window != nil
        let decision = ClipboardConfirmation.decide(
            fromSelectedTab: fromSelectedTab, alreadyAsking: askingClipboard,
            alreadyHolding: heldClipboard.contains { $0.pane === terminal }, kind: confirmation.kind)
        switch decision {
        case .ask:
            askClipboard(confirmation, from: terminal, answer: answer)
        case .refuse:
            blocks(of: terminal).clipboardWord = .init(text: confirmation.refusedWord, held: false)
            answer(false)
        case .hold:
            holdClipboard(confirmation, from: terminal, answer: answer)
        }
    }

    private func holdClipboard(_ confirmation: ClipboardConfirmation, from terminal: TerminalView, answer: @escaping @MainActor (Bool) -> Void) {
        var held = HeldClipboard(pane: terminal, confirmation: confirmation, answer: answer)
        let id = held.id
        let limit = clipboardHoldLimit
        held.expiry = Task { [weak self] in
            try? await Task.sleep(for: limit)
            guard !Task.isCancelled else { return }
            self?.expireHeldClipboard(id)
        }
        heldClipboard.append(held)
        blocks(of: terminal).clipboardWord = .init(text: confirmation.heldWord, held: true)
        if let tab = tab(containing: terminal) {
            if tab.activity.clipboardAsked(confirmation.tabNote, visible: isVisible(tab)) { notifyUnlessHeld(tab) }
            updateAttentionBadge()
        }
        // In front already, behind another sheet: asked once that one closes.
    }

    /// Nobody looked in time: refused, and said where it asked.
    private func expireHeldClipboard(_ id: UUID) {
        guard let index = heldClipboard.firstIndex(where: { $0.id == id }) else { return }
        let held = heldClipboard.remove(at: index)
        release(held)
        if let pane = held.pane { blocks(of: pane).clipboardWord = .init(text: held.confirmation.refusedWord, held: false) }
        held.answer(false)
    }

    /// Its tab's mark goes with it.
    private func release(_ held: HeldClipboard) {
        held.expiry?.cancel()
        guard let pane = held.pane, let tab = tab(containing: pane) else { return }
        if tab.activity.clipboardAnswered(held.confirmation.tabNote) { AttentionNotifier.withdraw(tab: tab) }
        updateAttentionBadge()
    }

    /// The tab in front was looked at, or a sheet closed: the first request
    /// kept for its panes is asked now. A refusal said there goes after a
    /// while, now that it has been seen.
    package func showHeldClipboard() {
        heldClipboard.removeAll { held in
            guard held.pane == nil else { return false }
            held.expiry?.cancel()
            return true
        }
        guard let tab = store.selected, window?.attachedSheet == nil, !askingClipboard else { return }
        for pane in tab.terminals {
            let blocks = blocks(of: pane)
            guard let word = blocks.clipboardWord, !word.held else { continue }
            Task { [weak blocks] in
                try? await Task.sleep(for: PaneBlocks.noticeLasts * 2)
                if blocks?.clipboardWord == word { blocks?.clipboardWord = nil }
            }
        }
        guard let index = heldClipboard.firstIndex(where: { held in tab.terminals.contains { $0 === held.pane } }),
            let pane = heldClipboard[index].pane
        else { return }
        let held = heldClipboard.remove(at: index)
        release(held)
        blocks(of: pane).clipboardWord = nil
        askClipboard(held.confirmation, from: pane, answer: held.answer)
    }

    /// The sheet: deny first, only a click hands anything over.
    private func askClipboard(_ confirmation: ClipboardConfirmation, from terminal: TerminalView, answer: @escaping @MainActor (Bool) -> Void) {
        guard let window else { return answer(false) }
        askingClipboard = true
        let alert = NSAlert()
        alert.messageText = confirmation.title
        alert.informativeText = confirmation.message(tab: tab(containing: terminal)?.title ?? "this tab")
        alert.accessoryView = Self.clipboardPreview(confirmation.preview())
        // Deny (Cancel) first: Return answers no, and handing anything over
        // takes a click. A Return already on its way to the terminal must
        // never paste or share. Set here rather than left to AppKit, which
        // hands keys out late and drops them when the app isn't frontmost.
        alert.addButton(withTitle: confirmation.denyTitle).keyEquivalent = "\r"
        alert.addButton(withTitle: confirmation.allowTitle).keyEquivalent = ""
        alert.beginSheetModal(for: window) { [weak self] response in
            self?.askingClipboard = false
            answer(response == .alertSecondButtonReturn)
            // The next one kept for this tab, after this sheet has gone.
            DispatchQueue.main.async { self?.showHeldClipboard() }
        }
    }

    /// The text a clipboard sheet is about: scrollable, selectable, monospaced.
    private static func clipboardPreview(_ text: String) -> NSView {
        let scroll = NSTextView.scrollableTextView()
        scroll.frame = NSRect(x: 0, y: 0, width: 420, height: 140)
        scroll.borderType = .bezelBorder
        if let textView = scroll.documentView as? NSTextView {
            textView.isEditable = false
            textView.font = .monospacedSystemFont(ofSize: 11, weight: .regular)
            textView.string = text
        }
        return scroll
    }

    // MARK: Opening from Finder

    /// Finder's Open With, the Dock icon, the "New Overterm Tab Here"
    /// service: a folder becomes a tab there; a file opens in the editor, in
    /// a tab already in its checkout if there is one, else a new tab in its
    /// folder (so the sidebar and changes match it).
    package func open(_ urls: [URL]) {
        for url in urls.map(\.standardizedFileURL) {
            var isDirectory: ObjCBool = false
            guard FileManager.default.fileExists(atPath: url.path, isDirectory: &isDirectory) else { continue }
            if isDirectory.boolValue {
                newTab(in: url)
                continue
            }
            let folder = url.deletingLastPathComponent()
            let checkout = FileTreeModel.treeRoot(for: folder.path).standardizedFileURL
            if let tab = store.tabs.first(where: { $0.checkoutSource?.root.standardizedFileURL == checkout }) {
                store.reveal(tab)
            } else {
                newTab(in: folder)
            }
            // After the tab's checkout lands in the sidebar and changes pane.
            DispatchQueue.main.async { [weak self] in self?.openInEditor(url) }
        }
        window?.makeKeyAndOrderFront(nil)
        if !AppEnvironment.isIsolated { NSApp.activate(ignoringOtherApps: true) }
    }

    package func windowDidBecomeKey(_ notification: Notification) {
        noteTabVisit()
        markSelectedSeen()
        // The Kubernetes list is the app's: the window looked at asks with its filter.
        if kubernetesPage.visible { kubernetesPage.applySelector() }
        // So are the Database panel's keys and menus: by this window's checkout.
        bringDatabaseCheckout()
        editor?.reloadIfChangedOnDisk()
        // Catches what the watchers can't see: they cover the checkout and its
        // git state, not all of .git (packed-refs, say).
        Task { await diff.refresh() }
    }

    // MARK: Session

    package var sessionState: SessionState { sessionState(scrollback: [:]) }

    /// `scrollback`: each pane's saved text, by pane — at quit, or the
    /// autosave's copies (`savedAt`: how old they may be).
    package func sessionState(scrollback: [ObjectIdentifier: String], savedAt: Date? = nil) -> SessionState {
        // Islands in strip order, stashed ones after, so a tab's index is
        // stable and the strip comes back as it was.
        let ordered = switcherGroups
        let indexOf = Dictionary(uniqueKeysWithValues: ordered.enumerated().map { ($0.element.id, $0.offset) })
        return SessionState(
            tabs: store.tabs.map { tab in
                .init(
                    workingDirectory: tab.workingDirectory, customTitle: tab.customTitle, color: tab.color?.rawValue,
                    isPinned: tab.isPinned, agent: tab.agent, attachedCheckout: tab.attachedCheckout?.path,
                    panes: tab.isSplit
                        ? SessionState.PaneLayout(tab.splits, directory: \.workingDirectory, scrollback: { scrollback[ObjectIdentifier($0)] })
                        : nil,
                    focusedPane: tab.isSplit ? tab.terminals.firstIndex { $0 === tab.terminal } : nil,
                    scrollback: tab.isSplit ? nil : scrollback[ObjectIdentifier(tab.terminal)],
                    group: tab.groupID.flatMap { indexOf[$0] },
                    browserURL: browserPages(of: tab).map { $0.urls[$0.active].absoluteString },
                    browserPages: browserPages(of: tab)?.urls.map(\.absoluteString),
                    browserPage: browserPages(of: tab)?.active,
                    kubeContext: tab.isSplit ? nil : Self.savedKubePin(tab.terminal),
                    paneKubeContexts: tab.isSplit && tab.terminals.contains { Self.savedKubePin($0) != nil }
                        ? tab.terminals.map(Self.savedKubePin) : nil,
                    paneAgents: Self.savedPaneAgents(tab),
                    fontSize: Self.savedFontSize(tab),
                    zoomedPane: tab.isSplit ? tab.zoomed.flatMap { zoomed in tab.terminals.firstIndex { $0 === zoomed } } : nil,
                    paneQueues: savedPaneQueues(tab),
                    browserMarks: browserPages(of: tab)?.savedMarks, paneNames: Self.savedPaneNames(tab),
                    isMuted: tab.isMuted ? true : nil, paneStartedByAgent: Self.savedStartedByAgent(tab))
            },
            selectedIndex: store.selectedIndex,
            groups: ordered.isEmpty
                ? nil
                : ordered.map {
                    .init(
                        name: $0.name, color: $0.color.rawValue, isCollapsed: $0.isCollapsed, isStashed: $0.isStashed,
                        boundFolder: $0.folder, restoresOnLaunch: $0.restoresOnLaunch,
                        takesNewTabs: $0.takesNewTabs, theme: $0.theme)
                },
            scrollbackSavedAt: scrollback.isEmpty ? nil : savedAt,
            editor: editor?.sessionFiles(shown: editorItem.map { !$0.isCollapsed || isEditorZoomed } ?? false),
            browserPage: browserPageSession, keptBrowserPages: keptBrowserSession)
    }

    /// A tab's text size as the session keeps it: its focused pane's, only
    /// when ⌘+/⌘− moved it off the configured size — so a later change to
    /// that size still reaches the tabs nobody resized.
    package static func savedFontSize(_ tab: Tab) -> Float? {
        guard let size = tab.terminal.inheritedSettings().fontSize else { return nil }
        if let configured = GhosttyRuntime.shared.configNumber("font-size"), abs(Double(size) - configured) < 0.01 { return nil }
        return size
    }

    /// A pane's text as it is saved: with its colours, else plain.
    /// Token shapes masked (`Secrets.maskTokens`): the file outlives the
    /// pane, and a key it printed is no longer on its screen.
    package static func savedText(of pane: TerminalView) -> String? {
        (pane.styledScrollbackText ?? pane.scrollbackText).map { Secrets.maskTokens(in: $0).text }
    }

    /// Each pane's agent as the session keeps it, in reading order — nil
    /// when the light tick read none in any (a file then says what older
    /// ones said: the tab's agent, in its first pane).
    package static func savedPaneAgents(_ tab: Tab) -> [AgentResume?]? {
        let agents = tab.terminals.map { tab.resume(of: $0) }
        return agents.contains { $0 != nil } ? agents : nil
    }

    /// The panes whose text the last save keeps: Settings ▸ General's
    /// reopening tabs and their text, shell tabs only — and never a pane
    /// that printed what Terraform keeps secret (5.6 rule 6).
    package func scrollbackPanes() -> [TerminalView] {
        guard Settings.shared.restoreTabs, Settings.shared.restoreScrollback else { return [] }
        // A pane resuming an agent isn't a shell's: its conversation comes back instead.
        return store.tabs.filter { $0.agent == nil }.flatMap { tab in
            tab.terminals.filter { !terraformSensitive($0) && tab.resume(of: $0) == nil }
        }
    }

    /// The last save, at quit or when the window closes (whichever comes
    /// first — after it the terminals are gone): with each shell pane's
    /// text. Agent tabs' aren't kept: their conversation resumes instead.
    package func saveFinalSession(to url: URL? = nil) {
        guard !finalSaveDone else { return }
        finalSaveDone = true
        var saved: [ObjectIdentifier: String] = [:]
        for pane in scrollbackPanes() {
            if let text = Self.savedText(of: pane), let name = Scrollback.save(text, keeping: Settings.shared.scrollbackLines) { saved[ObjectIdentifier(pane)] = name }
        }
        finalSession = (sessionState(scrollback: saved), Set(saved.values))
        // Every window's texts are kept: only what no window points at goes.
        Scrollback.removeAll(except: Self.keptScrollbackFiles())
        Self.writeAppSession(to: url ?? sessionURL)
    }

    /// This window's part of the session file: what its last save kept,
    /// else its tabs now with the autosave's copies of their text.
    package var windowSession: SessionState {
        finalSession?.state ?? sessionState(scrollback: scrollbackSnapshots.files, savedAt: scrollbackSnapshots.savedAt)
    }

    /// The saved texts this window's part points at.
    private var keptFiles: Set<String> { finalSession?.files ?? Set(scrollbackSnapshots.files.values) }

    /// Every window's saved texts (TERM-G3): a window's save at quit must
    /// not delete the copies another window's part still points at.
    private static func keptScrollbackFiles() -> Set<String> {
        WindowList.controllers.reduce(into: Set<String>()) { $0.formUnion($1.keptFiles) }
    }

    /// The session of every window, in the order they were opened.
    package static var appSession: SessionState {
        SessionState.combining(WindowList.controllers.map(\.windowSession))
    }

    /// What the last write was, so an unchanged session isn't written again.
    private static var savedSession: (url: URL, data: Data)?

    /// The one session file, every window's part in it (TERM-G3).
    package static func writeAppSession(to url: URL = SessionState.defaultURL) {
        do {
            let data = try appSession.encoded()
            if let savedSession, savedSession.url == url, savedSession.data == data { return }
            try SessionState.write(data, to: url)
            savedSession = (url, data)
        } catch {
            GhosttyRuntime.logger.error("session save failed: \(error.localizedDescription, privacy: .public)")
        }
    }

    /// A window closed while another stays open: its tabs were closed, so
    /// they don't come back — its part leaves the file, its texts are
    /// deleted, and it stops saving. The last window's close keeps its
    /// tabs instead (`saveFinalSession`), as quitting does.
    package func leaveSession() {
        guard !finalSaveDone else { return }
        finalSaveDone = true
        for file in scrollbackSnapshots.keep(only: []) { Scrollback.remove(named: file) }
        WindowList.remove(self)
        Self.writeAppSession(to: sessionURL)
    }

    /// Rebuilds saved tabs: a fresh shell in each old directory (home if it
    /// is gone), agents resuming their conversations (`beginnings`: by tab
    /// and pane, counted over every window that comes back).
    package func restore(_ state: SessionState, beginnings: [[AgentBeginning?]]? = nil) {
        let beginnings = beginnings ?? Self.agentBeginnings(of: [state])[0]
        // The islands first, so each tab can point at one as it is made.
        let groups: [TabGroup] = (state.groups ?? []).map {
            let group = TabGroup(
                name: $0.name, color: TabColor(rawValue: $0.color) ?? .blue, isCollapsed: $0.isCollapsed,
                isStashed: $0.isStashed, stashedAt: $0.isStashed ? Date() : nil, folder: $0.boundFolder,
                restoresOnLaunch: $0.restoresOnLaunch, takesNewTabs: $0.takesNewTabs)
            group.theme = $0.theme
            return group
        }
        store.groups = groups
        store.restoring = true
        defer { store.restoring = false }
        // Terminal in this context: Overterm's kubeconfigs as they are now,
        // read once, only when a saved pane was pinned.
        let kube = state.tabs.contains { $0.hasKubeContext } ? Self.kubernetesRestoreList() : nil
        var lost: [KubeTerminalLost] = []
        for (saved, beginnings) in zip(state.tabs, beginnings) {
            // Settings ▸ the group's own switch: an island marked not to
            // come back brings none of its tabs with it.
            guard state.restores(saved) else { continue }
            // The island is the one the session saved — never a decision
            // taken again at launch (NewTabGroup would ask).
            let island = saved.group.flatMap { groups.indices.contains($0) ? groups[$0].id : nil }
            // A session no quit ended: each pane's text says how old it is.
            let note = state.scrollbackSavedAt.map { Scrollback.crashNote(savedAt: $0) }
            rebuildTab(saved, island: island, after: store.tabs.last, resumesAgents: true, beginnings: beginnings, kube: kube, lost: &lost, note: note)
        }
        store.restoring = false
        store.normalize()
        if kube != nil { followKubernetesPins() }
        if let first = lost.first { kubernetesPage.terminalProblem = first.help }
        if let i = state.selectedIndex, store.tabs.indices.contains(i) { store.select(index: i) }
        if let saved = state.editor { restoreEditor(saved) }
        // Browser UX: the retired Browser Page's pages locked beside the kept
        // ones (`BrowserAccess.migrate`); `browser.restorePages` off, none.
        if Settings.shared.browserRestorePages {
            if let saved = state.browserPage {
                restoreBrowserPage(saved, kept: state.keptBrowserPages)
            } else if let saved = state.keptBrowserPages {
                restoreKeptBrowserPages(saved)
            }
        }
        // A tab inside a stashed or collapsed island must not stay selected.
        if let selected = store.selected, let group = store.group(of: selected), group.isStashed || group.isCollapsed,
            let out = store.tabs.first(where: { store.group(of: $0)?.isStashed != true && store.group(of: $0)?.isCollapsed != true })
        {
            store.select(out)
        }
    }

    /// The editor's files back (EDIT-G2): the one that showed read, the
    /// rest named in their tabs; its column open again if it was. A file
    /// gone from disk is said over the editor — shown for it even when no
    /// other file came back, until its OK.
    package func restoreEditor(_ saved: EditorSession) {
        guard let editor, let editorItem else { return }
        editor.restoreSession(saved)
        let hasFiles = !editor.buffers.isEmpty
        let opens = (saved.shown ?? true) && (hasFiles || editor.restoredNote != nil)
        if opens, editorItem.isCollapsed { editorItem.isCollapsed = false }
        if !hasFiles, !opens { editor.restoredNote = nil }
    }

    /// `SessionState.agentBeginnings` with the folders as they are now: a
    /// pane whose folder is gone starts in the home folder, as others may.
    package static func agentBeginnings(of windows: [SessionState]) -> [[[AgentBeginning?]]] {
        SessionState.agentBeginnings(of: windows) { path in
            let folder = path.flatMap { FileManager.default.fileExists(atPath: $0) ? $0 : nil } ?? NSHomeDirectory()
            return URL(fileURLWithPath: folder, isDirectory: true).resolvingSymlinksInPath().standardizedFileURL.path
        }
    }

    /// One saved tab built again at the end of `after`'s run: a fresh
    /// shell in each old folder (home if it is gone), its text printed
    /// again, its pins looked up again in `kube`. `resumesAgents`: at
    /// launch, each pane's agent resumes; a reopened tab's never does.
    /// `beginnings`: what each goes on with; the tab's own panes counted when nil.
    /// `note`: the line under a pane's text, the launcher's own when nil.
    @discardableResult
    package func rebuildTab(
        _ saved: SessionState.TabState, island: TabGroup.ID?, after anchor: Tab?, resumesAgents: Bool, beginnings: [AgentBeginning?]? = nil,
        kube: (files: [URL], list: KubeContextList)?, lost: inout [KubeTerminalLost], note: String? = nil
    ) -> Tab? {
        func existing(_ path: String?) -> String? { path.flatMap { FileManager.default.fileExists(atPath: $0) ? $0 : nil } }
        let beginnings = beginnings ?? Self.agentBeginnings(of: [SessionState(tabs: [saved])])[0][0]
        func beginning(_ index: Int) -> AgentBeginning { (beginnings.indices.contains(index) ? beginnings[index] : nil) ?? .last }
        // A resumed agent is started as a new one is: Terraform's writes denied where they apply (3.4).
        // A sandboxed one comes back sandboxed (`AgentResume.isolation`).
        func resuming(_ index: Int, in path: String?, kube: KubeTerminalRestore.Outcome? = nil) -> (start: AgentStart?, contained: AgentSandbox.Launch?) {
            guard resumesAgents, let resume = saved.resume(ofPane: index) else { return (nil, nil) }
            let agent = resume.agent
            let folder = URL(fileURLWithPath: path ?? FileManager.default.homeDirectoryForCurrentUser.path, isDirectory: true)
            let isolation = resume.isolation ?? .none
            // A container's pane attaches again once Docker answered (`reattachContainerPane`): nothing typed here.
            if isolation == .container { return (nil, containerRestore(resume, in: path)) }
            let launch = sandboxedLaunch(for: agent, in: folder, isolation: isolation).0
            let made = agentCommand(
                agent, base: resume.command(launch, beginning: beginning(index)), in: folder, kubePin: kube?.pin, kubeLost: kube?.lost != nil, isolation: isolation)
            return (made, nil)
        }
        func resumed(_ pane: TerminalView, at index: Int, with made: (start: AgentStart?, contained: AgentSandbox.Launch?)) {
            self.note(made.start, in: pane)
            if let contained = made.contained { pane.sandbox = contained }
            reattachContainerPane(pane, beginning: beginning(index))
            if AppEnvironment.isIsolated, let line = made.start?.line { restoredAgentCommands[ObjectIdentifier(pane)] = line + "\n" }
        }
        func input(_ made: (start: AgentStart?, contained: AgentSandbox.Launch?)) -> String? {
            AppEnvironment.isIsolated && !startsRestoredAgents ? nil : made.start?.line.map { $0 + "\n" }
        }
        // A pinned pane comes back pinned, looked up again with a new file —
        // else marked lost with a KUBECONFIG that reaches nothing, never a
        // plain shell to the current context.
        func pinned(_ saved: KubeTerminalPin?) -> KubeTerminalRestore.Outcome? {
            guard let saved, let kube else { return nil }
            let outcome = KubeTerminalRestore.pane(saved, list: kube.list, kubeconfigs: kube.files)
            if let gone = outcome.lost {
                lost.append(gone)
                GhosttyRuntime.logger.error("a pinned terminal couldn't be pinned again: \(gone.reason, privacy: .public)")
            }
            return outcome
        }
        func environment(_ kube: KubeTerminalRestore.Outcome?, restoring: URL?) -> [String: String] {
            var environment = kube?.environment ?? [:]
            if let note, restoring != nil { environment[Scrollback.noteVariable] = note }
            return environment
        }
        // A split tab's panes, each resuming its own agent; else one terminal.
        var made: [TerminalView] = []
        let layout = saved.panes?.tree { directory, scrollback -> TerminalView in
            let kube = pinned(saved.kubeContext(ofPane: made.count))
            let start = resuming(made.count, in: existing(directory), kube: kube)
            let text = Scrollback.file(named: scrollback)
            let pane = TerminalView(
                workingDirectory: existing(directory), initialInput: input(start), fontSize: saved.fontSize,
                restoring: text, environment: environment(kube, restoring: text), kubePin: kube?.pin, kubePinLost: kube?.lost)
            resumed(pane, at: made.count, with: start)
            made.append(pane)
            return pane
        }
        let single = made.isEmpty ? pinned(saved.kubeContext) : nil
        let start = made.isEmpty ? resuming(0, in: existing(saved.workingDirectory), kube: single) : (nil, nil)
        let singleText = made.isEmpty ? Scrollback.file(named: saved.scrollback) : nil
        let terminal =
            made.first
            ?? TerminalView(
                workingDirectory: existing(saved.workingDirectory), initialInput: input(start), fontSize: saved.fontSize,
                restoring: singleText, environment: environment(single, restoring: singleText), kubePin: single?.pin,
                kubePinLost: single?.lost)
        if made.isEmpty { resumed(terminal, at: 0, with: start) }
        let agent = resumesAgents ? saved.agent ?? saved.paneAgents?.lazy.compactMap({ $0?.agent }).first : nil
        addTab(terminal, agent: agent, after: anchor, joining: island.map { NewTabGroup.Placement.join($0) } ?? .loose)
        guard let tab = tab(containing: terminal) else { return nil }
        if let layout, made.count > 1 {
            made.dropFirst().forEach { wire($0, in: tab) }
            tab.setSplits(layout)
            refreshHost(tab)
            if let i = saved.focusedPane, made.indices.contains(i) {
                tab.focus(made[i])
                refreshHost(tab)
                // The keyboard too (the pane is in the window now): the
                // first pane took it as the tab was added.
                if store.selectedID == tab.id { window?.makeFirstResponder(made[i]) }
            }
            // The pane zoomed alone comes back zoomed.
            if let i = saved.zoomedPane, made.indices.contains(i) {
                tab.zoomed = made[i]
                refreshHost(tab)
            }
        }
        // Until the light tick reads them running, each pane keeps what it resumes
        // — the id only of the one conversation that is its own again.
        if resumesAgents {
            for (index, pane) in (made.isEmpty ? [terminal] : made).enumerated() {
                guard var resume = saved.resume(ofPane: index) else { continue }
                if beginning(index) != .own { resume.session = nil }
                tab.paneResumes[ObjectIdentifier(pane)] = resume
            }
        }
        // Scheduled prompts come back, paused unless their agent is resumed:
        // one that asks which conversation would take a prompt for the answer.
        func goesOn(_ index: Int, _ pane: TerminalView) -> Bool {
            guard resumesAgents, saved.resume(ofPane: index) != nil, blocks(of: pane).refusedStart == nil else { return false }
            return beginning(index) == .own || beginning(index) == .last
        }
        for (index, pane) in (made.isEmpty ? [terminal] : made).enumerated() {
            pane.givenName = saved.name(ofPane: index)
            pane.startedByAgent = saved.startedByAgent(ofPane: index)
            restorePromptQueue(saved.queue(ofPane: index), in: pane, resumesAgent: goesOn(index, pane))
        }
        tab.customTitle = saved.customTitle
        tab.color = saved.color.flatMap(TabColor.init(rawValue:))
        tab.attachedCheckout = saved.attachedCheckout.flatMap {
            FileManager.default.fileExists(atPath: $0) ? URL(fileURLWithPath: $0) : nil
        }
        if saved.isPinned { store.setPinned(tab, true) }
        tab.isMuted = saved.isMuted ?? false
        // Every page; a file from before the browser had tabs, its one.
        // Each with its marks (a name given, pinned, suspended).
        let pages = saved.browserPages ?? saved.browserURL.map { [$0] } ?? []
        // `browser.restorePages` is the launch's; Reopen Closed Tab brings them always.
        if Settings.shared.browserRestorePages || !store.restoring, let kept = BrowserSavedPages(pages: pages, active: saved.browserPage, marks: saved.browserMarks) {
            pendingBrowserPages[tab.id] = kept
        }
        return tab
    }

    /// Saves the session when anything about the tabs changes, at most once
    /// a second, so a crash loses at most that second. A throttle, not a
    /// debounce: a working agent changes its tab's title and activity many
    /// times a second, and a debounce waiting for a quiet second never saved.
    package func autosaveSession(to url: URL = SessionState.defaultURL) {
        sessionURL = url
        let tabChanges = store.$tabs
            .map { tabs in Publishers.MergeMany(tabs.map { $0.objectWillChange }).map { _ in () }.prepend(()) }
            .switchToLatest()
        // The editor's files too: a tab opened, closed or shown (EDIT-G2).
        let editorChanges = editor?.filesChanged.eraseToAnyPublisher() ?? Empty().eraseToAnyPublisher()
        // The Browser Page's pages, and the page put in or out of the strip.
        let browserPageChanges = browserPageHost.changed.merge(with: store.$openOverlays.map { _ in () })
        tabChanges.merge(with: store.$selectedID.map { _ in () }, editorChanges, browserPageChanges)
            .throttle(for: .seconds(1), scheduler: DispatchQueue.main, latest: true)
            .sink { [weak self] in self?.saveSession(to: url) }
            .store(in: &cancellables)
        // The panes' text, a few at a time (TERM-G5). Not in an isolated
        // run: a scenario takes its copies when it asks.
        guard !AppEnvironment.isIsolated else { return }
        Timer.publish(every: ScrollbackSnapshots.interval, tolerance: 5, on: .main, in: .common).autoconnect()
            .sink { [weak self] _ in self?.snapshotScrollback(to: url) }
            .store(in: &cancellables)
    }

    /// One round of the autosave's copies of the shell panes' text
    /// (`ScrollbackSnapshots`): the kept panes due, read and written when
    /// changed, the copies of panes no longer kept deleted; then the
    /// session, pointing at them. Whether a copy was written.
    @discardableResult
    package func snapshotScrollback(to url: URL = SessionState.defaultURL, limit: Int = ScrollbackSnapshots.perRound, now: Date = Date()) -> Bool {
        guard !finalSaveDone else { return false }
        let kept = pruneScrollbackSnapshots()
        let lines = Settings.shared.scrollbackLines
        var wrote = false
        for pane in scrollbackSnapshots.due(kept, limit: limit) {
            guard let text = Self.savedText(of: pane) else { continue }
            let written = scrollbackSnapshots.record(ObjectIdentifier(pane), text: text, at: now) { text, file in
                Scrollback.save(text, keeping: lines, as: file)
            }
            wrote = wrote || written
        }
        saveSession(to: url)
        return wrote
    }

    /// Deletes the copies of panes no longer kept — closed, an agent's
    /// now, or one Terraform printed a secret in — at once; the panes kept.
    @discardableResult
    private func pruneScrollbackSnapshots() -> [TerminalView] {
        let kept = scrollbackPanes()
        for file in scrollbackSnapshots.keep(only: Set(kept.map { ObjectIdentifier($0) })) { Scrollback.remove(named: file) }
        return kept
    }

    /// The autosave's copies of the panes' text.
    package private(set) var scrollbackSnapshots = ScrollbackSnapshots()

    package func saveSession(to url: URL? = nil) {
        // After the final save, a late autosave — the terminals closing
        // change their tabs — would write over it without the scrollback.
        guard !finalSaveDone else { return }
        pruneScrollbackSnapshots()
        Self.writeAppSession(to: url ?? sessionURL)
    }

    /// An agent tab in the selected tab's directory. A CLI found nowhere —
    /// not on the PATH, not in a known place — is said first, before
    /// anything is typed (onboarding 7.4) — never refused: an alias or a
    /// shell function of that name is invisible to the lookup, so the tab
    /// can open anyway. One found only off the PATH (Claude Code's local
    /// install, reached by an alias) opens with nothing said.
    /// `then`: what to do with the tab once it is open — never called when
    /// the warning's Cancel (or Check Setup) opened none.
    package func newAgentTab(_ agent: Agent, then opened: ((Tab) -> Void)? = nil) {
        let cwd = store.selected?.terminal.inheritedSettings().workingDirectory
        let folder = URL(fileURLWithPath: cwd ?? FileManager.default.homeDirectoryForCurrentUser.path)
        newAgentTab(agent, in: folder, then: opened)
    }

    /// The same in `folder`: the sidebar's New ‹agent› Tab Here, Ask
    /// Agent's tab in a folder — the PATH said first here too.
    package func newAgentTab(_ agent: Agent, in folder: URL, then opened: ((Tab) -> Void)? = nil) {
        guard let window, let warning = AgentFinder.warning(agent, findAgent(agent)) else {
            return openAgentTab(agent, in: folder, then: opened)
        }
        let alert = NSAlert()
        alert.messageText = warning.title
        alert.informativeText = warning.detail
        alert.alertStyle = .warning
        alert.addButton(withTitle: "Open the Tab Anyway")
        alert.addButton(withTitle: "Cancel")
        // The Setup page: every agent, and where Overterm looked (7.4).
        alert.addButton(withTitle: "Check Setup")
        alert.beginSheetModal(for: window) { [weak self] response in
            MainActor.assumeIsolated {
                switch response {
                case .alertFirstButtonReturn: self?.openAgentTab(agent, in: folder, then: opened)
                case .alertThirdButtonReturn: self?.showSetup(nil)
                default: break
                }
            }
        }
    }

    private func openAgentTab(_ agent: Agent, in folder: URL, then opened: ((Tab) -> Void)?) {
        if let agentTabRecorder { return agentTabRecorder(agent, folder) }
        guard let tab = openTab(in: folder, agent: agent) else { return }
        opened?(tab)
    }

    // MARK: Find in terminal

    /// Shows `terminal`'s find bar while its search is active; a search
    /// starting (showBar) gives the field the keyboard. Rebinding — whenever
    /// a terminal takes focus — only shows or hides the bar: taking the
    /// keyboard there bounced Esc and clicks straight back into the bar.
    private func bindSearchBar(to terminal: TerminalView) {
        guard let searchBar, let theme else { return }
        searchBar.rootView = AnyView(
            TerminalSearchBar(search: terminal.search, theme: theme, onDismiss: { [weak self] in self?.focusSelectedTerminal() }))
        showSearchBar(terminal.search.barVisible)
        // $barVisible replays its current value to a new subscriber — just
        // shown above, without the keyboard.
        searchSubscription = terminal.search.$barVisible
            .dropFirst()
            .sink { [weak self] active in
                guard let self else { return }
                self.showSearchBar(active)
                guard active, let searchBar = self.searchBar else { return }
                DispatchQueue.main.async {
                    if let field = Self.firstTextField(in: searchBar) { self.window?.makeFirstResponder(field) }
                }
            }
    }

    /// Shows or hides the find bar, above the terminals (a new tab's view is
    /// added later).
    private func showSearchBar(_ visible: Bool) {
        if visible { setZoomed(nil) }
        guard let searchBar else { return }
        searchBar.isHidden = !visible
        if visible, let container = searchBar.superview {
            container.addSubview(searchBar, positioned: .above, relativeTo: nil)
        }
    }

    /// ⌘F with the terminal focused comes through Ghostty's own binding;
    /// this is the menu's way in, and its key's (⌥⌘F) from any focus. From
    /// the editor, its selection is the query (EDIT-U4).
    @objc package func findInTerminal(_ sender: Any?) {
        guard let terminal = store.selected?.terminal else { return }
        let needle = editor.flatMap { $0.hasKeyboard ? $0.searchNeedle : nil }
        showSpotlight(for: terminal, needle: needle)
    }

    /// The ⌘F overlay for `terminal`, searching it and its tab's checkout.
    package func showSpotlight(for terminal: TerminalView, needle: String?) {
        guard let spotlightView else { return }
        // It searches the terminal, which a zoomed column hides.
        setZoomed(nil)
        spotlight.open(root: diff.root ?? tree.root, terminal: terminal, needle: needle)
        spotlightView.isHidden = false
        spotlightView.superview?.addSubview(spotlightView, positioned: .above, relativeTo: nil)
        DispatchQueue.main.async { [weak self] in
            if let field = Self.firstTextField(in: spotlightView) { self?.window?.makeFirstResponder(field) }
        }
    }

    package func hideSpotlight(keepTerminalSearch: Bool) {
        spotlightView?.isHidden = true
        spotlight.close(keepTerminalSearch: keepTerminalSearch)
        focusSelectedTerminal()
    }

    package func chooseSpotlight(_ row: SpotlightModel.Row, _ choice: SpotlightModel.Choice = .open) {
        // ⌥↩ and ⌘↩ on a file or a line (EDIT-G12).
        if choice != .open, let target = SpotlightModel.fileTarget(of: row), let root = spotlight.root {
            let url = root.appendingPathComponent(target.path)
            let terminal = spotlight.terminal
            hideSpotlight(keepTerminalSearch: false)
            switch choice {
            case .insertPath:
                guard let terminal = terminal ?? store.selected?.terminal else { return }
                terminal.insertText(SpotlightModel.insertion(relativePath: relativePath(url), line: target.line))
            case .openExternally:
                openExternally(url)
            case .open:
                break
            }
            return
        }
        switch row {
        case .terminal:
            // Keep the highlights; step through them with the compact bar.
            hideSpotlight(keepTerminalSearch: true)
            spotlight.terminal?.search.showBar()
        case .file(let path):
            guard let root = spotlight.root else { return }
            hideSpotlight(keepTerminalSearch: false)
            openInEditor(root.appendingPathComponent(path))
        case .content(let match):
            guard let root = spotlight.root else { return }
            hideSpotlight(keepTerminalSearch: false)
            openInEditor(root.appendingPathComponent(match.path), line: match.line)
        case .note(let match):
            hideSpotlight(keepTerminalSearch: false)
            openNote(notes.url(of: match.path), line: match.line > 0 ? match.line - 1 : nil)
        case .pane(let match):
            let needle = spotlight.query
            hideSpotlight(keepTerminalSearch: false)
            showSearchMatch(match, needle: needle)
        case .more(let scope, _, _):
            spotlight.scope = scope
        case .refine:
            break
        }
    }

    // MARK: Search results (EDIT-N8)

    /// Open Results in a Tab: the overlay's query, switches and checkout
    /// searched again in the right slot's Search tab, which stays.
    package func openSpotlightResults() {
        guard let root = spotlight.root, spotlight.canOpenResults else { return NSSound.beep() }
        let query = spotlight.query
        let options = spotlight.options
        hideSpotlight(keepTerminalSearch: false)
        searchResults.worktrees = { [weak self] in self?.worktrees.worktrees ?? [] }
        if zoomedColumn != nil { setZoomed(nil) }
        rightPane.searchOpened = true
        rightPane.mode = .search
        // The slot is one place (RightSlot): toggleDiff takes it from the browser.
        if diffItem?.isCollapsed == true { toggleDiff(nil) }
        updateRightPaneVisibility()
        searchResults.open(query: query, options: options, checkout: root)
    }

    /// A result's line in the editor; the list stays where it is.
    package func openSearchResult(_ pick: SearchResultsModel.Pick) {
        openInEditor(pick.root.appendingPathComponent(pick.path), line: pick.line, zooms: false)
    }

    /// The right pane's ×, on whatever it shows (`RightPane.close(for:)`):
    /// the slot given back to what it took it from, and a container's or
    /// the kept search's tab gone with what it followed.
    package func closeRightPane() {
        switch rightPane.mode {
        case .search: closeSearchResults()
        case .container: closeDockerSlot()
        default: if diffItem?.isCollapsed == false { toggleDiff(nil) }
        }
    }

    /// The Search tab's ×: its search stopped, its tab gone, the slot given back.
    package func closeSearchResults() {
        searchResults.close()
        rightPane.searchOpened = false
        rightPane.mode = .changes
        if diffItem?.isCollapsed == false { toggleDiff(nil) } else { updateRightPaneVisibility() }
    }

    // MARK: Following the agent

    // Where each tab's agent works, and what its processes listen on, come
    // from the census's light tick (TerminalWindowController+Activity).

    /// The first agent process under a tab's panes (`roots`: each pane's
    /// login and tag, in order). `tree` is ProcessInspector.tree, read once
    /// per pane: a lookup in the census, whose answer changes from one tick
    /// to the next, and a second read may come after a tick.
    /// (`lazy.compactMap(…).first` read the pane it returned twice and
    /// force-unwrapped the second answer — an agent exiting in between
    /// crashed the app.)
    package nonisolated static func firstAgent(in roots: [(pid_t?, String)], tree: (pid_t?, String) -> [ProcessNode]) -> ProcessNode? {
        for (root, tag) in roots {
            if let agent = tree(root, tag).flatMap(\.flattened).first(where: isAgent) { return agent }
        }
        return nil
    }

    /// A known agent (`Agent`), by process name or argv (`Agent.of`, the
    /// census's rule too).
    package nonisolated static func isAgent(_ node: ProcessNode) -> Bool {
        AgentOverviewModel.agent(of: node) != nil
    }

    /// Pins the selected tab's sidebar and diff to `worktree`.
    package func attach(_ worktree: Worktree) {
        store.selected?.attachedCheckout = worktree.path
    }

    /// Back to following the agent / shell.
    package func detach() {
        store.selected?.attachedCheckout = nil
    }

    // MARK: Worktrees

    /// Tabs whose shell is in `worktree` — or whose agent works there
    /// (Claude Code moves into a worktree on its own): Clean Up and Remove
    /// must not pull a worktree from under a running agent.
    package func tabs(in worktree: Worktree) -> [Tab] {
        store.tabs.filter { isIn(worktree, $0) }
    }

    package func isIn(_ worktree: Worktree, _ tab: Tab) -> Bool {
        [tab.workingDirectory, tab.agentDirectory].contains { directory in
            directory.flatMap { Worktree.containing($0, in: worktrees.worktrees) } == worktree
        }
    }

    /// Selects the (first) tab already in `worktree`, else opens one there.
    package func openWorktree(_ worktree: Worktree) {
        if let tab = tabs(in: worktree).first {
            store.reveal(tab)
        } else {
            newTab(in: worktree.path)
        }
    }

    /// `git worktree remove`, after confirming. Refused while a tab is in it:
    /// its shell would be left in a deleted directory. A dirty worktree gets
    /// a second, explicit Force.
    package func removeWorktree(_ worktree: Worktree, force: Bool = false) {
        guard let window, let repo = worktrees.main?.path else { return }
        endClosing(in: worktree)
        let open = tabs(in: worktree)
        guard open.isEmpty else {
            showAlert(
                "Close its tabs first",
                "“\(worktree.displayName)” has \(open.count) open tab\(open.count == 1 ? "" : "s"). Close \(open.count == 1 ? "it" : "them") before removing the worktree.")
            return
        }
        // What runs in it outside every tab, by folder or open file (6.9).
        Task { @MainActor [weak self] in
            guard let self else { return }
            let read = await self.worktreeProcesses(worktree.path)
            if read.found.isEmpty, read.complete {
                self.confirmRemoveWorktree(worktree, force: force, repo: repo, on: window)
            } else {
                // A listing cut short is said, never taken for "nothing runs".
                self.askAboutWorktreeProcesses(read.found, complete: read.complete, in: worktree, force: force, repo: repo, on: window)
            }
        }
    }

    private func confirmRemoveWorktree(_ worktree: Worktree, force: Bool, repo: URL, on window: NSWindow) {
        // What it gives back, from the census: at most two seconds' wait.
        diskFreesLine([worktree.path]) { [weak self] frees in
            self?.confirmRemoveWorktree(worktree, force: force, repo: repo, on: window, frees: frees)
        }
    }

    private func confirmRemoveWorktree(_ worktree: Worktree, force: Bool, repo: URL, on window: NSWindow, frees: String?) {
        let leftovers = worktreeLeftovers(worktree)
        let alert = NSAlert()
        alert.messageText = force ? "Force-remove “\(worktree.displayName)”?" : "Remove worktree “\(worktree.displayName)”?"
        alert.informativeText =
            (force
                ? "It has uncommitted or untracked changes. Force-removing deletes them. The branch is kept."
                : "Deletes \(worktree.path.path). The branch is kept.") + (frees.map { " " + $0 } ?? "")
            + (leftovers.isEmpty ? "" : "\n\n" + leftovers.paragraph)
        alert.addButton(withTitle: force ? "Force Remove" : "Remove")
        alert.addButton(withTitle: "Cancel")
        alert.alertStyle = force ? .critical : .warning
        // FLOW-G8: its stack and records, each a checkbox.
        let boxes = Self.leftoverBoxes(leftovers)
        if let boxes {
            alert.accessoryView = boxes.view
            // A stack taken down too: Return on Cancel, Remove takes a click.
            if !leftovers.stacks.isEmpty { DestructiveKeys.install(on: alert, field: nil, name: nil) }
        }
        alert.beginSheetModal(for: window) { [weak self] response in
            guard response == .alertFirstButtonReturn else { return }
            self?.performRemoveWorktree(worktree, force: force, repo: repo, leftovers: boxes?.choice() ?? .none)
        }
    }

    /// `git worktree remove`, the dirty case offered with --force; what
    /// was ticked of its stack and records with it (FLOW-G8).
    package func performRemoveWorktree(_ worktree: Worktree, force: Bool, repo: URL, leftovers: WorktreeLeftovers.Choice = .none) {
        Task { @MainActor [weak self] in
            await self?.removeWorktree(worktree, force: force, repo: repo, leftovers: leftovers)
        }
    }

    /// Removes the linked worktrees whose branch is merged (or whose folder
    /// is already gone), after fetching and one confirmation listing what
    /// goes and what stays. Kept: a worktree with a tab in it, uncommitted
    /// changes, or a lock — the same things single removal refuses.
    @objc package func cleanUpMergedWorktrees(_ sender: Any?) {
        guard let repo = worktrees.main?.path else { return NSSound.beep() }
        Task { @MainActor [weak self] in
            guard let self else { return }
            await self.worktrees.refresh(fetch: true)
            var removable: [Worktree] = []
            var kept: [(Worktree, String)] = []
            var held: [HeldWorktree] = []
            for worktree in self.worktrees.cleanable {
                if worktree.isPrunable {
                    removable.append(worktree)
                } else if worktree.isLocked {
                    kept.append((worktree, "locked"))
                } else if !self.tabs(in: worktree).isEmpty {
                    kept.append((worktree, "open in a tab"))
                } else if let stack = self.worktreeLeftovers(worktree).keptReason {
                    // FLOW-G8: never removed under its stack; Remove
                    // Worktree… offers to take it down.
                    kept.append((worktree, stack))
                } else if case let read = await self.worktreeProcesses(worktree.path), !read.found.isEmpty || !read.complete {
                    // 6.9: never removed under what runs in it, nor when
                    // that couldn't be read. ACT-G2: what runs is listed,
                    // and offered to stop where the whole listing allows.
                    if read.found.isEmpty {
                        kept.append((worktree, "what runs in it couldn’t be read"))
                    } else {
                        let facts = CleanUpKept.Held(
                            name: worktree.displayName, lines: read.found.map { DockerMCP.displayed($0.line) },
                            stoppable: read.found.count { $0.excluded == nil }, complete: read.complete, dirty: await Self.hasChanges(worktree.path))
                        kept.append((worktree, facts.reason))
                        held.append(HeldWorktree(worktree: worktree, processes: read.found, facts: facts))
                    }
                } else if await Self.hasChanges(worktree.path) {
                    kept.append((worktree, "uncommitted changes"))
                } else {
                    removable.append(worktree)
                }
            }
            self.confirmCleanUp(removable: removable, kept: kept, held: held, repo: repo)
        }
    }

    /// A merged worktree Clean Up keeps for its processes (ACT-G2).
    package struct HeldWorktree {
        package var worktree: Worktree
        package var processes: [WorktreeProcess]
        package var facts: CleanUpKept.Held
    }

    private static func hasChanges(_ path: URL) async -> Bool { await worktreeHasChanges(path) }

    private func confirmCleanUp(removable: [Worktree], kept: [(Worktree, String)], held: [HeldWorktree] = [], repo: URL) {
        // What they give back together, from the census: at most two seconds' wait.
        diskFreesLine(removable.filter { !$0.isPrunable }.map(\.path)) { [weak self] frees in
            self?.confirmCleanUp(removable: removable, kept: kept, held: held, repo: repo, frees: frees)
        }
    }

    private func confirmCleanUp(removable: [Worktree], kept: [(Worktree, String)], held: [HeldWorktree], repo: URL, frees: String?) {
        guard let window else { return }
        // ACT-G2: a worktree kept for its processes lists them.
        let keptLines = kept.flatMap { entry in
            held.first { $0.worktree == entry.0 }.map { CleanUpKept.lines($0.facts) } ?? ["• \(entry.0.displayName) — \(entry.1)"]
        }
        let offered = held.filter(\.facts.offered)
        guard !removable.isEmpty else {
            if !offered.isEmpty { return offerStopKept(offered, keptLines: keptLines, repo: repo, on: window) }
            showAlert(
                "Nothing to clean up",
                kept.isEmpty ? "No linked worktree is merged." : "Merged, but kept:\n" + keptLines.joined(separator: "\n"))
            return
        }
        let goingLines = removable.map { worktree in
            let why: String
            if worktree.isPrunable {
                why = "folder already gone"
            } else {
                why =
                    switch worktree.branch.flatMap({ worktrees.merged[$0] }) {
                    case .upstreamGone: "deleted on the remote"
                    case .mergedInto(let base): "merged into \(base)"
                    case .pullRequestMerged(let number): "pull request #\(number) merged"
                    case nil: "merged"
                    }
            }
            return "• \(worktree.displayName) — \(why)"
        }
        // FLOW-G8: what Overterm keeps for the ones going — ports of their
        // own, Kubernetes bindings —, listed and offered.
        let records = removable.compactMap { worktree -> (worktree: Worktree, leftovers: WorktreeLeftovers)? in
            let leftovers = worktreeLeftovers(worktree)
            return leftovers.hasRecords ? (worktree, leftovers) : nil
        }
        let recordLines = records.map { record in
            "• \(record.worktree.displayName) — "
                + ((record.leftovers.portFolders.isEmpty ? [] : ["ports of its own"])
                + (record.leftovers.binding.map { ["Kubernetes binding (\($0))"] } ?? [])).joined(separator: ", ")
        }
        let stackKept = kept.contains { worktreeLeftovers($0.0).keptReason == $0.1 }
        let alert = NSAlert()
        alert.messageText =
            removable.count == 1 ? "Remove 1 merged worktree?" : "Remove \(removable.count) merged worktrees?"
        alert.informativeText =
            goingLines.joined(separator: "\n")
            + (frees.map { "\n\n" + $0 } ?? "")
            + (records.isEmpty ? "" : "\n\nOverterm keeps for them:\n" + recordLines.joined(separator: "\n"))
            + (kept.isEmpty ? "" : "\n\nKept:\n" + keptLines.joined(separator: "\n"))
            + (stackKept ? "\nRemove Worktree… offers to bring a stack down." : "")
        var forgetBox: NSButton?
        var stopBox: NSButton?
        let accessory = NSStackView()
        accessory.orientation = .vertical
        accessory.alignment = .leading
        accessory.spacing = 4
        if !records.isEmpty {
            let box = NSButton(checkboxWithTitle: "Also forget what Overterm keeps for them", target: nil, action: nil)
            box.state = .on
            box.setAccessibilityIdentifier("cleanup.forgetRecords")
            accessory.addArrangedSubview(box)
            forgetBox = box
        }
        if !offered.isEmpty {
            // Unticked: stopping is asked again, each process listed.
            let box = NSButton(checkboxWithTitle: CleanUpKept.boxTitle(offered.map(\.facts)), target: nil, action: nil)
            box.state = .off
            box.setAccessibilityIdentifier("cleanup.stopKept")
            accessory.addArrangedSubview(box)
            stopBox = box
        }
        if !accessory.arrangedSubviews.isEmpty {
            accessory.frame = NSRect(x: 0, y: 0, width: 420, height: accessory.fittingSize.height)
            alert.accessoryView = accessory
        }
        alert.showsSuppressionButton = true
        alert.suppressionButton?.title = "Also delete their branches"
        alert.suppressionButton?.state = .on
        alert.addButton(withTitle: "Remove")
        alert.addButton(withTitle: "Cancel")
        alert.alertStyle = .warning
        // Its checkbox keeps it an alert of its own, with the shared
        // sheet's keys: Return on Cancel, Remove takes a click (CON-U2).
        DestructiveKeys.install(on: alert, field: nil, name: nil)
        alert.beginSheetModal(for: window) { [weak self] response in
            guard response == .alertFirstButtonReturn else { return }
            let deleteBranches = alert.suppressionButton?.state == .on
            let forget: [String: WorktreeLeftovers.Choice] =
                forgetBox?.state == .on
                ? Dictionary(
                    records.map { ($0.worktree.path.path, $0.leftovers.choice(ticked: [.ports, .binding])) }, uniquingKeysWith: { first, _ in first })
                : [:]
            let stop = stopBox?.state == .on
            Task { @MainActor [weak self] in
                await self?.cleanUp(removable, deleteBranches: deleteBranches, forget: forget, repo: repo)
                if stop, let self, let window = self.window { self.confirmStopKept(offered, repo: repo, on: window) }
            }
        }
    }

    private func cleanUp(_ removable: [Worktree], deleteBranches: Bool, forget: [String: WorktreeLeftovers.Choice] = [:], repo: URL) async {
        var failures: [String] = []
        // Bindings by their keys now, while the folders still resolve.
        let bound = Dictionary(
            removable.compactMap { worktree in KubeBindingStore.shared.binding(for: worktree.path).map { (worktree.path.path, $0.checkout) } },
            uniquingKeysWith: { first, _ in first })
        func forgetRecords(_ worktree: Worktree) {
            guard let choice = forget[worktree.path.path] else { return }
            for folder in choice.forgetPorts { ComposePortStore.shared.forget(folder) }
            if choice.unbind, let key = bound[worktree.path.path] { KubeBindingStore.shared.remove(URL(fileURLWithPath: key)) }
        }
        for worktree in removable where !worktree.isPrunable {
            do {
                // No --force: anything dirty since the check makes git refuse.
                _ = try await Git.run(["worktree", "remove", worktree.path.path], in: repo)
            } catch {
                failures.append("\(worktree.displayName): \(error.localizedDescription)")
                continue
            }
            forgetRecords(worktree)
            if deleteBranches, let branch = worktree.branch {
                // -D: a squash-merged branch isn't an ancestor, so -d refuses it;
                // merged-ness was decided above.
                do { _ = try await Git.run(["branch", "-D", branch], in: repo) } catch {
                    failures.append("branch \(branch): \(error.localizedDescription)")
                }
            }
        }
        if removable.contains(where: \.isPrunable) {
            _ = try? await Git.run(["worktree", "prune"], in: repo)
            for worktree in removable where worktree.isPrunable { forgetRecords(worktree) }
            if deleteBranches {
                for branch in removable.filter(\.isPrunable).compactMap(\.branch) where worktrees.merged[branch] != nil {
                    _ = try? await Git.run(["branch", "-D", branch], in: repo)
                }
            }
        }
        // The removed worktrees' checkpoints go with them.
        Checkpoints.shared.pruneGone()
        TaskPortReservations.shared.pruneGone()
        await pruneAgentContainers()
        await worktrees.refresh()
        if !failures.isEmpty { showAlert("Some worktrees weren’t removed", failures.joined(separator: "\n")) }
    }

    // MARK: Tasks

    /// New Task: a worktree on a new (or existing) branch next to the repo,
    /// then a tab in it named after the branch, with the agent started.
    @objc package func newTask(_ sender: Any?) { newTask(base: nil) }

    /// `base` is the branch to start from — Overgit's branch rows pass one,
    /// the menu item passes nothing and the setting decides. `preset`: the
    /// repository's preset the sheet opens with (⌘K's New Task: <name>).
    package func newTask(base: String?, preset: String? = nil) {
        guard let repo = worktrees.main?.path else {
            // The next step offered: a folder picked, a tab opened there (onboarding 7.4).
            showAlert(
                "Not in a git repository", "Open a tab inside a repository first; the task’s worktree is created from it.",
                action: (title: "Open Folder…", run: { [weak self] in self?.openFolder(nil) }))
            return
        }
        presentNewTask(repo: repo, base: base ?? Self.newTaskBase(main: worktrees.main), preset: preset)
    }

    /// Where New Task's From starts: Settings ▸ Agents', else the main checkout's branch.
    package static func newTaskBase(main: Worktree?) -> String {
        Settings.shared.taskBase.isEmpty ? main?.branch ?? "HEAD" : Settings.shared.taskBase
    }

    /// The New Task sheet for `repo`. `proposal`: what an agent proposed
    /// (`task_start`), its fields filled in; `startedBy` marks what Create
    /// makes, `made` hears it, `ended` runs once the sheet is gone.
    package func presentNewTask(
        repo: URL, base: String, preset: String? = nil, proposal: NewTaskProposal? = nil, startedBy: TaskRecord.StartedByAgent? = nil,
        made: (@MainActor (NewTaskRequest) -> Void)? = nil, ended: (@MainActor () -> Void)? = nil
    ) {
        presentSheet(ended: ended) { close in
            NewTaskView(
                repo: repo,
                defaultBase: base,
                defaultAgent: Settings.shared.defaultTaskAgent,
                location: Settings.shared.worktreeLocation,
                composeFile: Settings.shared.dockerEnabled ? ComposeProjects.composeFile(in: repo)?.lastPathComponent : nil,
                kubernetes: Settings.shared.kubernetesEnabled ? { await Self.kubernetesTaskOffer(for: repo) } : nil,
                setup: TaskSetupStore.setup(for: repo),
                agents: Dictionary(uniqueKeysWithValues: Agent.allCases.map { candidate in (candidate, findAgent(candidate)) }),
                layouts: SavedLayouts.load(),
                presets: TaskPresetStore.presets(for: repo),
                initialPreset: preset,
                proposal: proposal,
                branchNoteBrief: Settings.shared.notesEnabled ? { [weak self] branch in await self?.branchNoteBrief(repo: repo, branch: branch) } : nil,
                macOSProject: AgentSandbox.isMacOSProject(repo),
                container: { await Self.agentContainerOffer() },
                containerImage: AgentContainers.image,
                onBuildImage: { [weak self] in self?.buildAgentContainerImage() },
                onSavePreset: { preset in
                    do { return .success(try TaskPresetStore.save(preset, for: repo)) } catch let problem as TaskPresetStore.Problem {
                        return .failure(problem)
                    } catch {
                        return .failure(TaskPresetStore.Problem(message: "The preset couldn’t be saved: \(error.localizedDescription)"))
                    }
                },
                onDeletePreset: { name in (try? TaskPresetStore.delete(name, for: repo)) ?? TaskPresetStore.presets(for: repo) },
                onCreate: { [weak self] request in
                    guard let self else { return nil }
                    do {
                        let setup = request.setup
                        if let problem = setup.problem { return problem }
                        // Kept for the next task of this repository, in Overterm's folder —
                        // its copies and command unless they came from a preset, which
                        // keeps its own; its run and archive commands and ports always.
                        let stored = TaskSetupStore.setup(for: repo)
                        let kept = request.preset == nil ? setup : stored.withRepositoryParts(of: setup)
                        if kept != stored { try? TaskSetupStore.save(kept, for: repo) }
                        if request.agents.count > 1 {
                            try await self.createComparison(
                                repo: repo, branch: request.branch, base: request.base, agents: request.agents, kubeContext: request.kubeContext, kubeOrigin: request.kubeOrigin,
                                task: request.task, setup: setup, isolation: request.isolation, containerNetwork: request.containerNetwork,
                                startedBy: startedBy)
                            made?(request)
                            close()
                            return nil
                        }
                        try await self.createTask(
                            repo: repo, branch: request.branch, base: request.base, agent: request.agent, startStack: request.startStack,
                            kubeContext: request.kubeContext, kubeOrigin: request.kubeOrigin, task: request.task, setup: setup, layout: request.layout, arguments: request.arguments,
                            permissionMode: request.permissionMode, isolation: request.isolation, containerNetwork: request.containerNetwork,
                            cloneDependencies: request.cloneDependencies, startedBy: startedBy)
                        made?(request)
                        close()
                        return nil
                    } catch let problem as AgentContainerNotOpened {
                        // The worktree is made: the sheet is done, and what stopped its container is said.
                        made?(request)
                        close()
                        self.tellAgentContainerNotOpened(problem)
                        return nil
                    } catch {
                        return error.localizedDescription
                    }
                },
                onCancel: close
            )
        }
    }

    // MARK: Editor

    /// Shows `url` in the editor pane beside the terminal (after any
    /// unsaved-changes question about the file already open).
    /// A request in the editor on its Docs tab — the file opens, its model
    /// is made with it, a moment later.
    package func openAPIDocs(_ url: URL) {
        openInEditor(url)
        let target = url.standardizedFileURL
        Task { [weak self] in
            for _ in 0..<20 {
                if let buffer = self?.editor?.buffers.first(where: { $0.url?.standardizedFileURL == target }), let request = buffer.request {
                    request.requestTab = .docs
                    return
                }
                try? await Task.sleep(nanoseconds: 50_000_000)
            }
        }
    }

    /// `zooms` false keeps the columns as they are whatever
    /// `editorOpenZoomed` says: the search results open files beside themselves.
    package func openInEditor(_ url: URL, line: Int? = nil, column: Int = 1, zooms: Bool = true) {
        guard let editor, let editorItem else { return }
        editor.open(url) { [weak self] opened in
            guard opened else { return }
            if editorItem.isCollapsed { Motion.shared.setCollapsed(editorItem, false) }
            // As asked for: a file opens filling the window (⇧⎋ gives it back).
            if zooms, Settings.shared.editorOpenZoomed { self?.setEditorZoomed(true) }
            if let line { editor.go(toLine: line, column: column) }
            editor.focus()
        }
    }

    private func closeEditor() {
        setEditorZoomed(false)
        editorItem.map { Motion.shared.setCollapsed($0, true) }
        focusSelectedTerminal()
    }

    /// The editor in place of the terminal: the terminal, inbox and changes
    /// columns shut, and open again as they were when the zoom ends (⇧⎋, the
    /// header's ⤢, a tab chosen, the terminal searched or given the keyboard,
    /// the editor closed). The terminal's column can only shut meanwhile.
    /// Instant, as Zed's: an animated collapse finishing after a quick
    /// un-zoom (a search started right after a file opened) hid the
    /// terminal's column again, and the keyboard had nowhere to go.
    package func setEditorZoomed(_ zoomed: Bool) {
        if zoomed {
            setZoomed(.editor)
        } else if columnZoom?.column == .editor {
            setZoomed(nil)
        }
    }

    /// `column` alone with the sidebar (nil: every column as it was). One
    /// at a time: zooming the browser first gives the editor's back.
    package func setZoomed(_ column: ZoomedColumn?) {
        guard let terminalColumn, columnZoom?.column != column else { return }
        // The browser's column narrows (leaving wide) or shuts (the editor
        // wide): a docked Web Inspector is closed first (browser Stage 1),
        // opened again by `inspectorPlaceDidChange` where it fits.
        if columnZoom?.column == .browser || column == .editor { browser?.inspectorPlaceWillChange() }
        if let current = columnZoom {
            columnZoom = nil
            // The column given back holds least while the others come back:
            // the terminal's column holds least of all (250), so uncollapsing
            // it could take nothing from the wide column (255) and the split
            // view grew the window instead — 1400 to 2140 pt, with or without
            // a Web Inspector (browser Stage 1). The window keeps its frame
            // whatever happens.
            let frame = window?.frame
            let zoomed = current.column == .editor ? editorItem : browserItem
            let holding = zoomed?.holdingPriority
            zoomed?.holdingPriority = NSLayoutConstraint.Priority(Float(NSLayoutConstraint.Priority.defaultLow.rawValue) - 2)
            // …and goes back to its width before, the others around it: its
            // maximum held there for these layouts. A constraint of our own
            // lost to the split view's preferred size for the item (its wide
            // width, at 255) as soon as it went, and moving the divider
            // opened the collapsed column beside it.
            let maximum = zoomed?.maximumThickness
            if current.width > 0 { zoomed?.maximumThickness = current.width }
            for (item, collapsed) in current.restore { item.isCollapsed = collapsed }
            split.splitView.layoutSubtreeIfNeeded()
            if let frame, let window, window.frame.width > frame.width + 0.5 {
                window.setFrame(frame, display: false)
                split.splitView.layoutSubtreeIfNeeded()
            }
            // The split view takes its items' sizes as preferred only when a
            // divider moves: the sidebar's, set where it is while the column
            // is still held at its width, so its wide width stops being what
            // it holds to.
            if let first = split.splitViewItems.first, !first.isCollapsed {
                let sidebar = first.viewController.view
                split.splitView.setPosition(sidebar.convert(sidebar.bounds, to: split.splitView).maxX, ofDividerAt: 0)
            }
            if let holding { zoomed?.holdingPriority = holding }
            if let maximum { zoomed?.maximumThickness = maximum }
            split.splitView.layoutSubtreeIfNeeded()
            terminalColumn.canCollapse = false
        }
        if let column, let target = column == .editor ? editorItem : browserItem {
            // The sidebar stays: files are opened from it, and a click there
            // shouldn't make it vanish under the pointer.
            let others = [terminalColumn, editorItem, browserItem, inboxItem, diffItem].compactMap { $0 }.filter { $0 !== target }
            columnZoom = (column, others.map { ($0, $0.isCollapsed) }, target.isCollapsed ? 0 : target.viewController.view.frame.width)
            terminalColumn.canCollapse = true
            if target.isCollapsed { target.isCollapsed = false }
            for item in others { item.isCollapsed = true }
        }
        split.splitView.layoutSubtreeIfNeeded()
        editor?.isZoomed = columnZoom?.column == .editor
        browser?.setZoomed(columnZoom?.column == .browser)
        browserColumn?.simulator.setZoomed(columnZoom?.column == .browser)
        browser?.inspectorPlaceDidChange()
    }

    package var zoomedColumn: ZoomedColumn? { columnZoom?.column }

    package var isEditorZoomed: Bool { columnZoom?.column == .editor }

    /// A file in the app picked for files — asking which first, if none is
    /// yet (or it is gone). The file tree's double-click and "Open in …".
    package func openExternally(_ url: URL) {
        opener.open(url)
    }

    // MARK: Layout diagnostics

    /// OVERTERM_DUMP_LAYOUT=<file> (empty: no file): open it in the editor,
    /// print the view tree's frames to stderr, quit. For debugging layout
    /// without anyone having to click around. See docs/debugging.md for the
    /// other OVERTERM_DUMP_* switches.
    package func dumpLayoutIfRequested() {
        guard let path = ProcessInfo.processInfo.environment["OVERTERM_DUMP_LAYOUT"] else { return }
        let env = ProcessInfo.processInfo.environment
        DispatchQueue.main.asyncAfter(deadline: .now() + 1) { [weak self] in
            guard let self else { return }
            if !path.isEmpty { self.openInEditor(URL(fileURLWithPath: path)) }
            if env["OVERTERM_DUMP_DIFF"] != nil, self.diffItem?.isCollapsed == true { self.toggleDiff(nil) }
            if env["OVERTERM_DUMP_CLOSE"] != nil {
                // ⌘W's menu action: a sheet must come up, the tab must stay.
                // OVERTERM_DUMP_CLOSE=<seconds> waits first (let the shell reach its prompt).
                let wait = Double(env["OVERTERM_DUMP_CLOSE"] ?? "") ?? 0
                DispatchQueue.main.asyncAfter(deadline: .now() + wait) { [weak self] in self?.closeSelectedTab(nil) }
                DispatchQueue.main.asyncAfter(deadline: .now() + wait + 0.5) { [weak self] in
                    let sheet = (self?.window?.attachedSheet?.contentView?.subviews.compactMap { $0 as? NSTextField }.map(\.stringValue)) ?? []
                    FileHandle.standardError.write(
                        Data("close: sheet=\(self?.window?.attachedSheet != nil) tabs=\(self?.store.tabs.count ?? -1) text=\(sheet)\n".utf8))
                    self?.window?.attachedSheet.map { self?.window?.endSheet($0) }
                }
            }
            if env["OVERTERM_DUMP_RENAME"] != nil, let tab = self.store.selected {
                // Exactly what the menu and a double-click do: select, then rename.
                self.store.select(tab)
                self.store.renamingID = tab.id
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [weak self] in
                    let responder = self?.window?.firstResponder.map { String(describing: Swift.type(of: $0)) } ?? "nil"
                    FileHandle.standardError.write(
                        Data("rename: still renaming=\(self?.store.renamingID != nil) firstResponder=\(responder)\n".utf8))
                }
            }
            // OVERTERM_DUMP_PEEK=1: open tab peek first, so the tree and the
            // PNG show its cards. A second tab, since one tab has nothing to
            // peek at.
            if env["OVERTERM_DUMP_PEEK"] == "1" {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { [weak self] in
                    guard let self else { return }
                    if self.store.tabs.count < 3 {
                        self.newTab(from: self.store.selected?.terminal)
                        self.newTab(from: self.store.selected?.terminal)
                    }
                    self.peek.open(.overview)
                }
            }
            // OVERTERM_DUMP_GROUPS=1: three tabs, two of them an island, so
            // the strip's islands and the frames the context-click monitor
            // needs can be read off the dump.
            if env["OVERTERM_DUMP_GROUPS"] == "1" {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { [weak self] in
                    guard let self else { return }
                    while self.store.tabs.count < 3 { self.newTab(from: self.store.selected?.terminal) }
                    self.store.addToNewGroup(Array(self.store.tabs.prefix(2)), name: "island")
                    self.store.renamingGroupID = nil
                }
            }
            let settle = 1.5 + (env["OVERTERM_DUMP_GROUPS"] == "1" ? 1.0 : 0) + (env["OVERTERM_DUMP_PEEK"] == "1" ? 1.5 : 0) + (Double(env["OVERTERM_DUMP_CLOSE"] ?? "") ?? 0)
            DispatchQueue.main.asyncAfter(deadline: .now() + settle) { [weak self] in
                guard let self, let content = self.window?.contentView else { return }
                var out = "window \(self.window!.frame.size) split dividers=\(self.split.splitView.dividerThickness)\n"
                if let window = self.window {
                    let lights = [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton]
                        .compactMap { window.standardWindowButton($0) }
                        .map { $0.convert($0.bounds, to: nil).integral }
                    out += "titlebar height=\(self.titleBarHeight(of: window)) lights=\(lights)\n"
                    if let strip = self.tabBarView {
                        var chain: [String] = []
                        var view: NSView? = strip.superview
                        while let current = view, chain.count < 6 {
                            chain.append("\(Swift.type(of: current))")
                            view = current.superview
                        }
                        let inWindow = strip.window == nil ? NSRect.zero : strip.convert(strip.bounds, to: nil)
                        out += "strip in window \(inWindow) own window \(strip.window.map { "\(Swift.type(of: $0))" } ?? "none") under \(chain.joined(separator: " < "))\n"
                    }
                }
                @MainActor func walk(_ v: NSView, _ depth: Int) {
                    guard depth < 11 else { return }
                    let name = String(describing: Swift.type(of: v)).prefix(60)
                    out += String(repeating: "  ", count: depth) + "\(name) \(v.frame.integral)\(v.isHidden ? " HIDDEN" : "")\n"
                    for sub in v.subviews { walk(sub, depth + 1) }
                }
                walk(content, 0)
                // What AppKit lays around the strip in the title bar — a glass
                // platter behind the toolbar's item drew a band once.
                var bar: NSView? = self.tabBarView
                while let up = bar?.superview, !String(describing: Swift.type(of: up)).hasPrefix("NSTitlebarView") { bar = up }
                if let toolbarView = bar?.superview {
                    @MainActor func walkBar(_ v: NSView, _ depth: Int) {
                        guard depth < 8 else { return }
                        let name = String(describing: Swift.type(of: v)).prefix(60)
                        out += "titlebar " + String(repeating: "  ", count: depth) + "\(name) \(v.convert(v.bounds, to: nil).integral)\(v.isHidden ? " HIDDEN" : "")\n"
                        for sub in v.subviews { walkBar(sub, depth + 1) }
                    }
                    walkBar(toolbarView, 0)
                }
                if let clip = (self.editor?.view.subviews.compactMap { $0 as? NSScrollView }.first)?.contentView {
                    out += "editor clip bounds \(clip.bounds.integral)\n"
                }
                for (i, item) in self.split.splitViewItems.enumerated() {
                    out += "outer item \(i) collapsed=\(item.isCollapsed) frame=\(item.viewController.view.frame.integral)\n"
                }
                // This window's Kubernetes charts on screen: series, points, the axis's top, references, source, tier;
                // and its Nodes list's heat strips: cells sampled, by level.
                if let theme = self.theme {
                    for line in KubeChartRegistry.shared.lines(in: ObjectIdentifier(theme)) { out += line + "\n" }
                    for line in KubeHeatStripRegistry.shared.lines(in: ObjectIdentifier(theme)) { out += line + "\n" }
                }
                // The composited window as it is on screen (terminal included).
                // An app may capture its own windows without Screen Recording
                // permission; cacheDisplay misses layer-backed content here.
                if env["OVERTERM_DUMP_GROUPS"] == "1" {
                    out += "strip: \(self.store.strip.map { item in switch item { case .group(let g, let t): "[\(g.name):\(t.count)]" case .loose(let t): t.title } }.joined(separator: " "))\n"
                    out += "tabFrames=\(self.store.tabFrames.count) chipFrames=\(self.store.groupChipFrames.count)\n"
                    for tab in self.store.tabs { out += "  tab \(tab.title) frame=\(self.store.tabFrames[tab.id].map { "\($0.integral)" } ?? "MISSING")\n" }
                    for group in self.store.groups { out += "  chip \(group.name) frame=\(self.store.groupChipFrames[group.id].map { "\($0.integral)" } ?? "MISSING")\n" }
                }
                if env["OVERTERM_DUMP_PEEK"] == "1" {
                    out += "peek open=\(self.peek.isOpen) cards=\(self.peek.model.cards.count)\n"
                    for (tab, card) in zip(self.store.tabs, self.peek.model.cards) {
                        // Where the host's layer really lands, which is the
                        // only way the transform was ever got right: AppKit
                        // anchors it at (0, 0) and flips its geometry.
                        let layer = self.host(of: tab)?.layer
                        let landed = layer.flatMap { l in l.superlayer.map { l.convert(CGPoint.zero, to: $0) } }
                        out += "  card \(card.content.integral) host origin -> \(landed.map { "\($0)" } ?? "nil")\n"
                    }
                }
                FileHandle.standardError.write(Data(out.utf8))
                out = ""
                if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"] { self.captureWindow(to: png) }
                // After the capture: collapsing it animates, and a window
                // caught mid-animation is not what the PNG is for.
                if let item = self.sidebarItem {
                    let before = item.isCollapsed
                    self.toggleFileTree(nil)
                    FileHandle.standardError.write(Data("sidebar: collapsed \(before) -> \(item.isCollapsed)\n".utf8))
                    self.toggleFileTree(nil)
                }
                // Drag both dividers 80 pt with in-process events (posted to
                // this app's own queue only) and see whether the panes follow.
                let splitView = self.split.splitView
                for (i, divider) in [(0, "sidebar|terminal"), (1, "terminal|editor")] {
                    let items = self.split.splitViewItems
                    guard items.count > i + 1, !items[i].isCollapsed || i == 1 else { continue }
                    let before = items.map { Int($0.viewController.view.frame.width) }
                    // 3 pt off the drawn line: inside the widened grab area only.
                    let x = items[i].viewController.view.superview!.frame.maxX + splitView.dividerThickness / 2 + 3
                    let yLocal = splitView.bounds.midY
                    let start = splitView.convert(NSPoint(x: x, y: yLocal), to: nil)
                    let end = NSPoint(x: start.x + (i == 0 ? 80 : -80), y: start.y)
                    let windowNumber = self.window!.windowNumber
                    func mouse(_ type: NSEvent.EventType, _ p: NSPoint) -> NSEvent {
                        NSEvent.mouseEvent(
                            with: type, location: p, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                            windowNumber: windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)!
                    }
                    let hit = self.window!.contentView!.hitTest(self.window!.contentView!.convert(start, from: nil))
                    NSApp.postEvent(mouse(.leftMouseDragged, end), atStart: false)
                    NSApp.postEvent(mouse(.leftMouseUp, end), atStart: false)
                    self.window!.sendEvent(mouse(.leftMouseDown, start))
                    let after = self.split.splitViewItems.map { Int($0.viewController.view.frame.width) }
                    out += "drag \(divider) at x=\(Int(start.x)) hit=\(hit.map { String(describing: Swift.type(of: $0)) } ?? "nil") widths \(before) -> \(after)\n"
                }
                FileHandle.standardError.write(Data(out.utf8))
                // Exits rather than quits: what quitting ends, ended, and
                // the run's own support folder removed.
                (NSApp.delegate as? AppDelegate)?.endRun()
                if AppEnvironment.ownsSupportDirectory { try? FileManager.default.removeItem(at: AppEnvironment.supportDirectory) }
                exit(0)
            }
        }
    }

    /// Writes the composited window, as on screen, to a PNG. An app may
    /// capture its own window without Screen Recording permission;
    /// cacheDisplay misses layer-backed content here.
    package func captureWindow(to path: String, window: NSWindow? = nil) {
        let restore = window == nil ? stageForPhoto() : {}
        defer { restore() }
        guard let image = windowImage(window) else { return }
        try? NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: path))
    }

    /// README's pictures (an isolated run with OVERTERM_DUMP_PNG): a tab
    /// that has no name of its own goes by its folder's — not the shell's
    /// title, which is whoever runs the scenario, `user@host:~` — and an
    /// editor that shows is zoomed, not a strip beside an empty terminal.
    /// Returns what puts it all back.
    private func stageForPhoto() -> () -> Void {
        guard AppEnvironment.isIsolated, ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"]?.isEmpty == false else { return {} }
        let named = store.tabs.filter { $0.customTitle == nil }
        for tab in named {
            // The home folder's name is the user's: `~`, as a prompt says it.
            let home = FileManager.default.homeDirectoryForCurrentUser.standardizedFileURL.path
            tab.customTitle = tab.workingDirectory.map { URL(fileURLWithPath: $0).standardizedFileURL.path == home ? "~" : ($0 as NSString).lastPathComponent } ?? "shell"
        }
        let zoom = editorItem?.isCollapsed == false && columnZoom == nil
        if zoom { setEditorZoomed(true) }
        // Laid out and drawn — a web view (a note, a drawing) a moment later.
        window?.contentView?.layoutSubtreeIfNeeded()
        RunLoop.main.run(until: Date().addingTimeInterval(zoom ? 1.2 : 0.3))
        return { [weak self] in
            for tab in named { tab.customTitle = nil }
            if zoom { self?.setEditorZoomed(false) }
        }
    }

    /// The composited window, as on screen: its frame, at its backing scale.
    /// For the README's pictures and the scenarios' pixel checks only.
    package func windowImage(_ window: NSWindow? = nil) -> CGImage? {
        guard let window = window ?? self.window, let capture = Self.windowListCreateImage else { return nil }
        return capture(.null, CGWindowListOption.optionIncludingWindow.rawValue, CGWindowID(window.windowNumber), CGWindowImageOption([.boundsIgnoreFraming, .bestResolution]).rawValue)?
            .takeRetainedValue()
    }

    /// `CGWindowListCreateImage`, looked up: the macOS 15 SDK marks it
    /// unavailable (ScreenCaptureKit instead, which asks for Screen
    /// Recording even for the app's own window), but CoreGraphics still
    /// has it and it still takes the app's own windows without asking.
    private typealias WindowListCreateImage = @convention(c) (CGRect, UInt32, UInt32, UInt32) -> Unmanaged<CGImage>?
    private static let windowListCreateImage: WindowListCreateImage? = dlsym(UnsafeMutableRawPointer(bitPattern: -2), "CGWindowListCreateImage")
        .map { unsafeBitCast($0, to: WindowListCreateImage.self) }

    // MARK: Tab context menu

    /// Right-clicks on the strip never reach SwiftUI: the strip lives in the
    /// title bar, which takes them first. So the window catches them before
    /// dispatch, finds the tab under the pointer and shows the menu itself.
    private func installTabRightClick() {
        rightClickMonitor = NSEvent.addLocalMonitorForEvents(matching: .rightMouseDown) { [weak self] event in
            guard let self, let point = self.stripPoint(event) else { return event }
            return self.showStripMenu(at: point, with: event) ? nil : event
        }
    }

    /// The menu for whatever is under `point` in the strip: an island's chip
    /// first (it sits inside its island, over the same area), else a tab.
    /// Returns whether anything was shown.
    private func showStripMenu(at point: CGPoint, with event: NSEvent) -> Bool {
        guard let strip = tabBarView else { return false }
        if let group = store.group(at: point) {
            NSMenu.popUpContextMenu(menu(for: group), with: event, for: strip)
            return true
        }
        if let overlay = store.overlay(at: point) {
            NSMenu.popUpContextMenu(menu(for: overlay), with: event, for: strip)
            return true
        }
        if let place = store.stripEnd(at: point) {
            NSMenu.popUpContextMenu(menu(for: place), with: event, for: strip)
            return true
        }
        guard let tab = store.tab(at: point) else { return false }
        NSMenu.popUpContextMenu(menu(for: tab), with: event, for: strip)
        return true
    }

    /// A page's tab right-clicked (Settings, Docker, the Browser Page…):
    /// what the page offers (`WorkspacePage.chipMenuItems`), then Close —
    /// its ✕'s, asked where the page asks (`closeOverlay`).
    package func menu(for overlay: WorkspaceOverlay) -> NSMenu {
        let menu = NSMenu()
        let items = pages[overlay]?.chipMenuItems?() ?? []
        for item in items { menu.addItem(item) }
        if !items.isEmpty { menu.addItem(.separator()) }
        let name = pages[overlay]?.closeName ?? overlay.title
        let close = ClosureMenuItem("Close \(name)") { [weak self] in self?.closeOverlay(overlay) }
        close.identifier = NSUserInterfaceItemIdentifier("overlayChipClose")
        menu.addItem(close)
        return menu
    }

    /// The strip point (top-left origin) under a window event, if the event
    /// is in the strip.
    private func stripPoint(_ event: NSEvent) -> CGPoint? {
        guard event.window === window, let strip = tabBarView else { return nil }
        var point = strip.convert(event.locationInWindow, from: nil)
        guard strip.bounds.contains(point) else { return nil }
        if !strip.isFlipped { point.y = strip.bounds.height - point.y }
        return point
    }

    /// Dragging a tab reorders the strip, live: past a few points of travel,
    /// the tab slots in after every tab of its group whose middle the pointer
    /// has passed (TabStore.dragMove). Handled here, before dispatch, for the same reason as the
    /// context menu — the title bar keeps drags from SwiftUI. The press
    /// itself goes through untouched (it still selects); only the drag
    /// events are taken.
    /// ⌃-click (the menu) and ⌘-click (marking a tab for a group command)
    /// on the strip, before anything else sees them. A plain press is the
    /// tab's or the chip's own view's (`stripPress`).
    private func installTabDragging() {
        dragMonitor = NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown]) { [weak self] event in
            self?.noteKubernetesWindowInput(event)
            guard let self, let point = self.stripPoint(event) else { return event }
            switch StripClick.kind(type: event.type, modifiers: event.modifierFlags) {
            case .context:
                return self.showStripMenu(at: point, with: event) ? nil : event
            case .mark:
                guard let tab = self.store.tab(at: point) else { return event }
                self.store.toggleMultiSelection(tab)
                return nil
            case .press, nil:
                return event
            }
        }
    }

    /// Where the dragged tab was taken hold of: the pointer's distance from
    /// its left edge, kept as it follows the pointer.
    private var grabOffset: CGFloat = 0
    /// A chip moved its island this press: its release is no click.
    private var islandDragged = false
    /// Takes a press's drag and release from the app's events while it
    /// lasts (`stripPress`); nil between presses.
    private var stripDragMonitor: Any?

    /// A press, drag or release on a tab or an island chip, from the view
    /// under it (`StripPressView`), which AppKit gives all three to.
    /// A click selects (a tab) or folds (a chip), a double-click renames;
    /// past 4 pt of travel a tab is dragged — its copy following the pointer,
    /// the strip reordering as it passes each neighbour's middle, dropped on
    /// the panes into a split — and a chip drags its whole island.
    package func stripPress(_ subject: StripPressSubject, _ event: NSEvent, _ phase: StripPressPhase, fromMonitor: Bool = false) {
        // While the press's own monitor runs, it is the one that says.
        if phase != .down, stripDragMonitor != nil, !fromMonitor { return }
        guard let strip = tabBarView else { return }
        var point = strip.convert(event.locationInWindow, from: nil)
        if !strip.isFlipped { point.y = strip.bounds.height - point.y }
        switch phase {
        case .down:
            pressedTab = nil
            pressedGroup = nil
            islandDragged = false
            switch subject {
            case .tab(let tab):
                guard store.renamingID != tab.id else { return }
                pressedTab = (tab, point.x)
                grabOffset = point.x - (store.tabFrames[tab.id]?.minX ?? point.x)
            case .group(let group):
                guard store.renamingGroupID != group.id else { return }
                pressedGroup = (group, point.x)
            }
            Self.stripLog.debug("press at \(Int(point.x), privacy: .public),\(Int(point.y), privacy: .public) on \(String(describing: subject), privacy: .public)")
            // The drag and the release come from here until the release, not
            // from the view that took the press: a tab dragged into another
            // island is a new view there, SwiftUI drops the old one, and the
            // drag sent to it went nowhere — the tab froze where it crossed.
            if let monitor = stripDragMonitor { NSEvent.removeMonitor(monitor) }
            stripDragMonitor = NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDragged, .leftMouseUp]) { [weak self] event in
                guard let self else { return event }
                self.stripPress(subject, event, event.type == .leftMouseUp ? .up : .drag, fromMonitor: true)
                return nil
            }
        case .drag:
            defer {
                Self.stripLog.debug(
                    "drag x \(Int(point.x), privacy: .public) y \(Int(point.y), privacy: .public): dragging \(self.store.draggingID != nil, privacy: .public), copy at \(self.store.dragX.map { "\(Int($0))" } ?? "-", privacy: .public), over the panes \(self.dropZone != nil, privacy: .public)"
                )
            }
            if let island = pressedGroup {
                guard islandDragged || abs(point.x - island.x) > 4 else { return }
                islandDragged = true
                withMotion(.easeOut(duration: 0.12)) { store.dragMove(island.group, toPointerX: point.x) }
                return
            }
            guard let pressed = pressedTab else { return }
            if store.draggingID == nil {
                guard abs(point.x - pressed.x) > 4 else { return }
                store.draggingID = pressed.tab.id
                store.select(pressed.tab)
            }
            // Dragged down out of the strip and over the panes: no longer
            // reordered but dropped into a split.
            if updateDropZones(for: pressed.tab, at: event) {
                store.dragX = nil
                return
            }
            // The copy follows the pointer at once; the strip around it moves
            // with its animation.
            withTransaction(Transaction(animation: nil)) { store.dragX = point.x - grabOffset }
            // Only x matters (the pointer may drift off the strip vertically).
            // The drop decides the island too: dragging a tab into one joins
            // it, dragging it out between two leaves.
            let before = store.tabs.map(\.id)
            withMotion(.easeOut(duration: 0.12)) {
                store.drop(pressed.tab, atPointerX: point.x)
                store.dropGroupID = TabStore.island(at: point.x, spans: store.islandSpans)
            }
            if store.tabs.map(\.id) != before {
                Self.stripLog.debug("reorder at x \(Int(point.x), privacy: .public)")
            }
        case .up:
            let dragged = store.draggingID != nil || islandDragged
            if let pressed = pressedTab, let zone = dropZone, let target = store.selected, target !== pressed.tab {
                movePane(pressed.tab.terminal, from: pressed.tab, into: target, zone.direction)
            } else if !dragged {
                switch subject {
                case .tab(let tab):
                    // A double-click renames — a pinned tab in a popover,
                    // it has no room for its name in place.
                    if event.clickCount >= 2 {
                        beginRename(tab)
                    } else {
                        // Under a page (Settings, a review), a click only uncovers it.
                        hideOverlay()
                        hideReviewPage()
                        store.select(tab)
                    }
                case .group(let group):
                    // The first click folded or opened it: the second puts it
                    // back, and renames.
                    if event.clickCount >= 2 {
                        toggleGroupCollapsed(group)
                        store.renamingGroupID = group.id
                    } else if pressedGroup != nil {
                        toggleGroupCollapsed(group)
                    }
                }
            }
            Self.stripLog.debug("release: dragged \(dragged, privacy: .public), order changed by the drag")
            hideDropZones()
            pressedTab = nil
            pressedGroup = nil
            store.draggingID = nil
            store.dropGroupID = nil
            store.dragX = nil
            if let monitor = stripDragMonitor {
                NSEvent.removeMonitor(monitor)
                stripDragMonitor = nil
            }
        }
    }

    /// What the strip's mouse does, for `log stream --level debug
    /// --predicate 'category == "strip"'`: debug level, kept only while
    /// someone is streaming it.
    package static let stripLog = Logger(subsystem: AppEnvironment.bundleIdentifier, category: "strip")

    package func menu(for tab: Tab) -> NSMenu {
        let menu = NSMenu()
        menu.addItem(
            ClosureMenuItem("Rename Tab…") { [weak self] in
                self?.store.select(tab)
                self?.beginRename(tab)
            })
        if tab.customTitle != nil {
            menu.addItem(ClosureMenuItem("Reset Name") { tab.customTitle = nil })
        }
        menu.addItem(ClosureMenuItem("Show Info…") { [weak self] in self?.showInfo(for: tab) })
        if Settings.shared.activityEnabled {
            // 6.12: the page, scoped to the tab.
            menu.addItem(ClosureMenuItem("Show in Activity") { [weak self] in self?.showInActivity(.tab(tab.id)) })
        }
        if let askWhy = kubernetesAttentionMenuItem(for: tab) { menu.addItem(askWhy) }
        if let review = reviewMenuItem(for: tab) { menu.addItem(review) }
        if let run = taskRunMenuItem(for: tab) { menu.addItem(run) }
        if let finish = finishTaskMenuItem(for: tab) { menu.addItem(finish) }
        if let archive = archiveTaskMenuItem(for: tab) { menu.addItem(archive) }
        if let compare = agentComparisonMenuItem(for: tab) { menu.addItem(compare) }
        if let save = saveSessionMenuItem(for: tab) { menu.addItem(save) }
        menu.addItem(
            tab.isSuspended
                ? ClosureMenuItem("Resume Tab") { [weak self] in self?.resumeTab(tab) }
                : ClosureMenuItem("Suspend Tab") { [weak self] in self?.suspendTab(tab) })
        // The strip's other tabs, never one it hides: a stashed island's
        // processes are meant to carry on.
        let running = store.drawnTabs.filter { $0.id != tab.id && !$0.isSuspended }
        menu.addItem(ClosureMenuItem("Suspend Other Tabs…", enabled: !running.isEmpty) { [weak self] in self?.confirmSuspend(running) })
        addWorkingDirectoryItems(to: menu, for: tab)
        menu.addItem(.separator())
        addGroupItems(to: menu, for: tab)
        menu.addItem(.separator())
        menu.addItem(
            ClosureMenuItem(tab.isPinned ? "Unpin Tab" : "Pin Tab") { [weak self] in
                self?.store.setPinned(tab, !tab.isPinned)
            })
        menu.addItem(ClosureMenuItem(tab.isMuted ? "Unmute Tab" : "Mute Tab") { [weak self] in self?.setMuted(!tab.isMuted, on: tab) })
        menu.addItem(ClosureMenuItem("Mark as Unread", enabled: !tab.activity.needsAttention) { [weak self] in self?.markUnread(tab) })

        let colors = NSMenu()
        for color in TabColor.allCases {
            let item = ClosureMenuItem(color.name, state: tab.color == color ? .on : .off) {
                tab.color = tab.color == color ? nil : color
            }
            item.image = color.swatch
            colors.addItem(item)
        }
        colors.addItem(.separator())
        colors.addItem(ClosureMenuItem("None", enabled: tab.color != nil) { tab.color = nil })
        let colorItem = NSMenuItem(title: "Color", action: nil, keyEquivalent: "")
        colorItem.submenu = colors
        menu.addItem(colorItem)

        menu.addItem(.separator())
        menu.addItem(ClosureMenuItem("New Tab to the Right") { [weak self] in self?.newTab(from: tab.terminal) })
        addMoveItems(to: menu, for: tab)
        menu.addItem(.separator())
        menu.addItem(ClosureMenuItem("Close Tab", enabled: !tab.isPinned) { [weak self] in self?.closeTab(tab) })
        let others = closeScope(.others, of: tab)
        menu.addItem(ClosureMenuItem("Close Other Tabs", enabled: !others.drawn.isEmpty) { [weak self] in self?.closeTabs(others.drawn, hidden: others.hidden) })
        let right = closeScope(.right, of: tab)
        menu.addItem(ClosureMenuItem("Close Tabs to the Right", enabled: !right.drawn.isEmpty) { [weak self] in self?.closeTabs(right.drawn, hidden: right.hidden) })
        return menu
    }

    // MARK: Tab Info

    /// A popover under the tab: its location and what it is running, live
    /// while open.
    package func showInfo(for tab: Tab) {
        infoPopover?.close()
        guard let strip = tabBarView, let theme, let frame = store.tabFrames[tab.id] else { return }
        // A split tab's groups are labelled by what each pane runs.
        let model = TabInfoModel(tab: tab, claudeReader: claudeReader) { [weak self] pane in self?.blocks(of: pane).ledger.running?.command }
        // What runs in its panes' containers: `docker top`, out of this Mac's tree.
        if tab.terminals.contains(where: { $0.sandbox.isolation == .container }) {
            model.containerTop = { [weak self, weak tab] in
                guard let self, let tab else { return [] }
                return await self.agentContainerTops(of: tab)
            }
        }
        let popover = NSPopover()
        popover.behavior = .transient
        // Its contents are painted in the terminal's colours; its controls
        // must match, or a light-mode button sits black on dark.
        popover.appearance = NSAppearance(named: theme.isDark ? .darkAqua : .aqua)
        popover.contentViewController = NSHostingController(
            rootView: TabInfoView(
                model: model, theme: theme,
                openURL: { [weak self, weak tab] url in
                    self?.infoPopover?.close()
                    self?.openLink(url, for: tab)
                },
                showInActivity: Settings.shared.activityEnabled ? { [weak self] link in self?.showInActivity(link) } : nil,
                freePort: { [weak self, weak model] port in
                    guard let self, let model else { return }
                    self.freeTabInfoPort(port, model: model)
                },
                showInDisk: Settings.shared.diskEnabled
                    ? { [weak self] path in
                        self?.infoPopover?.close()
                        self?.showInDisk(.folder(path))
                    } : nil))
        popover.delegate = self
        // Strip frames are top-left; the host is flipped, so that is its space.
        var rect = frame
        if !strip.isFlipped { rect.origin.y = strip.bounds.height - frame.maxY }
        popover.show(relativeTo: rect, of: strip, preferredEdge: strip.isFlipped ? .maxY : .minY)
        model.start()
        infoPopover = popover
        infoModel = model
    }

    @objc package func showSelectedTabInfo(_ sender: Any?) {
        if infoPopover?.isShown == true {
            infoPopover?.close()
        } else if let tab = store.selected {
            showInfo(for: tab)
        }
    }

    // MARK: Palette

    /// ⌘K (View ▸ Command Palette, Ghostty's ⇧⌘P): the palette, or
    /// closed when it shows — a real opening, which T3 counts.
    @objc package func showPalette(_ sender: Any?) {
        openPalette(countingTip: true)
    }

    /// The palette shown, or hidden when it shows. `countingTip`: a real
    /// ⌘K opening — T3 (onboarding 7.6) is counted and shown only then,
    /// never when a switcher (Kubernetes', Activity's, Terraform's,
    /// Docker's) or a command opens the palette on its own group.
    package func openPalette(countingTip: Bool) {
        guard let paletteView else { return }
        if !paletteView.isHidden {
            hidePalette()
            return
        }
        paletteOpener = window?.firstResponder
        paletteFixedRows = nil
        paletteSelectionRows = nil
        palette.reset(with: paletteItems())
        palette.tip = countingTip ? paletteTip() : nil
        paletteView.isHidden = false
        updateTipRoom()
        readBranchesForPalette()
        // The hosting view is reused, so its field has to be focused on
        // every show, after SwiftUI has laid it out.
        DispatchQueue.main.async { [weak self] in
            guard let field = Self.firstTextField(in: paletteView) else { return }
            self?.window?.makeFirstResponder(field)
        }
    }

    /// The open palette's items again — containers came or went.
    package func restockPalette() {
        guard paletteView?.isHidden == false else { return }
        palette.restock(paletteItems(matching: palette.query))
    }

    package static func firstTextField(in view: NSView) -> NSTextField? {
        if let field = view as? NSTextField, field.isEditable { return field }
        for sub in view.subviews {
            if let found = firstTextField(in: sub) { return found }
        }
        return nil
    }

    // MARK: Tab peek

    /// ⇧⌘E: every tab's live terminal as a card. Three fingers down the
    /// trackpad opens it a stage at a time (TabPeekController).
    @objc package func toggleTabPeek(_ sender: Any?) {
        peek.toggle()
    }

    /// Esc and the arrows wherever the keyboard is, as the overview's: a
    /// click, or the terminal behind, takes first responder back.
    package func installPeekKeys() {
        updateTipRoom()
        if let peekKeys { NSEvent.removeMonitor(peekKeys) }
        peekKeys = nil
        guard peek.isOpen else { return }
        peekKeys = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            guard let self, event.window === self.window, self.peek.isOpen else { return event }
            if event.keyCode == 53 {
                // The filter cleared first, then the peek closed.
                self.peek.escape()
                self.installPeekKeys()
                return nil
            }
            return self.peek.handle(key: event) ? nil : event
        }
    }

    /// ⇧⌘A: every tab as a card; again (or Esc) hides it.
    /// ⌥⌘↓, and the "Jump to next" in the strip's "N need you" list: the
    /// next tab after this one that wants something, wrapping. Going in tab
    /// order rather than by urgency means pressing it repeatedly walks the
    /// strip once instead of bouncing between two tabs.
    @objc package func showNextAttention(_ sender: Any?) {
        // The nearest thing wanting you first: a failed command further
        // down this pane, before another tab entirely. One key, widening
        // scope — the designs wanted ⌥⌘↓ for both and they are the same
        // question asked at two distances.
        if let pane = store.selected?.terminal {
            let ledger = blocks(of: pane).ledger
            if let failure = ledger.nextFailure(after: ledger.offset) {
                let lines = ledger.lines(toReach: failure.startRow)
                if lines != 0 { pane.perform(binding: "scroll_page_lines:\(lines)") }
                return
            }
        }
        let tabs = store.tabs
        guard !tabs.isEmpty else { return }
        let start = tabs.firstIndex { $0.id == store.selectedID }.map { $0 + 1 } ?? 0
        let order = (0..<tabs.count).map { tabs[(start + $0) % tabs.count] }
        guard let next = order.first(where: \.activity.needsAttention) else { return }
        reveal(tabID: next.id)
    }

    /// ⇧⌘C: the last finished command's output on the clipboard. Its rows
    /// are the ledger's; libghostty hands over any range of them.
    @objc package func copyLastOutput(_ sender: Any?) {
        store.selected.map { copyOutput(of: $0.terminal) }
    }

    package func copyOutput(of pane: TerminalView) {
        let blocks = blocks(of: pane)
        guard let block = blocks.ledger.lastFinished else { return blocks.sayNothingRecorded(shellReported: pane.shellReported) }
        guard let text = output(of: block, in: pane), !text.isEmpty else {
            return blocks.say("\(PaneCommandList.short(block.command)) printed nothing to copy", done: false)
        }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        blocks.say(PaneCommandList.copied(text, of: block), done: true)
    }

    /// What a command printed.
    ///
    /// Not by row: libghostty clamps an exact point to the active screen,
    /// so a scrollback row cannot be addressed (see `TerminalView`). What
    /// can be read is the whole thing, and the command's own prompt line
    /// is in it — the output is what follows the line that *ends* with the
    /// command, up to the next command's (`PaneCommandList.outputs`). Ends,
    /// not contains: a command that prints itself would otherwise cut its
    /// own output in half.
    package func output(of block: CommandBlock, in pane: TerminalView) -> String? {
        commandOutput(of: block, in: pane)
    }

    /// ⌘R: type the last command again. Typed rather than run, so a
    /// destructive one is still yours to press Return on — and because the
    /// name comes from the shell's title, which can be approximate.
    @objc package func rerunLastCommand(_ sender: Any?) {
        store.selected.map { rerun(in: $0.terminal) }
    }

    package func rerun(in pane: TerminalView) {
        guard let block = blocks(of: pane).ledger.lastFinished else {
            return blocks(of: pane).sayNothingRecorded(shellReported: pane.shellReported)
        }
        pane.insertText(block.command)
        window?.makeFirstResponder(pane)
    }


    // MARK: Dropping a tab onto a pane

    /// While a tab is dragged below the strip, over the panes. Returns
    /// whether the drag is now a drop rather than a reorder.
    private func updateDropZones(for tab: Tab, at event: NSEvent) -> Bool {
        guard let theme, let target = store.selected, target !== tab else {
            hideDropZones()
            return false
        }
        let point = container.convert(event.locationInWindow, from: nil)
        guard container.bounds.contains(point), let host = hosts[target.id] else {
            hideDropZones()
            return false
        }
        // The pane under the pointer, in the container's own space.
        let pane = target.terminals.first { host.convert($0.frame, to: container).contains(point) } ?? target.terminal
        let rect = host.convert(pane.frame, to: container)
        dropZone = DropZone.at(point, in: rect)
        let view =
            dropZones
            ?? {
                let made = NSHostingView(
                    rootView: DropZonesView(
                        pane: rect, active: dropZone, title: tab.title, symbol: tab.kind.symbol, pointer: point,
                        theme: theme))
                made.translatesAutoresizingMaskIntoConstraints = true
                dropZones = made
                return made
            }()
        view.rootView = DropZonesView(
            pane: rect, active: dropZone, title: tab.title, symbol: tab.kind.symbol, pointer: point, theme: theme)
        view.frame = container.bounds
        container.addSubview(view, positioned: .above, relativeTo: nil)
        return true
    }

    private func hideDropZones() {
        dropZones?.removeFromSuperview()
        dropZones = nil
        dropZone = nil
    }

    // MARK: The selection

    /// The strip over a selection. Hidden the moment there is no selection
    /// — including when the one that was there is scrolled out of sight,
    /// which libghostty reports by giving it no position.
    package func showSelectionBar(for pane: TerminalView) {
        guard let bar = selectionBar else { return }
        guard let selection = pane.selection, !selection.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
            selection.origin != .zero
        else {
            bar.isHidden = true
            return
        }
        let size = bar.fittingSize
        let inPane = CGPoint(x: selection.origin.x, y: selection.origin.y)
        var point = container.convert(inPane, from: pane)
        // Above the selection, and never off the left or the top.
        point.y -= size.height + 6
        point.x = max(8, min(point.x, container.bounds.width - size.width - 8))
        point.y = max(8, point.y)
        bar.frame = CGRect(origin: point, size: size)
        container.addSubview(bar, positioned: .above, relativeTo: nil)
        bar.isHidden = false
    }

    package func hideSelectionBar() { selectionBar?.isHidden = true }
    /// Whether the selection bar shows — the scenarios' check (TERM-G9).
    package var selectionBarShown: Bool { selectionBar?.isHidden == false }

    private func copySelection(asMarkdown: Bool) {
        guard let text = store.selected?.terminal.selectionText else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(asMarkdown ? "```\n\(text)\n```" : text, forType: .string)
        hideSelectionBar()
    }

    /// The selection into today's note, under the command it came from.
    private func selectionToNote() {
        guard let tab = store.selected, let text = tab.terminal.selectionText else { return }
        hideSelectionBar()
        appendToTodaysNote(text, command: blocks(of: tab.terminal).ledger.lastFinished?.command, folder: tab.terminal.workingDirectory)
    }

    /// The last command's output into today's note.
    @objc package func lastOutputToNote(_ sender: Any?) {
        guard let pane = store.selected?.terminal else { return NSSound.beep() }
        guard let block = blocks(of: pane).ledger.lastFinished else {
            return blocks(of: pane).sayNothingRecorded(shellReported: pane.shellReported)
        }
        guard let text = output(of: block, in: pane), !text.isEmpty else {
            return blocks(of: pane).say("\(PaneCommandList.short(block.command)) printed nothing to put in the note", done: false)
        }
        appendToTodaysNote(text, command: block.command, folder: pane.workingDirectory)
    }

    private func searchTheWeb() {
        guard let text = store.selected?.terminal.selectionText,
            let query = text.trimmingCharacters(in: .whitespacesAndNewlines)
                .addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed),
            let url = URL(string: "https://duckduckgo.com/?q=\(query)")
        else { return }
        NSWorkspace.shared.open(url)
        hideSelectionBar()
    }

    /// ⌘L. Without a selection there is nothing to ask about. Over the
    /// Docker page it means the selected container that failed, never the
    /// terminal hidden under the page (lines picked in a log view answer
    /// it themselves: `LogLinesTextView`).
    @objc package func askAboutSelection(_ sender: Any?) {
        if let review = shownReview { return askAboutReviewLines(review) }
        if let overlay = store.showingOverlay, let ask = pages[overlay]?.askAboutSelection {
            if !ask() { NSSound.beep() }
            return
        }
        // The editor's keyboard and a selection there: its file and lines.
        if let editor, editor.hasKeyboard, let asked = editor.askAboutSelection() { return askAboutEditor(asked) }
        guard let tab = store.selected, let pane = tab.terminal.selectionText == nil ? nil : tab.terminal,
            let text = pane.selectionText
        else {
            // Never silent (AGT-U8): there is nothing selected to ask about.
            NSSound.beep()
            return askAgentHint(
                "Select some text first",
                (KeyHints.key("agents.askSelection") ?? "Ask an Agent About the Selection")
                    + " asks an agent about what is selected — in a terminal, a log, a review's lines.")
        }
        hideSelectionBar()
        let folder = pane.workingDirectory ?? tab.workingDirectory
        let asked = askSelection(text, of: pane, in: tab)
        presentAskAgent(text: asked.text, command: asked.command, folder: folder, targets: store.tabs.filter { $0.askableAgent != nil && $0.id != tab.id })
    }

    /// The agent a new tab of Ask Agent's opens with: New Task's (agents.newTaskAgent), Claude when that is a shell.
    package static var newTabAgent: Agent { Agent(rawValue: Settings.shared.taskAgent) ?? .claude }

    /// A short word on the window, for a key that has nothing to act on.
    package func askAgentHint(_ title: String, _ detail: String) {
        if let askAgentHintRecorder { return askAgentHintRecorder(title) }
        guard let window else { return }
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = detail
        alert.addButton(withTitle: "OK")
        alert.beginSheetModal(for: window)
    }

    /// What ⌘L hands on of `text` selected in `pane`: a pod's or a pinned
    /// tab's output is the cluster's, and a pane that printed Terraform's
    /// secrets is as risky — scrubbed as the page's Logs tab is.
    /// What leaves `pane` other than through the agent gate (`AgentText`,
    /// which masks the same and says how many in the Ask Agent sheet): a
    /// notification's words, Save Output, Open Output in Editor —
    /// `askSelection`'s scrub, then every token shape (`Secrets.maskTokens`).
    package func paneTextLeaving(_ text: String, of pane: TerminalView, in tab: Tab) -> String {
        Secrets.maskTokens(in: askSelection(text, of: pane, in: tab).text).text
    }

    package func askSelection(_ text: String, of pane: TerminalView, in tab: Tab) -> (text: String, command: CommandBlock?) {
        let pinned = pane.kubePin != nil || pane.kubePinLost != nil || terraformSensitive(pane)
        let env = pane.kubePodEnv
        return (
            AskSelection.text(text, kind: tab.kind, pinned: pinned, env: env),
            AskSelection.command(blocks(of: pane).ledger.lastFinished, kind: tab.kind, pinned: pinned, env: env)
        )
    }

    /// The Ask Agent sheet over `text`: to one of `targets` (agent tabs, in
    /// that order) or a new agent tab in `folder`. `message`: the question
    /// already typed; `subject`: what the fixed chip calls the text;
    /// `parts`: what else goes with it, a chip each; `diff`: whether the
    /// git diff chip is offered (the window's checkout, by default).
    package func presentAskAgent(
        text: String, command: CommandBlock?, folder: String?, targets agents: [Tab], message: String = "", subject: String? = nil,
        parts: [AskAgentModel.Part] = [], diff: Bool? = nil, showsBrief: Bool = false
    ) {
        var targets = agents.map { other in
            AskAgentModel.Target(
                id: other.id, title: other.title,
                detail: other.activity.isWorking ? "busy" : "idle", color: store.group(of: other)?.color,
                agent: other.askableAgent?.agent, sends: agentHook(ofPane: other.askableAgent?.pane ?? other.terminal) != nil)
        }
        // The agent New Task starts (agents.newTaskAgent), never Claude regardless (AGT-U8).
        let fresh = Self.newTabAgent
        targets.append(
            AskAgentModel.Target(id: nil, title: "New \(fresh.name) tab in this folder", detail: "", color: nil, agent: fresh))
        askAgent.begin(
            selection: text, command: command, folder: folder, targets: targets, diff: diff ?? self.diff.isRepository, message: message,
            subject: subject, parts: parts, showsBrief: showsBrief)
        guard let theme else { return }
        presentSheet { [weak self] close in
            AskAgentView(
                model: self?.askAgent ?? AskAgentModel(), theme: theme,
                send: { delivery in
                    close()
                    self?.sendToAgent(delivery)
                },
                cancel: {
                    close()
                    self?.askAgent.stop()
                })
        }
    }

    /// The keyboard back where it was before a sheet: the page's list
    /// while a page with one shows (the terminal is hidden under it), else
    /// the selected terminal.
    package func focusAfterSheet() {
        if let overlay = store.showingOverlay, pages[overlay]?.hasList == true {
            focusPageList(overlay)
        } else {
            focusSelectedTerminal()
        }
    }

    /// Types the prompt into the chosen agent, or into a new agent tab.
    private func sendToAgent(_ delivery: AskAgentModel.Delivery) {
        Task { [weak self] in
            guard let self else { return }
            self.deliverToAgent(await self.askAgentText(), delivery: delivery)
        }
    }

    /// The prompt the sheet would send, the diff fetched if it was asked
    /// for. One function, so what the Send button does can be read in a
    /// test: the chip reached the sheet but nothing ever handed `prompt`
    /// a diff to put in.
    package func askAgentPrompt() async -> String { await askAgentText().text }

    /// The same, as it is typed: scrubbed, or unmasked at the person's word.
    package func askAgentText() async -> AgentText {
        guard askAgent.extras.diff, let root = diff.root else { return askAgent.agentText(diff: nil) }
        return askAgent.agentText(diff: await Self.uncommittedDiff(in: root))
    }

    /// What the checkout has changed, staged and unstaged together —
    /// which is what a person means by "the diff" — bounded, because this
    /// is typed into a terminal. Before the first commit there is no HEAD
    /// to compare with, so the empty tree stands in, as the changes pane
    /// does it: plain `git diff` would compare with the index and show
    /// nothing at all for a first commit that is already staged.
    package static func uncommittedDiff(in root: URL) async -> String? {
        let limit = AskAgentModel.maxDiffBytes
        var text = try? await Git.run(["diff", "--no-color", "HEAD"], in: root, outputLimit: limit)
        if text == nil {
            text = try? await Git.run(["diff", "--no-color", DiffModel.emptyTree], in: root, outputLimit: limit)
        }
        guard let text, !text.isEmpty else { return nil }
        // `outputLimit` stops reading and says nothing; a diff that came
        // back at the limit was cut, and a prompt must not pretend
        // otherwise.
        return text.utf8.count >= limit ? text + "\n… diff truncated." : text
    }

    private func deliverToAgent(_ prompt: AgentText, delivery: AskAgentModel.Delivery = .type) {
        let folder = askAgent.folder
        let chosen = askAgent.chosen
        let staying = askAgent.staysHere && chosen != nil
        askAgent.stop()
        guard !prompt.isEmpty else { return }
        // A page over the tabs (Docker's) steps aside: the agent's tab is
        // selected under it otherwise, and the prompt typed out of sight.
        // Staying here, nothing is selected under it.
        if store.showingOverlay != nil, !staying { hideOverlay(focus: false) }
        // A new tab is typed into only once it is open, and only that one:
        // the PATH's warning may stand first, and its Cancel opens none.
        let typeInto: (Tab) -> Void = { [weak self] tab in Task { await self?.typeOnceUp(prompt, intoAgent: tab) } }
        if let chosen {
            guard let target = store.tabs.first(where: { $0.id == chosen }) else { return }
            switch delivery {
            case .send: send(prompt, toAgent: target, staying: staying)
            case .type: type(prompt, intoAgent: target, staying: staying)
            }
        } else if let folder {
            newAgentTab(Self.newTabAgent, in: URL(fileURLWithPath: folder), then: typeInto)
        } else {
            newAgentTab(Self.newTabAgent, then: typeInto)
        }
    }

    /// Types `prompt` into `target`'s agent, not sent: what it should do
    /// with it is yours to finish. Never into a tab at a Terraform ask
    /// (3.3): the text would land in the agent's permission prompt. Only
    /// `AgentText`: what is typed into an agent has been scrubbed (SEC-N1).
    /// `staying`: "Stay here" — typed without switching to its tab.
    /// `into`: the pane already waited on, kept whatever the tab's focus
    /// or census says since.
    @discardableResult
    package func type(_ prompt: AgentText, intoAgent target: Tab, staying: Bool = false, into chosen: TerminalView? = nil) -> Bool {
        guard !terraformAsking(target) else {
            NSSound.beep()
            return false
        }
        // The pane its agent runs in, never the shell beside it (AGT-U8).
        let pane = chosen ?? target.askableAgent?.pane ?? target.terminal
        if !staying { revealAgentPane(pane, of: target) }
        checkpointBeforePrompt(in: target, pane: pane)
        // A pane locked by hand takes nothing (TERM-N3): its header says so.
        guard pane.insertText(prompt.text) else { return false }
        if staying {
            sayHere("Typed into \(target.title) — not sent")
        } else {
            window?.makeFirstResponder(pane)
        }
        return true
    }

    private func revealAgentPane(_ pane: TerminalView, of target: Tab) {
        store.reveal(target)
        if pane !== target.terminal {
            target.focus(pane)
            refreshHost(target)
        }
    }

    /// A word in the pane you are in: what was done in a tab you stayed away from.
    private func sayHere(_ text: String) {
        guard let here = store.selected?.terminal else { return }
        blocks(of: here).say(text, done: true)
    }

    /// What Ask Agent's Send did (ERA-U7).
    package enum AskSendOutcome: Equatable {
        /// Typed and Return pressed: its turn was over and it asked nothing.
        case sent
        /// In its pane's queue: it goes when its turn ends (`PromptQueue`).
        case queued(PromptQueue.Hold)
        /// Typed, not sent: no hooks to tell its turn is over, or a pane
        /// pinned to production.
        case typedOnly
        /// Nothing typed: a Terraform ask, its input locked, its queue full.
        case refused
    }

    /// Ask Agent's Send (ERA-U7, D-22): typed and sent only when its own
    /// hooks say its turn is over and nothing is asked — otherwise queued
    /// for then, behind what is queued already, never typed into a turn
    /// or over a question. Never sent into a pane pinned to production
    /// (typed only, as Type It), never typed at a Terraform ask.
    @discardableResult
    package func send(_ prompt: AgentText, toAgent target: Tab, staying: Bool = false, now: Date = Date()) -> AskSendOutcome {
        guard !terraformAsking(target) else {
            NSSound.beep()
            return .refused
        }
        let pane = target.askableAgent?.pane ?? target.terminal
        let facts = promptQueueFacts(target, pane)
        if facts.production || facts.hook == nil {
            return type(prompt, intoAgent: target, staying: staying) ? .typedOnly : .refused
        }
        let blocks = blocks(of: pane)
        if !staying { revealAgentPane(pane, of: target) }
        var alone = PromptQueue()
        alone.add(prompt: prompt.text)
        let hold = blocks.promptQueue.isEmpty ? alone.hold(facts, now: now) : .sent
        if hold == nil {
            guard typeAndSend(prompt.text, tab: target, pane: pane, now: now) else { return .refused }
            if staying { sayHere("Sent to \(target.title)") } else { window?.makeFirstResponder(pane) }
            return .sent
        }
        if hold == .locked {
            NSSound.beep()
            return .refused
        }
        guard blocks.promptQueue.add(prompt: prompt.text) else {
            NSSound.beep()
            return .refused
        }
        drainPromptQueues(now: now)
        let why = blocks.promptQueueHold ?? hold ?? .working
        let words = "Queued for \(target.title): \(why.words)"
        if staying { sayHere(words) } else { blocks.say(words, done: false) }
        return .queued(why)
    }

    // MARK: Inbox

    /// ⌘I. The column is only polled while it is open — the question on an
    /// agent's screen is read by reading the screen, which is not free.
    @objc package func toggleInbox(_ sender: Any?) {
        guard let item = inboxItem else { return }
        let show = item.isCollapsed
        Motion.shared.setCollapsed(item, !show)
        if show {
            Start.shared.note(.inboxOpened(waiting: store.tabs.contains { $0.activity.needsAttention }))
            refreshInbox()
            inboxPoll = Timer.scheduledTimer(withTimeInterval: 1.5, repeats: true) { [weak self] _ in
                MainActor.assumeIsolated { self?.refreshInbox() }
            }
        } else {
            inboxPoll?.invalidate()
            inboxPoll = nil
            focusSelectedTerminal()
        }
    }

    /// Every window's tabs (TERM-G3): an agent waiting in another window
    /// is in this window's Inbox too, answered in its own.
    package func refreshInbox() {
        inbox.refresh(
            tabs: WindowList.tabs(first: self), group: { [weak self] in self?.holder(of: $0.id).store.group(of: $0) },
            screen: { tab in
                // The pane that asked — its notification, its bell, or the
                // screen check's question —, whichever has the keyboard.
                tab.askingTerminal.visibleText
            }, approval: { [weak self] in self?.holder(of: $0.id).approval(of: $0) },
            hook: { [weak self] in self?.holder(of: $0.id).agentHook(of: $0) })
    }

    /// The Inbox's keys, while the panel has the keyboard: J and K move,
    /// Return answers with the card's default, A with its "don't ask
    /// again", ⌫ with its Deny (AGT-U1) — each through `answer`, as the
    /// buttons are, so a Terraform ask is never answered —, X lets a
    /// finished entry go, Esc closes.
    private func inboxKey(_ key: String) -> Bool {
        switch key {
        case "j": inbox.move(1)
        case "k": inbox.move(-1)
        case "return", "a", "delete":
            let which: InboxModel.InboxKey = key == "return" ? .answer : key == "a" ? .always : .deny
            guard let (id, choice) = inbox.choice(for: which) else { return false }
            answerFromInbox(choice, in: id)
        case "x":
            guard let id = inbox.highlighted, let entry = inbox.entries.first(where: { $0.id == id }), InboxModel.dismissable(entry) else { return false }
            dismissInboxEntry(id)
        case "escape": toggleInbox(nil)
        default: return false
        }
        return true
    }

    /// An answer given in the Inbox — a key or a button. While the Inbox
    /// has the keyboard, it goes back to the terminal after the answer
    /// unless another entry still waits to be answered (AGT-U2).
    package func answerFromInbox(_ choice: AgentPrompt.Choice, in id: Tab.ID) {
        // The card this Inbox showed: the tab may be another window's.
        let card = inbox.entries.first { $0.id == id }?.prompt
        holder(of: id).answer(choice, in: id, asked: card)
        if holder(of: id) !== self { refreshInbox() }
        if focusedColumn == .inbox, !inbox.othersWait(besides: id) { focusSelectedTerminal() }
    }

    /// A reply in words to an agent's question with no choices read
    /// (AGT-N4): typed into the pane that asks, then Return once the words
    /// are on its screen — only while its card still takes one, never at a
    /// Terraform ask (read again now), and never once the screen shows
    /// choices (those are answered by their own buttons, or in the tab).
    /// Returns whether it was typed.
    @discardableResult
    package func replyFromInbox(_ text: String, in id: Tab.ID) -> Bool {
        let owner = holder(of: id)
        guard let tab = owner.store.tabs.first(where: { $0.id == id }), let line = InboxModel.reply(text) else { return false }
        refreshInbox()
        guard let entry = inbox.entries.first(where: { $0.id == id }), InboxModel.repliable(entry), !owner.terraformAsking(tab) else {
            NSSound.beep()
            return false
        }
        let pane = tab.askingTerminal
        let before = pane.visibleText ?? ""
        owner.checkpointBeforePrompt(in: tab, pane: pane)
        guard pane.insertText(line) else { return false }
        owner.sendOnceArrived(line, before: before, in: tab, pane: pane)
        refreshInbox()
        if focusedColumn == .inbox, !inbox.othersWait(besides: id) { focusSelectedTerminal() }
        return true
    }

    /// Return for `line`, typed into `pane`, once it is on its screen: a
    /// dialog drops the words, and Return would then take what it has
    /// marked — a "no" in words would allow it. Not there in time, nothing
    /// is pressed and its tab is shown.
    private func sendOnceArrived(_ line: String, before: String, in tab: Tab, pane: TerminalView) {
        Task { @MainActor [weak self, weak tab, weak pane] in
            for _ in 0..<15 {
                // The paste settles first: a Return in the same burst is part of it.
                try? await Task.sleep(for: .milliseconds(300))
                guard let self, let tab, let pane else { return }
                let now = pane.visibleText ?? ""
                guard InboxModel.arrived(line, before: before, now: now) else { continue }
                guard !self.terraformAsking(tab), AgentScreenCheck.question(in: now) == nil else { break }
                pane.pressReturn()
                return
            }
            guard let self, let tab else { return }
            NSSound.beep()
            self.reveal(tabID: tab.id)
        }
    }

    /// Clear Finished: every entry Dismiss could let go of, at once (AGT-U6).
    package func clearFinishedInboxEntries() {
        for id in inbox.finished { dismissInboxEntry(id) }
    }

    /// A finished or failed entry let go of without going to its tab
    /// (AGT-U6): its mark is the tab's, so the tab is marked seen.
    package func dismissInboxEntry(_ id: Tab.ID) {
        let owner = holder(of: id)
        guard let tab = owner.store.tabs.first(where: { $0.id == id }) else { return }
        tab.activity.seen()
        AttentionNotifier.withdraw(tab: tab)
        owner.updateAttentionBadge()
        refreshInbox()
    }

    /// The choices `tab`'s card offers now, as the Inbox reads them.
    package func askedChoices(_ tab: Tab) -> AgentPrompt? {
        InboxModel.choices(for: tab, asked: approval(of: tab) != nil, screen: { tab.askingTerminal.visibleText })
    }

    /// Answers the tab's agent with a choice, one key pressed
    /// (`AgentPrompt.press`): Return for the marked one, else its digit.
    /// `asked`: the question the card answered showed (Tab Peek's); the
    /// Inbox's card's by default.
    /// Returns whether it was pressed.
    @discardableResult
    package func answer(_ choice: AgentPrompt.Choice, in id: Tab.ID, asked: AgentPrompt? = nil) -> Bool {
        guard let tab = store.tabs.first(where: { $0.id == id }) else { return false }
        // A Terraform write is never answered by Overterm (3.3): not by a
        // button, a key or anything automated — read again here, in case
        // the screen changed since the card was made.
        guard !terraformAsking(tab) else {
            NSSound.beep()
            return false
        }
        let pane = tab.askingTerminal
        // The screen read again: the card's question must still be the one
        // there, with this choice — else nothing is typed, and the card is
        // made again from what the screen asks now.
        let card = asked ?? inbox.entries.first { $0.id == id }?.prompt
        guard let card, Self.answerStands(choice, card: card, screen: pane.visibleText), let press = card.press(for: choice) else {
            NSSound.beep()
            refreshInbox()
            return false
        }
        guard !pane.refusesInput(.typed) else { return false }
        switch press {
        case .confirm: pane.pressReturn()
        case .digit(let digit):
            pane.pressDigit(digit)
            confirmIfOnlyMarked(choice, of: card, in: tab, pane: pane)
        }
        refreshInbox()
        return true
    }

    /// Return after a choice's digit, for a list that only moved its mark
    /// there: the same question read twice, that choice marked both times.
    /// Codex's, Gemini CLI's and most lists take the digit itself, and then
    /// the next question would be the one answered.
    private func confirmIfOnlyMarked(_ choice: AgentPrompt.Choice, of card: AgentPrompt, in tab: Tab, pane: TerminalView) {
        guard !choice.isDefault, !choice.confirmsOnKey else { return }
        Task { @MainActor [weak self, weak tab, weak pane] in
            for _ in 0..<2 {
                try? await Task.sleep(for: .milliseconds(450))
                guard let self, let tab, let pane, card.isMarked(choice, on: pane.visibleText), !self.terraformAsking(tab) else { return }
            }
            pane?.pressReturn()
            self?.refreshInbox()
        }
    }

    /// Whether `choice` still answers what `screen` asks: the question the
    /// card was made from, on it now, the choice among its own. Pure.
    package nonisolated static func answerStands(_ choice: AgentPrompt.Choice, card: AgentPrompt?, screen: String?) -> Bool {
        guard let card, let screen, TerraformPrompt.parse(screen) == nil, let now = AgentPrompt.question(in: screen) else { return false }
        return now == card && now.choices.contains(choice)
    }

    /// The tabs that need you, in every window (TERM-G3): the Dock badge
    /// and the menu bar item are the app's, not a window's. A muted tab
    /// counts in neither.
    package static var attentionCount: Int {
        WindowList.tabs().count { $0.activity.needsAttention && !$0.isMuted }
    }

    /// The Dock badge and the menu bar item, from every window's tabs.
    package static func attentionCountsChanged() {
        let count = attentionCount
        AttentionNotifier.updateBadge(count: count)
        // Settings ▸ General ▸ Menu Bar decides whether it shows (`MenuBarItem`).
        MenuBarItem.shared.setNeedsUpdate()
    }

    /// The menu bar item's Open Inbox: the window in front's Inbox, which
    /// lists every window's tabs.
    package func showFromMenuBar() {
        NSApp.activate(ignoringOtherApps: true)
        window?.makeKeyAndOrderFront(nil)
        if inboxItem?.isCollapsed == true { toggleInbox(nil) }
    }

    @objc package func showAgentOverview(_ sender: Any?) {
        guard let overviewView else { return }
        if !overviewView.isHidden { return hideAgentOverview() }
        overview.highlightFirst()
        Task { await refreshAgentOverview() }
        overviewView.isHidden = false
        window?.makeFirstResponder(overviewView)
        // The overview's keys whatever has the keyboard under it (a
        // terminal can take it back as a tab is selected): Esc, and the
        // cards' (AGT-U3).
        overviewEscape = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            guard let self, event.window === self.window, let view = self.overviewView, !view.isHidden,
                let action = AgentOverviewKeys.action(
                    keyCode: event.keyCode, characters: event.charactersIgnoringModifiers, modifiers: event.modifierFlags,
                    columns: AgentOverviewKeys.columns(width: view.bounds.width))
            else { return event }
            self.overviewKey(action)
            return nil
        }
        overviewPoll = Timer.scheduledTimer(withTimeInterval: 2, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self else { return }
                Task { await self.refreshAgentOverview() }
            }
        }
    }

    /// The overview's cards again; a pane's screen read for a card only as
    /// ⌘L's selection would be — scrubbed (`askSelection`) — and only
    /// while the overview shows (AGT-U4).
    package func refreshAgentOverview() async {
        // Every window's agents (TERM-G3), each read by its own window.
        let tasks = WindowList.controllers.reduce(into: taskTexts()) { texts, other in
            texts.merge(other.taskTexts()) { mine, _ in mine }
        }
        await overview.refresh(WindowList.tabs(first: self), tasks: tasks) { [weak self] tab, pane in
            guard let owner = self?.holder(of: tab.id), let text = pane.visibleText else { return nil }
            return owner.askSelection(text, of: pane, in: tab).text
        } choices: { [weak self] tab in
            self?.holder(of: tab.id).askedChoices(tab)
        }
        overview.board = taskBoardRows()
    }

    /// The overview's keys (AGT-U3): the highlight moved, its card's tab,
    /// or the nth card's.
    package func overviewKey(_ action: AgentOverviewKeys.Action) {
        if overview.mode == .tasks { return taskBoardKey(action) }
        switch action {
        case .move(let offset): overview.move(offset)
        case .choose:
            guard let id = overview.highlighted else { return NSSound.beep() }
            chooseOverviewCard(id)
        case .chooseNth(let index):
            guard overview.cards.indices.contains(index) else { return NSSound.beep() }
            chooseOverviewCard(overview.cards[index].id)
        case .close: hideAgentOverview()
        case .toggleMode: overview.mode = .tasks
        }
    }

    /// The board's keys (ERA-N1): the highlight one row on either way, ↩
    /// its tab or the task opened again, 1–9 the nth row, `t` the cards.
    private func taskBoardKey(_ action: AgentOverviewKeys.Action) {
        switch action {
        case .move(let offset): overview.moveTask(offset < 0 ? -1 : 1)
        case .choose:
            guard let row = overview.board.first(where: { $0.id == overview.highlightedTask }) else { return NSSound.beep() }
            chooseTaskRow(row)
        case .chooseNth(let index):
            guard overview.board.indices.contains(index) else { return NSSound.beep() }
            chooseTaskRow(overview.board[index])
        case .close: hideAgentOverview()
        case .toggleMode: overview.mode = .agents
        }
    }

    /// A waiting card's answer (AGT-U3): typed as the Inbox's is — only if
    /// its agent's screen still asks what the card shows — and the
    /// overview stays, read again.
    package func answerOverviewCard(_ card: AgentOverviewModel.Card, _ choice: AgentPrompt.Choice) {
        guard let prompt = card.prompt else { return NSSound.beep() }
        holder(of: card.id).answer(choice, in: card.id, asked: prompt)
        Task { await refreshAgentOverview() }
    }

    /// A card clicked: its tab, with the keyboard.
    package func chooseOverviewCard(_ id: Tab.ID) {
        let owner = holder(of: id)
        guard let tab = owner.store.tabs.first(where: { $0.id == id }) else { return }
        hideAgentOverview()
        owner.store.reveal(tab)
        // Another window's tab: that window comes to the front.
        if owner !== self { owner.window?.makeKeyAndOrderFront(nil) }
        owner.focusSelectedTerminal()
    }

    package func hideAgentOverview() {
        overviewPoll?.invalidate()
        overviewPoll = nil
        if let overviewEscape { NSEvent.removeMonitor(overviewEscape) }
        overviewEscape = nil
        guard overviewView?.isHidden == false else { return }
        overviewView?.isHidden = true
        focusSelectedTerminal()
    }

    package func hidePalette() {
        paletteView?.isHidden = true
        paletteSelectionRows = nil
        updateTipRoom()
        focusSelectedTerminal()
        releaseKubernetesSwitcher()
        releaseActivitySwitcher()
    }

    /// Actions first, then tabs, worktrees and snippets — the order shown
    /// before typing.
    /// `paletteItems` for an extension's use.
    func paletteItemsNow(matching query: String) -> [PaletteItem] { paletteItems(matching: query) }

    private func paletteItems(matching query: String = "") -> [PaletteItem] {
        if paletteSelectionRows == nil { paletteSelectionRows = selectedRowPaletteItems() }
        // The selected row's verbs first: over a page, they are what ⌘K is for.
        var items: [PaletteItem] = paletteSelectionRows ?? []
        items += paletteWebHistory
        items += [
            PaletteItem(id: "a.newTab", group: .action, title: "New Tab", subtitle: nil, symbol: "plus", command: "tabs.new") { [weak self] _, _ in
                self?.newTab(from: self?.store.selected?.terminal)
            },
            PaletteItem(id: "a.splitRight", group: .action, title: "Split Right", subtitle: nil, symbol: "rectangle.split.2x1", command: "splits.right") {
                [weak self] _, _ in self?.split(nil, .right)
            },
            PaletteItem(id: "a.splitDown", group: .action, title: "Split Down", subtitle: nil, symbol: "rectangle.split.1x2", command: "splits.down") {
                [weak self] _, _ in self?.split(nil, .down)
            },
            PaletteItem(id: "a.newTask", group: .action, title: "New Task…", subtitle: "Worktree + branch + agent", symbol: "arrow.triangle.branch", command: "tasks.new") {
                [weak self] _, _ in self?.newTask(nil)
            },
        ]
        // The repository's run command (#61), in the selected tab's checkout.
        items += taskRunPaletteItems()
        // Run… on the editor's file (EDIT-N5).
        items += runOnFilePaletteItems()
        // A repository's New Task presets (GIT-N10): a row each, the sheet opened filled in.
        if let repo = worktrees.main?.path {
            for preset in TaskPresetStore.presets(for: repo) {
                items.append(
                    PaletteItem(
                        id: "a.newTask.preset.\(preset.name)", group: .action, title: preset.paletteTitle, subtitle: preset.summary,
                        symbol: "arrow.triangle.branch", command: nil
                    ) { [weak self] _, _ in self?.newTask(base: nil, preset: preset.name) })
            }
        }
        items += [
            PaletteItem(id: "a.openFolder", group: .action, title: "Open Folder…", subtitle: "A tab in a folder you pick", symbol: "folder", command: "file.openFolder") {
                [weak self] _, _ in self?.openFolder(nil)
            },
            // Help's rows (onboarding 7.8): Open Folder… above.
            PaletteItem(
                id: "a.checkSetup", group: .action, title: "Check Setup…", subtitle: "What Overterm found on this Mac, and where it looked",
                symbol: "wrench.and.screwdriver", command: "help.setup"
            ) { [weak self] _, _ in self?.showSetup(nil) },
            PaletteItem(
                id: "a.gettingStarted", group: .action, title: "Getting Started", subtitle: "Five steps, in the sidebar", symbol: "checklist",
                command: "help.gettingStarted"
            ) { [weak self] _, _ in self?.showGettingStarted(nil) },
            PaletteItem(
                id: "a.resetTips", group: .action, title: "Reset Tips", subtitle: "Every tip shows once more", symbol: "lightbulb",
                command: "help.resetTips"
            ) { [weak self] _, _ in self?.resetTips(nil) },
            PaletteItem(
                id: "a.shortcuts", group: .action, title: "Keyboard Shortcuts", subtitle: "Every key, and yours to change", symbol: "keyboard",
                command: "help.shortcuts"
            ) { [weak self] _, _ in self?.openSettings(.shortcuts) },
            // The Help menu's title, so its own row isn't offered twice.
            PaletteItem(
                id: "a.whatsNew", group: .action, title: MainMenu.whatsNewTitle(UpdateChecker.shared.currentVersion),
                subtitle: "What changed since the version you ran before", symbol: "sparkles", command: "help.whatsNew"
            ) { [weak self] _, _ in self?.showWhatsNew() },
            PaletteItem(id: "a.overview", group: .action, title: "Agent Overview", subtitle: "Every tab at a glance", symbol: "square.grid.2x2", command: "agents.overview") {
                [weak self] _, _ in self?.showAgentOverview(nil)
            },
            PaletteItem(
                id: "a.clearHistory", group: .action, title: "Clear Command History…", subtitle: "What the palette remembers you ran; the shell's own is left alone",
                symbol: "clock.badge.xmark"
            ) { [weak self] _, _ in self?.clearCommandHistory() },
            PaletteItem(id: "a.focusSidebar", group: .action, title: "Focus the Sidebar", subtitle: "The keyboard to the sidebar's panel", symbol: "sidebar.left", command: "columns.sidebar") {
                [weak self] _, _ in self?.focusColumn(.sidebar)
            },
            PaletteItem(id: "a.focusTerminal", group: .action, title: "Focus the Terminal", subtitle: nil, symbol: "terminal", command: "columns.terminal") {
                [weak self] _, _ in self?.focusColumn(.terminal)
            },
            PaletteItem(id: "a.focusEditor", group: .action, title: "Focus the Editor", subtitle: nil, symbol: "doc.text", command: "columns.editor") {
                [weak self] _, _ in self?.focusColumn(.editor)
            },
            PaletteItem(
                id: "a.goToFile", group: .action, title: "Go to File…", subtitle: "A file of this checkout by name, name:line; the key in the editor", symbol: "doc.text.magnifyingglass",
                command: "editor.goToFile"
            ) {
                [weak self] _, _ in self?.goToFile()
            },
            PaletteItem(id: "a.focusRight", group: .action, title: "Focus the Right Pane", subtitle: "Changes, pull request, browser…", symbol: "sidebar.right", command: "columns.right") {
                [weak self] _, _ in self?.focusColumn(.right)
            },
            PaletteItem(id: "a.focusInbox", group: .action, title: "Focus the Inbox", subtitle: "J and K to move", symbol: "tray", command: "columns.inbox") {
                [weak self] _, _ in self?.focusColumn(.inbox)
            },
            PaletteItem(id: "a.nextColumn", group: .action, title: "Next Column", subtitle: "The keyboard to the next open column", symbol: "arrow.right.to.line", command: "columns.next") {
                [weak self] _, _ in self?.focusColumn(by: 1)
            },
            PaletteItem(id: "a.previousColumn", group: .action, title: "Previous Column", subtitle: nil, symbol: "arrow.left.to.line", command: "columns.previous") {
                [weak self] _, _ in self?.focusColumn(by: -1)
            },
            PaletteItem(id: "a.peek", group: .action, title: "Tab Peek", subtitle: "Every tab's terminal, live", symbol: "rectangle.on.rectangle", command: "tabs.peek") {
                [weak self] _, _ in self?.toggleTabPeek(nil)
            },
            PaletteItem(id: "a.pullRequest", group: .action, title: "Show Pull Request", subtitle: "Checks, comments, review threads", symbol: "arrow.triangle.pull", command: "pullRequest.show") {
                [weak self] _, _ in self?.showPullRequest(nil)
            },
            PaletteItem(
                id: "a.createPullRequest", group: .action, title: "Create Pull Request…", subtitle: "This branch's commits, opened on GitHub — asked first",
                symbol: "arrow.triangle.pull", command: "pullRequest.create"
            ) { [weak self] _, _ in self?.createPullRequest(nil) },
            PaletteItem(
                id: "a.reviewBranch", group: .action, title: "Review Branch", subtitle: "This branch's changes in a tab, side by side",
                symbol: "rectangle.split.2x1", command: "review.branch"
            ) { [weak self] _, _ in self?.reviewBranch(nil) },
            PaletteItem(
                id: "a.reviewUncommitted", group: .action, title: "Review Uncommitted Changes",
                subtitle: "What isn't committed yet, in a tab", symbol: "plusminus"
            ) { [weak self] _, _ in self?.reviewUncommitted(nil) },
            PaletteItem(
                id: "a.reviewPullRequest", group: .action, title: "Review Pull Request", subtitle: "This branch's pull request, in a tab",
                symbol: "arrow.triangle.pull"
            ) { [weak self] _, _ in self?.reviewCurrentPullRequest() },
            PaletteItem(
                id: "a.cleanUp", group: .action, title: "Clean Up Merged Worktrees…", subtitle: "Fetch, then remove merged worktrees",
                symbol: "sparkles", command: "worktrees.cleanUp"
            ) { [weak self] _, _ in self?.cleanUpMergedWorktrees(nil) },
        ]
        if store.selected?.isSplit == true {
            items += [
                PaletteItem(id: "a.nextPane", group: .action, title: "Next Pane", subtitle: nil, symbol: "arrow.right.square", command: "splits.next") {
                    [weak self] _, _ in self?.focusSplit(from: nil, .next)
                },
                PaletteItem(id: "a.zoomPane", group: .action, title: "Zoom Pane", subtitle: "Alone, full size, and back", symbol: "arrow.up.left.and.arrow.down.right", command: "splits.zoom") {
                    [weak self] _, _ in self?.toggleSplitZoom(nil)
                },
                PaletteItem(id: "a.equalizePanes", group: .action, title: "Equalize Panes", subtitle: nil, symbol: "equal.square", command: "splits.equalize") {
                    [weak self] _, _ in self?.equalizeSplits(nil)
                },
                PaletteItem(id: "a.closePane", group: .action, title: "Close Pane", subtitle: nil, symbol: "xmark.square", command: "tabs.close") {
                    [weak self] _, _ in
                    guard let self, let tab = self.store.selected else { return }
                    self.closePane(tab.terminal, in: tab)
                },
            ]
        }
        items += Agent.allCases.map { agent in
            PaletteItem(id: "a.agent.\(agent.rawValue)", group: .action, title: "New \(agent.name) Tab", subtitle: nil, symbol: agent.symbol, command: agent.newTabCommand) {
                [weak self] _, _ in self?.newAgentTab(agent)
            }
        }
        items += [
            PaletteItem(id: "a.sidebar", group: .action, title: "Toggle Sidebar", subtitle: nil, symbol: "sidebar.left", command: "sidebar.toggle") { [weak self] _, _ in
                self?.toggleFileTree(nil)
            },
            PaletteItem(
                id: "a.overgit", group: .action, title: "Overgit",
                subtitle: "The checkout’s history, branches and worktrees", symbol: "arrow.triangle.branch", command: "overgit.show"
            ) { [weak self] _, _ in self?.showOvergit(nil) },
            PaletteItem(
                id: "a.api", group: .action, title: "API Client",
                subtitle: "The checkout’s Bruno collection: send requests, run their tests", symbol: "arrow.left.arrow.right", command: "api.show"
            ) { [weak self] _, _ in self?.showAPIClient(nil) },
            PaletteItem(
                id: "a.notes", group: .action, title: "Notes",
                subtitle: "The vault: Markdown notes, Obsidian’s and iCloud’s", symbol: "note.text", command: "notes.show"
            ) { [weak self] _, _ in self?.showNotes(nil) },
            PaletteItem(id: "a.dailyNote", group: .action, title: "Today’s Note", subtitle: nil, symbol: "calendar", command: "notes.daily") {
                [weak self] _, _ in self?.openDailyNote(nil)
            },
            PaletteItem(
                id: "a.quickNote", group: .action, title: "Quick Note…",
                subtitle: "One line to today’s note or the branch’s, under the time", symbol: "square.and.pencil.circle", command: "notes.quickNote"
            ) { [weak self] _, _ in
                // After the palette has given the keyboard back, or its
                // closing would take the field's.
                DispatchQueue.main.async { self?.showQuickNote(nil) }
            },
            PaletteItem(id: "a.newNote", group: .action, title: "New Note", subtitle: nil, symbol: "square.and.pencil", command: "notes.new") {
                [weak self] _, _ in self?.newNote(nil)
            },
            PaletteItem(id: "a.graph", group: .action, title: "Graph View", subtitle: "The notes and their links", symbol: "point.3.connected.trianglepath.dotted", command: "notes.graph") {
                [weak self] _, _ in self?.showNotesGraph(nil)
            },
            PaletteItem(
                id: "a.branchNote", group: .action, title: "Note for This Branch", subtitle: "Branches/<repo>/<branch> in the vault", symbol: "arrow.triangle.branch",
                command: "notes.branchNote"
            ) { [weak self] _, _ in self?.openBranchNote() },
            PaletteItem(
                id: "a.outputToNote", group: .action, title: "Last Command’s Output to Today’s Note", subtitle: nil, symbol: "text.append",
                command: "notes.outputToDaily"
            ) { [weak self] _, _ in self?.lastOutputToNote(nil) },
            PaletteItem(
                id: "a.sessionToNote", group: .action, title: SessionNote.commandTitle,
                subtitle: "The task, commits, changed files and cost, linked from the branch’s note", symbol: "doc.text.below.ecg"
            ) { [weak self] _, _ in
                guard let self, let tab = self.store.selected else { return NSSound.beep() }
                self.saveSessionToNote(tab)
            },
        ]
        // Obsidian's Insert template, while a note is open in the editor.
        if editor?.active?.isNote == true {
            items.append(
                PaletteItem(
                    id: "a.askNote", group: .action, title: "Ask an Agent About This Note", subtitle: "The selection in it, or all of it", symbol: "sparkles",
                    command: "notes.askAgent"
                ) {
                    [weak self] _, _ in self?.askAgentAboutNote()
                })
            let live = editor?.active?.livePreview == true
            items.append(
                PaletteItem(
                    id: "a.livePreview", group: .action, title: live ? "Show the Note’s Markdown" : "Live Preview",
                    subtitle: "This note as written, or as it reads while you edit it", symbol: "text.viewfinder", command: "notes.livePreview"
                ) { [weak self] _, _ in self?.editor?.toggleLivePreview() })
            items.append(
                PaletteItem(
                    id: "a.foldHeading", group: .action, title: "Fold Heading", subtitle: "The heading the caret is under, folded or opened — Live Preview",
                    symbol: "chevron.right.square"
                ) { [weak self] _, _ in self?.editor?.toggleHeadingFold() })
            if editor?.active?.foldedHeadings.isEmpty == false {
                items.append(
                    PaletteItem(id: "a.unfoldHeadings", group: .action, title: "Unfold All Headings", subtitle: nil, symbol: "chevron.down.square") {
                        [weak self] _, _ in self?.editor?.unfoldAllHeadings()
                    })
            }
            items.append(
                PaletteItem(
                    id: "a.runBlock", group: .action, title: "Run Code Block in Terminal", subtitle: "The shell block the caret is in, asked first",
                    symbol: "play.rectangle"
                ) { [weak self] _, _ in self?.editor?.runNoteBlockAtCaret() })
            items += notes.vault.templates.map { template in
                let name = template.deletingPathExtension().lastPathComponent
                return PaletteItem(id: "a.template.\(name)", group: .action, title: "Insert Template: \(name)", subtitle: nil, symbol: "doc.badge.plus") {
                    [weak self] _, _ in self?.editor?.insertTemplate(template)
                }
            }
        }
        items += editorPaletteItems()
        items += [
            PaletteItem(id: "a.diff", group: .action, title: "Changes", subtitle: "Changed files and their diffs", symbol: "plusminus", command: "changes.toggle") {
                [weak self] _, _ in self?.toggleDiff(nil)
            },
            PaletteItem(id: "a.snippet", group: .action, title: "New Snippet…", subtitle: nil, symbol: "text.badge.plus") { [weak self] _, _ in
                self?.editSnippet(nil)
            },
            PaletteItem(
                id: "a.commandHistory", group: .action, title: "Command History",
                subtitle: "What this folder has run: how it went, how long, how often", symbol: "clock.arrow.circlepath"
            ) { [weak self] _, _ in self?.showCommandHistory() },
            PaletteItem(id: "a.snippetsFile", group: .action, title: "Open Snippets File", subtitle: snippets.url.path, symbol: "doc.text") {
                [weak self] _, _ in
                // In Overterm's editor; the store follows what is saved there.
                guard let self else { return }
                self.openInEditor(self.snippets.fileForEditing())
            },
        ]
        items += store.tabs.map { tab in
            PaletteItem(
                id: "t.\(tab.id)", group: .tab, title: tab.title, subtitle: tab.workingDirectory,
                symbol: tab.agent?.symbol ?? (tab.isPinned ? "pin" : "terminal")
            ) { [weak self] _, _ in self?.store.reveal(tab) }
        }
        items += worktrees.worktrees.map { worktree in
            PaletteItem(
                id: "w.\(worktree.path.path)", group: .worktree, title: worktree.displayName, subtitle: worktree.path.path,
                symbol: worktree.isMain ? "house" : "arrow.triangle.branch"
            ) { [weak self] _, _ in self?.openWorktree(worktree) }
        }
        // The repository's own first, labelled with its name (EDIT-N6).
        items += repoSnippetPaletteItems()
        items += (Settings.shared.snippetsEnabled ? snippets.snippets : []).map { snippet in
            PaletteItem(
                id: "s.\(snippet.id)", group: .snippet, title: snippet.name, subtitle: snippet.command,
                symbol: "text.alignleft", detail: nil, failed: nil, placeholders: snippet.placeholders
            ) { [weak self] run, values in
                // Filled in the palette's own detail pane when it can be;
                // the sheet is still there for a snippet run from the
                // sidebar, where there is nowhere to type.
                guard let self else { return }
                if snippet.placeholders.isEmpty || !values.isEmpty {
                    self.type(snippet.filled(with: values), run: run)
                } else {
                    self.useSnippet(snippet, run: run)
                }
            }
        }
        for page in pages.all {
            let offered = page.paletteItems?() ?? []
            items += offered
            // A command the showing page already offers for its selection
            // (Kubernetes' Copy as kubectl) is that row, not a second one.
            if page.overlay == store.showingOverlay {
                let prefix = PaletteCommands.normalized(page.overlay.title) + ": "
                let titles = Set(
                    offered.filter { $0.group == .action }.map { item in
                        let title = PaletteCommands.normalized(item.title)
                        return title.hasPrefix(prefix) ? String(title.dropFirst(prefix.count)) : title
                    })
                items.removeAll { $0.group == .selection && titles.contains(PaletteCommands.normalized($0.title)) }
            }
        }
        items += branchPaletteItems()
        items += browserPaletteItems()
        items += browserMovePaletteItems()
        items += terraformPaletteItems()
        items += terraformPlanPaletteItems()
        items += databasePaletteItems()
        items += apiPaletteItems()
        items += layoutPaletteItems()
        items += notePaletteItems(matching: query)
        // Keys as bound now; then every menu command not offered yet, and
        // every setting (issue-tracker#22).
        items = PaletteCommands.withLiveKeys(items)
        if paletteFixedRows == nil { paletteFixedRows = menuPaletteItems(skipping: items) + settingsPaletteItems() }
        items += paletteFixedRows ?? []
        // History last in the unranked order — before you type, what you
        // want is an action; once you type, ranking decides.
        items += historyItems(matching: query)
        return items
    }

    /// Return (or a click) on a palette row: the palette goes, then the row
    /// does what it does. A row greyed with why (a verb its menu greys)
    /// keeps the palette and beeps, as the menu item would do nothing.
    /// False when it was greyed.
    @discardableResult
    package func choosePaletteItem(_ item: PaletteItem, run: Bool) -> Bool {
        guard item.unavailable == nil else {
            NSSound.beep()
            return false
        }
        // A setting's values, or a database's tables, listed in the palette's place.
        if run, item.choices != nil || item.search != nil {
            palette.choose(item)
            return true
        }
        hidePalette()
        item.perform(run, palette.values)
        return true
    }

    /// The verbs of the row selected on the page that shows (SET-N1), as
    /// its right-click menu has them — none over the terminal, or with
    /// nothing selected.
    package func selectedRowPaletteItems() -> [PaletteItem] {
        guard let overlay = store.showingOverlay, let selection = pages[overlay]?.selectedVerbs?(), !selection.verbs.isEmpty else { return [] }
        return PaletteItem.verbs(of: selection, page: overlay.title)
    }

    /// Every menu command ⌘K hasn't a row for: its title, where it is in
    /// the menu, the key bound now. Return does what the item does — and
    /// nothing, as the menu, when the item is greyed now.
    private func menuPaletteItems(skipping offered: [PaletteItem]) -> [PaletteItem] {
        guard let menu = NSApp.mainMenu else { return [] }
        let titles = Set(offered.filter { $0.group == .action }.map { PaletteCommands.normalized($0.title) })
        // A row that names its command covers the item too, whatever its
        // title says now ("Show the Note's Markdown" is Live Preview's).
        let commands = Set(offered.compactMap(\.command))
        return PaletteCommands.commands(in: menu, skipping: titles).compactMap { found in
            let item = found.item
            if let id = item.identifier?.rawValue, commands.contains(id) { return nil }
            // A feature switched off (Docker's Compose with Docker off) is
            // left out, as its hand-written rows are: the window's own
            // validation says so. What another responder answers (Save,
            // Find…) is asked when chosen, from where the keyboard was.
            if item.target == nil, let action = item.action, responds(to: action), !validateMenuItem(item) { return nil }
            let place = found.path.joined(separator: " ▸ ")
            // Only a command's identifier is unique; AppKit names other items by their selector.
            let id = item.identifier.map(\.rawValue).flatMap { KeyCommands.byID[$0]?.id } ?? place + "." + item.title
            return PaletteItem(
                id: "menu.\(id)", group: .action, title: item.title,
                subtitle: PaletteCommands.subtitle(place.isEmpty ? nil : place, key: PaletteCommands.key(of: item)), symbol: "filemenu.and.selection"
            ) { [weak self] _, _ in
                if let opener = self?.paletteOpener, let window = self?.window { window.makeFirstResponder(opener) }
                item.menu?.update()
                guard item.isEnabled, let action = item.action else { return NSSound.beep() }
                NSApp.sendAction(action, to: item.target, from: item)
            }
        }
    }

    /// Every setting: its title, where it is and its value now; Return opens
    /// Settings on its row — or turns a plain on/off one, never a security
    /// one (`PaletteSettings`). Then every theme the catalogue has read:
    /// Return uses it, as the gallery's pick; ⌥Return shows it there.
    private func settingsPaletteItems() -> [PaletteItem] {
        let settings = PaletteSettings.items { [weak self] spec in self?.openSettings(spec.section, focus: spec.key) }
        // Read once a launch, off the main thread; the rows come when it has.
        let catalog = ThemeCatalog.shared
        catalog.load()
        let slot = paletteThemeSlot
        let themes = PaletteSettings.themeItems(
            catalog.entries, current: Settings.shared.string(slot.key),
            apply: { [weak self] name in self?.settingsPage.setTheme(name, in: self?.paletteThemeSlot ?? .dark, settings: .shared) },
            open: { [weak self] name in
                guard let self else { return }
                self.settingsPage.themeShowing = .all
                self.settingsPage.themeSearch = name
                self.openSettings(.themes, focus: self.paletteThemeSlot.key)
            })
        return settings + themes
    }

    /// The theme ⌘K sets: the one in force now — the light half while
    /// following macOS in light mode — as the gallery's slot would be.
    private var paletteThemeSlot: ThemeSlot {
        guard Settings.shared.followsSystemAppearance else { return .dark }
        return window?.effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .aqua ? .light : .dark
    }

    /// The history rows for a query. Rebuilt as you type, because ranking
    /// them *is* the feature ("this folder first", then recency).
    private func historyItems(matching query: String) -> [PaletteItem] {
        let folder = store.selected?.terminal.workingDirectory ?? store.selected?.workingDirectory
        return history.ranked(query: query, folder: folder).map { entry in
            var item = PaletteItem(
                id: "h.\(entry.command)", group: .history, title: entry.command, subtitle: entry.ago(),
                symbol: "clock", detail: detail(of: entry), failed: entry.failed
            ) { [weak self] run, _ in self?.type(entry.command, run: run) }
            item.forget = { [weak self] in self?.forgetHistory(entry.command) }
            return item
        }
    }

    /// A history row forgotten: out of the history, and out of the palette
    /// showing it.
    package func forgetHistory(_ command: String) {
        history.forget(command)
        palette.forget(id: "h.\(command)")
    }

    /// ⌘K's Clear Command History…: asked, then all of it gone.
    package func clearCommandHistory() {
        guard let window, !history.entries.isEmpty else { return }
        let alert = NSAlert()
        alert.messageText = "Clear the command history?"
        let palette = KeyHints.key("palette.show") ?? "the Command Palette"
        alert.informativeText = "The \(history.entries.count) commands \(palette) remembers are forgotten. Your shell's own history is left alone."
        alert.addButton(withTitle: "Clear")
        alert.addButton(withTitle: "Cancel")
        alert.beginSheetModal(for: window) { [weak self] response in
            guard response == .alertFirstButtonReturn else { return }
            self?.history.clear()
        }
    }

    private func detail(of entry: HistoryEntry) -> String {
        var parts = ["Last run \(entry.ago())"]
        if let folder = entry.folder { parts.append("in \((folder as NSString).lastPathComponent)") }
        if !entry.outcome.isEmpty { parts.append("· \(entry.outcome)") }
        if entry.runs > 1 { parts.append("· \(entry.runs) times") }
        return parts.joined(separator: " ")
    }

    /// What New Task does once the sheet is filled in: the worktree, then a
    /// tab in it named after the branch, with the agent started.
    /// `kubeContext`: the tab pinned to it, as Terminal in this context
    /// pins one (3.11) — read and checked before the worktree is made, so a
    /// pin refused leaves nothing behind; its file written after it, so a
    /// worktree that fails leaves none either. `task`: what the agent is to
    /// do, typed into it once it is up (`sendTaskText`); nothing for a shell.
    /// `comparison`: the Try with… it is a sibling of (ERA-N9), kept in its
    /// record. `startAgent: false` opens its agent's tab without typing
    /// the agent's command or its task (the scenarios). `startedBy`: the
    /// agent that proposed it — its panes and record marked, its text sent
    /// under a line saying so. Returns its tab.
    @discardableResult
    package func createTask(
        repo: URL, branch: String, base: String, agent: Agent?, startStack: Bool = false, kubeContext: String? = nil, kubeOrigin: [URL?]? = nil,
        task: String = "", setup: TaskSetup = TaskSetup(), layout: SavedLayout? = nil, arguments: String = "", comparison: String? = nil, startAgent: Bool = true,
        permissionMode: String? = nil, isolation: AgentIsolation = .none, containerNetwork: AgentContainerNetwork? = nil,
        cloneDependencies: Bool = false, startedBy: TaskRecord.StartedByAgent? = nil
    ) async throws -> Tab? {
        if let problem = TaskSetup.commandProblem(setup.command) { throw TaskSetupProblem(message: problem) }
        var checked: (pin: KubeTerminalPin, kubeconfigs: [URL])?
        if let kubeContext { checked = try await kubernetesTaskPin(kubeContext, repo: repo, offered: kubeOrigin) }
        let path = try await TaskCreator.create(repo: repo, branch: branch, base: base, location: Settings.shared.worktreeLocation)
        // Its port block, before any pane opens in it (ACT-N1): only where
        // the repository turned it on.
        reserveTaskPorts(for: path, repo: repo, name: branch, ports: setup.ports)
        // Its untracked files before anything runs in it (D-7 (a)): copied, never read.
        // Off the main thread (a folder may be large), awaited before the tab: nothing starts before it is copied.
        let copied: TaskSetupCopy.Report? =
            setup.copy.isEmpty
            ? nil
            : await withCheckedContinuation { continuation in
                let paths = setup.copy
                DispatchQueue.global(qos: .utility).async { continuation.resume(returning: TaskSetupCopy.copy(paths, from: repo, into: path)) }
            }
        // Its dependencies cloned from the repository's (Disk, stage 6), before
        // anything runs in it: APFS clones, never a copy.
        let cloned = cloneDependencies ? await cloneTaskDependencies(from: repo, into: path) : nil
        // Its roots read before its agent starts: a production one denies it Terraform's writes (3.4).
        if agent != nil, Settings.shared.terraformAgentWriteGuard { await TerraformAgentGuards.shared.decide(path) }
        // And where its kubectl goes: a production context denies it kubectl's and helm's writes (ERA-N6).
        if agent != nil, Settings.shared.kubernetesEnabled, Settings.shared.agentPolicyProfiles.contains(.productionClusterWrites) {
            await KubeAmbientContexts.shared.readOnce()
        }
        var pinned: (environment: [String: String], pin: KubeTerminalPin)?
        if let checked {
            do {
                pinned = try KubeTerminalLaunch.prepare(checked.pin, kubeconfigs: checked.kubeconfigs)
            } catch {
                throw KubeTerminalLaunch.Problem.file(
                    "The worktree is at \(path.path), but its tab couldn't be pinned to \(checked.pin.context): \(error.localizedDescription)")
            }
        }
        // Isolation = container: its image, its container, then its tab (`openInContainer`).
        // What stops it is thrown once the task's record and the list are in place.
        var containerProblem: Error?
        let contained = isolation == .container && agent != nil
        var made: Tab?
        if contained {
            do {
                made = try await openInContainer(
                    worktree: path, task: branch, agent: agent, startAgent: startAgent, setup: setup.command, arguments: arguments,
                    mode: permissionMode, network: containerNetwork)
            } catch {
                containerProblem = error
            }
        } else if let pinned {
            newTab(
                in: path, agent: agent, environment: pinned.environment, kubePin: pinned.pin, setup: setup.command, arguments: arguments,
                mode: permissionMode, isolation: isolation)
        } else {
            newTab(
                in: path, agent: agent, startAgent: startAgent, command: agent == nil ? nil : taskStandInAgent, setup: setup.command, arguments: arguments,
                mode: permissionMode, isolation: isolation)
        }
        if !contained { made = store.selected }
        // Before its agent can ask for its tools.
        if startedBy != nil { made?.terminals.forEach { $0.startedByAgent = true } }
        made?.customTitle = branch
        // Its record, which outlives the tab (ERA-N1).
        TaskRecords.shared.started(
            TaskRecord(
                worktree: TaskRecord.key(path), repo: TaskRecord.key(repo), branch: branch, base: base,
                task: task.trimmingCharacters(in: .whitespacesAndNewlines), agent: agent, comparison: comparison,
                startedByAgent: startedBy))
        // A saved layout's tabs beside it, in the worktree, one island named after the branch (TERM-N2).
        if let layout, let tab = made {
            let opened = openLayout(layout, in: path, island: branch, joining: tab, isolation: contained ? .none : isolation)
            if startedBy != nil { opened.flatMap(\.terminals).forEach { $0.startedByAgent = true } }
        }
        if let copied, !copied.skipped.isEmpty { tellTaskSetupSkipped(copied, branch: branch) }
        if let cloned { tellDependencyClone(cloned, branch: branch) }
        // Its text waits for the agent on its own: the sheet closes now. A
        // setup command (npm ci) may take a while before the agent starts.
        // Not into a container: its agent's start can't be seen from here yet.
        if agent != nil, startAgent, !contained, let text = TaskPromptWait.text(task), let tab = made {
            let timeout = setup.command.isEmpty ? TaskPromptWait.timeout : TaskPromptWait.timeoutAfterSetup
            let sent = startedBy.map { AgentTaskProposal.sent(text, by: $0.agent) } ?? text
            Task { @MainActor [weak self] in await self?.sendTaskText(sent, to: tab, branch: branch, timeout: timeout) }
        }
        Start.shared.note(.taskCreated)
        await worktrees.refresh()
        await prepareTerraformWorktree(path)
        // Its own stack, in a tab beside it — the page's Up, which looks at
        // its ports and its name first, and which a scenario records.
        if startStack, ComposeProjects.composeFile(in: path) != nil { await dockerPage.up(.checkout(path)) }
        if let containerProblem { throw containerProblem }
        return made
    }

    // MARK: Snippets

    /// Types a snippet into the selected terminal — Return too when `run` —
    /// asking for its placeholder values first if it has any.
    package func useSnippet(_ snippet: Snippet, run: Bool) {
        guard snippet.placeholders.isEmpty else {
            presentSheet { close in
                SnippetFillView(
                    snippet: snippet,
                    onUse: { [weak self] command, run in
                        close()
                        self?.type(command, run: run)
                    },
                    onCancel: close)
            }
            return
        }
        type(snippet.command, run: run)
    }

    package func type(_ command: String, run: Bool) {
        guard let terminal = store.selected?.terminal else { return }
        terminal.insertText(command)
        if run { terminal.pressReturn() }
        focusSelectedTerminal()
    }

    package func editSnippet(_ snippet: Snippet?) { editSnippet(snippet ?? Snippet(name: "", command: ""), isNew: snippet == nil) }

    /// History's Save as Snippet… (EDIT-N7): the editor, as New Snippet
    /// opens it, with the command already in.
    package func saveHistoryAsSnippet(_ entry: HistoryEntry) {
        editSnippet(Snippet(name: "", command: entry.command), isNew: true)
    }

    private func editSnippet(_ snippet: Snippet, isNew: Bool) {
        presentSheet { close in
            SnippetEditorView(
                snippet: snippet,
                isNew: isNew,
                onSave: { [weak self] edited in
                    guard let self else { return close() }
                    if self.snippets.upsert(edited) { return close() }
                    // Not saved: the sheet stays, with what was typed, and says why.
                    self.snippetNotSaved()
                },
                onCancel: close)
        }
    }

    /// A snippet the store refused to save — snippets.json can't be read,
    /// or what it holds couldn't be set aside — said over the sheet, which
    /// stays open with what was typed.
    private func snippetNotSaved() {
        let alert = NSAlert()
        alert.messageText = Self.snippetNotSavedTitle
        alert.informativeText = Self.snippetNotSavedDetail(snippets.url.path)
        alert.addButton(withTitle: "OK")
        if let sheet = window?.attachedSheet { alert.beginSheetModal(for: sheet) } else { NSSound.beep() }
    }

    package static let snippetNotSavedTitle = "The snippet wasn't saved"
    package static func snippetNotSavedDetail(_ path: String) -> String {
        "\(path) can't be read, or couldn't be set aside, so nothing was written to it. Check the file, then press Save again."
    }

    /// The Snippets panel's Delete… (EDIT-U10): asked on the window, the
    /// snippet named; nothing deleted before the button. Whether it went.
    @discardableResult
    package func deleteSnippet(_ snippet: Snippet) async -> Bool {
        let window = window
        return await snippets.delete(snippet) { question in await question.ask(on: window) != nil }
    }

    /// Shows a SwiftUI view as a sheet; the builder gets the closure that
    /// dismisses it.
    /// `ended` runs once the sheet is gone, however it was put away.
    package func presentSheet<Content: View>(ended: (@MainActor () -> Void)? = nil, _ build: (@escaping () -> Void) -> Content) {
        guard let window else { return }
        let sheet = NSWindow(contentRect: .zero, styleMask: [.titled], backing: .buffered, defer: false)
        let close = { [weak window, weak sheet] in
            guard let window, let sheet else { return }
            window.endSheet(sheet)
        }
        sheet.contentViewController = NSHostingController(rootView: build(close))
        // Over the Docker page, its list: the terminal is hidden under it,
        // and keys sent there would type into a shell nobody sees.
        window.beginSheet(sheet) { [weak self] _ in
            ended?()
            self?.focusAfterSheet()
        }
    }

    /// `action`, when given, is a second button beside OK, run once the
    /// alert is gone.
    private func showAlert(_ title: String, _ message: String, action: (title: String, run: @MainActor () -> Void)? = nil) {
        guard let window else { return }
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = message
        guard let action else {
            alert.beginSheetModal(for: window)
            return
        }
        alert.addButton(withTitle: "OK")
        alert.addButton(withTitle: action.title)
        alert.beginSheetModal(for: window) { response in
            guard response == .alertSecondButtonReturn else { return }
            // After the sheet has gone: the action may begin one of its own.
            Task { @MainActor in action.run() }
        }
    }

    // MARK: Paths

    /// `url` as the selected tab's shell would write it: relative to its cwd
    /// when inside it, else absolute.
    package func relativePath(_ url: URL) -> String {
        Self.relativePath(url, cwd: store.selected?.workingDirectory)
    }

    package nonisolated static func relativePath(_ url: URL, cwd: String?) -> String { ShellPaths.relativePath(url, cwd: cwd) }

    /// Types the path into the selected terminal, shell-quoted, with a
    /// trailing space so the next word can follow.
    package func insertPath(_ url: URL) {
        guard let terminal = store.selected?.terminal else { return }
        terminal.leaveCopyMode()
        terminal.insertText(Self.shellQuoted(relativePath(url)) + " ")
        focusSelectedTerminal()
    }

    /// Leaves plain paths bare; anything with shell metacharacters goes in
    /// single quotes.
    package nonisolated static func shellQuoted(_ path: String) -> String { ShellPaths.shellQuoted(path) }

    // MARK: Closing — always asks (only a shell's own exit closes silently)

    /// Whether the window close has been confirmed, so quitting right after
    /// doesn't ask a second time.
    package private(set) var closeConfirmed = false

    /// Closes a tab after confirming.
    package func closeTab(_ tab: Tab) {
        closeTabs([tab])
    }

    /// Close Other Tabs' and Close Tabs to the Right's tabs: those the strip
    /// draws, and apart those it hides — a stashed or collapsed island's,
    /// another island's while one is focused. Pinned ones never.
    package enum CloseScope { case others, right }

    package func closeScope(_ scope: CloseScope, of tab: Tab) -> (drawn: [Tab], hidden: [Tab]) {
        let candidates: [Tab]
        switch scope {
        case .others: candidates = store.tabs.filter { $0 !== tab }
        case .right: candidates = store.index(of: tab).map { Array(store.tabs[($0 + 1)...]) } ?? []
        }
        let unpinned = candidates.filter { !$0.isPinned }
        return (unpinned.filter { store.isDrawn($0) }, unpinned.filter { !store.isDrawn($0) })
    }

    /// Suspend Other Tabs: once, naming them (6.10, an action on several
    /// targets lists them); Cancel stops nothing. Suspend Tab alone still
    /// acts at once.
    package func confirmSuspend(_ asked: [Tab]) {
        guard !asked.isEmpty, let window else { return }
        // A terraform write's tab is passed over, and said (TERM-G6).
        let writing = asked.filter { !terraformWrites(tabs: [$0], path: .tabs).isEmpty }
        let tabs = asked.filter { tab in !writing.contains { $0 === tab } }
        guard !tabs.isEmpty else { return presentSuspendRefusal(writing) }
        let alert = NSAlert()
        alert.messageText = tabs.count == 1 ? "Suspend “\(tabs[0].title)”?" : "Suspend \(tabs.count) tabs?"
        alert.informativeText = Self.suspendQuestion(tabs, passedOver: writing)
        alert.addButton(withTitle: tabs.count == 1 ? "Suspend Tab" : "Suspend \(tabs.count) Tabs")
        alert.addButton(withTitle: "Cancel")
        alert.beginSheetModal(for: window) { [weak self] response in
            guard response == .alertFirstButtonReturn, let self else { return }
            // Each read again: one closed or suspended meanwhile is left be.
            for tab in tabs where self.store.tabs.contains(where: { $0 === tab }) && !tab.isSuspended { self.suspendTab(tab) }
        }
    }

    /// The question's words: every tab by name, an agent's named, eight at
    /// most.
    package static func suspendQuestion(_ tabs: [Tab], passedOver writing: [Tab] = []) -> String {
        let names = tabs.prefix(8).map { tab in tab.agent.map { "\($0.name) in “\(tab.title)”" } ?? "“\(tab.title)”" }
        let more = tabs.count > 8 ? ", and \(tabs.count - 8) more" : ""
        let said = "Their processes stop where they are until you resume them: \(names.joined(separator: ", "))\(more)."
        guard !writing.isEmpty else { return said }
        let skipped = writing.map { "“\($0.title)”" }.joined(separator: ", ")
        return said + "\n\n" + "Left running: \(skipped). " + ActivitySignalCheck.terraformSuspend
    }

    /// Every tab Suspend Other Tabs was given runs a terraform write.
    private func presentSuspendRefusal(_ writing: [Tab]) {
        guard let window, window.attachedSheet == nil else { return NSSound.beep() }
        let alert = NSAlert()
        alert.messageText = writing.count == 1 ? "“\(writing[0].title)” isn't suspended" : "None of the \(writing.count) tabs is suspended"
        alert.informativeText = ActivitySignalCheck.terraformSuspend
        alert.beginSheetModal(for: window)
    }

    /// Closes several tabs behind one confirmation. `hidden`: tabs the strip
    /// doesn't draw that the same verb would reach — named in the question
    /// with a box, unticked, and closed only when it is ticked.
    package func closeTabs(_ tabs: [Tab], hidden: [Tab] = []) {
        guard !tabs.isEmpty, let window else { return }
        // A terraform write in one of their panes asks first, whatever the setting (4.8).
        if terraformCloseGuard(tabs: tabs, path: .tabs, proceed: { [weak self] in tabs.forEach { self?.removeTab($0) } }) { return }
        // Settings ▸ General ▸ Ask before closing: only when something runs.
        if !Self.needsCloseConfirmation(tabs) { return tabs.forEach { removeTab($0) } }
        if tabs.count == 1 { store.select(tabs[0]) }
        // What closing leaves running, from a fresh census (6.9, D-16).
        let panes = tabs.flatMap(\.terminals)
        Task { @MainActor [weak self] in
            guard let self else { return }
            // One census for both: what the hidden tabs leave running is
            // listed too, for when they are ticked to close.
            let survivors = await self.closeSurvivors(panes, hidden: hidden.flatMap(\.terminals))
            let alive = { (list: [Tab]) in list.filter { tab in self.store.tabs.contains { $0 === tab } } }
            self.askToClose(alive(tabs), hidden: alive(hidden), survivors: survivors.shown, hiddenSurvivors: survivors.hidden, on: window)
        }
    }

    private func askToClose(
        _ tabs: [Tab], hidden: [Tab] = [], survivors: ActivitySurvivors, hiddenSurvivors: ActivitySurvivors = ActivitySurvivors(), on window: NSWindow
    ) {
        guard !tabs.isEmpty else { return }
        let alert = NSAlert()
        alert.messageText = tabs.count == 1 ? "Close “\(tabs[0].title)”?" : "Close \(tabs.count) tabs?"
        // What runs in them goes on for a moment (`+CloseGrace`): End Now
        // for who closes a tab to stop it. The hidden ones count: ticked,
        // they may be the window's last, which leaves nothing to come back to.
        let seconds = closeGrace(for: tabs + hidden)
        let graced = seconds > 0 && tabs.contains(where: Self.isBusy)
        // The window goes with its last tab, and what still runs out its grace.
        let ending = store.tabs.allSatisfy { tab in tabs.contains { $0 === tab } } ? CloseGrace.ending(store.closing.map(\.tab.title)) : ""
        alert.informativeText = [Self.closeWarning(for: tabs, grace: graced ? seconds : 0), ending, survivors.said].filter { !$0.isEmpty }
            .joined(separator: "\n\n")
        alert.addButton(withTitle: tabs.count == 1 ? "Close Tab" : "Close \(tabs.count) Tabs")
        if graced { alert.addButton(withTitle: "End Now") }
        alert.addButton(withTitle: "Cancel")
        alert.alertStyle = .warning
        let boxes = Self.survivorBoxes(survivors)
        let hiddenBox = hidden.isEmpty ? nil : NSButton(checkboxWithTitle: hiddenBoxTitle(hidden), target: nil, action: nil)
        hiddenBox?.state = .off
        hiddenBox?.setAccessibilityIdentifier("close.hiddenTabs")
        // What the hidden tabs leave running: listed under their box, a
        // box each, usable only while their tabs are ticked to close.
        let hiddenBoxes = hidden.isEmpty ? nil : Self.survivorBoxes(hiddenSurvivors)
        let follower = hiddenBoxes.map { SurvivorBoxesFollow(boxes: $0.1.map(\.0)) }
        follower?.follow(on: false)
        if let hiddenBox, let follower {
            hiddenBox.target = follower
            hiddenBox.action = #selector(SurvivorBoxesFollow.toggled(_:))
            objc_setAssociatedObject(alert, &SurvivorBoxesFollow.key, follower, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
        }
        alert.accessoryView = Self.stacked([hiddenBox, hiddenBoxes?.0, boxes?.0].compactMap { $0 })
        alert.beginSheetModal(for: window) { [weak self] response in
            guard let self, response == .alertFirstButtonReturn || graced && response == .alertSecondButtonReturn else { return }
            let seconds = response == .alertFirstButtonReturn ? seconds : 0
            self.close(tabs, grace: seconds, survivors: boxes?.1 ?? [])
            guard hiddenBox?.state == .on else { return }
            // Ticked: closed too, read again — and a terraform write among
            // them still asks first (4.8). Their survivors are settled as
            // the sheet said, only once their tabs have closed.
            let still = hidden.filter { tab in self.store.tabs.contains { $0 === tab } }
            let close: (Int) -> Void = { [weak self] seconds in
                self?.close(still, grace: seconds, survivors: hiddenBoxes?.1 ?? [])
            }
            if self.terraformCloseGuard(tabs: still, path: .tabs, proceed: { close(0) }) { return }
            close(seconds)
        }
    }

    /// A window's close, confirmed (ACT-G1): the unticked kept, the ticked
    /// stopped first — the controller may be gone once it closes; what
    /// wasn't stopped is said on the window — then it closes. Here, as
    /// `closeConfirmed` is set only in this file.
    package func closeWindow(_ window: NSWindow, settling boxes: [(NSButton, ActivitySurvivors.Survivor)]) {
        Self.keepUnticked(boxes)
        // Asked again here, the closing tabs' too: this answer is the one.
        store.forgetClosingAnswers()
        let close: @MainActor @Sendable () -> Void = { [weak self] in
            self?.closeConfirmed = true
            window.close()
        }
        guard boxes.contains(where: { $0.0.state == .on }) else { return close() }
        Task { @MainActor [weak self] in
            guard let self else { return close() }
            let unsent = await self.stopTicked(boxes)
            if unsent?.isEmpty == true { return close() }
            let alert = NSAlert()
            alert.messageText = unsent == nil ? "Not sent" : "Not every ticked process was stopped"
            alert.informativeText = unsent?.joined(separator: "\n") ?? "The processes couldn't be read again: nothing was sent."
            alert.addButton(withTitle: "Close Window")
            alert.beginSheetModal(for: window) { _ in close() }
        }
    }

    /// The box's words: how many the strip hides, where, and how many of
    /// them still run something.
    package func hiddenBoxTitle(_ hidden: [Tab]) -> String {
        let busy = hidden.filter { $0.terminals.contains { $0.needsConfirmClose } }.count
        let running = busy == 0 ? "" : busy == hidden.count ? ", all still running" : ", \(busy) still running"
        let count = hidden.count == 1 ? "the tab" : "the \(hidden.count) tabs"
        return "Also close \(count) the strip hides — \(store.hiddenSummary(hidden).joined(separator: "; "))\(running)"
    }

    /// Accessory views one under another, sized: an alert lays out its
    /// accessory by its frame, and a bare checkbox's is empty.
    private static func stacked(_ views: [NSView]) -> NSView? {
        guard !views.isEmpty else { return nil }
        let stack = NSStackView(views: views)
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 8
        stack.frame = NSRect(x: 0, y: 0, width: 420, height: stack.fittingSize.height)
        return stack
    }

    /// Whether closing these tabs asks first: always, unless Settings says
    /// only when something runs in them — a pane's process, or a
    /// port-forward the tab asked for that hasn't stopped (its pill).
    /// `quitting`: every forward that runs counts, whatever tab asked for
    /// it, since quitting stops them all.
    package static func needsCloseConfirmation(
        _ tabs: [Tab], forwards: [KubeForward] = KubeForwards.shared.forwards, quitting: Bool = false,
        confirmClose: Settings.CloseConfirmation = Settings.shared.confirmClose
    ) -> Bool {
        confirmClose == .always || tabs.contains { $0.terminals.contains { $0.needsConfirmClose } }
            || !runningForwards(of: tabs, in: forwards, quitting: quitting).isEmpty
            // What carries their tags and will keep running counts (D-16).
            || hasSurvivors(tabs.flatMap(\.terminals))
    }

    /// The forwards closing these tabs (or quitting) is about: those not
    /// stopped that one of them asked for — every one, quitting.
    package static func runningForwards(of tabs: [Tab], in forwards: [KubeForward], quitting: Bool) -> [KubeForward] {
        let ids = Set(tabs.map(\.id))
        return forwards.filter { forward in !forward.state.isStopped && (quitting || forward.spec.tab.map { ids.contains($0) } == true) }
    }

    /// The dim over panes without the keyboard (Settings ▸ Appearance).
    /// Settings that change the chrome alone, applied without Ghostty.
    package static let chromeKeys: Set<String> = ["appearance.accent"]

    private func setBodyInsets() {
        guard bodyInsets.count == 4 else { return }
        let gap = CardColumn.gap
        bodyInsets[0].constant = gap
        bodyInsets[1].constant = gap / 2
        bodyInsets[2].constant = -gap / 2
        bodyInsets[3].constant = -gap
    }

    /// Settings ▸ Appearance ▸ Interface changed the sizes: everything lays
    /// itself out again, and the SwiftUI views (which all observe the
    /// theme) draw at the new ones.
    package func applyMetrics() {
        setBodyInsets()
        for item in split.splitViewItems { item.viewController.view.needsLayout = true }
        hosts.values.forEach { $0.needsLayout = true }
        theme?.objectWillChange.send()
        sizeStrip()
        split.view.needsLayout = true
        window?.contentView?.needsLayout = true
        window?.groundChanged()
    }

    /// The translucent window's ground, behind everything in the content view.
    private var ground: WindowGroundView? {
        window?.contentView?.subviews.first { $0 is WindowGroundView } as? WindowGroundView
    }

    private func installGround() {
        guard ground == nil, let content = window?.contentView else { return }
        let view = WindowGroundView(frame: content.bounds)
        view.autoresizingMask = [.width, .height]
        view.isHidden = true
        content.addSubview(view, positioned: .below, relativeTo: content.subviews.first)
    }

    /// Settings ▸ Appearance ▸ Opacity; 1 is opaque. Not in native full
    /// screen, where there is no desktop to show — Ghostty's own rule. (The
    /// surfaces still paint no background then: the terminal's card does.)
    package var windowOpacity: CGFloat {
        if window?.styleMask.contains(.fullScreen) == true { return 1 }
        let setting = CGFloat(min(max(Settings.shared.number("appearance.backgroundOpacity") ?? 1, 0.3), 1))
        return ReduceTransparency.opacity(setting, reduced: ReduceTransparency.shared.reduced)
    }

    package static var paneDim: NSColor { GhosttyRuntime.shared.backgroundColor.withAlphaComponent(Settings.shared.unfocusedPaneDim) }
    /// Between a tab's panes: the terminal's own text, nearly all the way
    /// out of the way.
    package static var paneDivider: NSColor { GhosttyRuntime.shared.foregroundColor.withAlphaComponent(0.18) }

    /// Settings take effect as they change — from the Settings tab, or
    /// settings.json / keybindings.json edited by hand: Ghostty's options
    /// and keys are rewritten into the overrides file and every terminal
    /// reloads its config (debounced: a slider moves in small steps); menu
    /// keys change at once; the pane dim repaints; the editor's text resizes.
    private func applySettingsAsTheyChange() {
        let settings = Settings.shared
        let keybindings = Keybindings.shared
        // Edited while Overterm was closed, the files may say more than the
        // overrides written last time.
        writeGhosttyOverrides()
        keybindings.apply(to: NSApp.mainMenu)
        let ghosttyKeys = Set(SettingsSchema.all.compactMap { $0.ghostty == nil ? nil : $0.key })
        settings.changes
            .filter { !$0.isDisjoint(with: ghosttyKeys) }
            .map { _ in () }
            .merge(with: keybindings.changes)
            .debounce(for: .milliseconds(250), scheduler: DispatchQueue.main)
            .sink { [weak self] in self?.writeGhosttyOverrides() }
            .store(in: &cancellables)
        keybindings.changes
            .sink { Keybindings.shared.apply(to: NSApp.mainMenu) }
            .store(in: &cancellables)
        NotificationCenter.default.addObserver(
            forName: GhosttyRuntime.configReloaded, object: nil, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.applyTerminalColors() }
        }
        // Settings ▸ Accessibility ▸ Interface contrast, or macOS's Increase
        // Contrast: the chrome drawn again. `@Published` sends before the
        // value is in, so the repaint waits a turn of the run loop.
        IncreaseContrast.shared.$high
            .dropFirst()
            .removeDuplicates()
            .receive(on: DispatchQueue.main)
            .sink { [weak self] _ in self?.applyTerminalColors() }
            .store(in: &cancellables)
        // macOS's Reduce Transparency: the window and the surfaces opaque
        // (or translucent again, as Settings ▸ Appearance ▸ Opacity says).
        ReduceTransparency.shared.$reduced
            .dropFirst()
            .removeDuplicates()
            .receive(on: DispatchQueue.main)
            .sink { [weak self] _ in
                self?.writeGhosttyOverrides()
                self?.applyTerminalColors()
            }
            .store(in: &cancellables)
        settings.changes
            .sink { [weak self] keys in
                guard let self else { return }
                if keys.contains("appearance.unfocusedPaneDim") { self.hosts.values.forEach { $0.dimColor = Self.paneDim } }
                // The chrome's own settings: no Ghostty reload says so.
                if !keys.isDisjoint(with: Self.chromeKeys) { self.applyTerminalColors() }
                if keys.contains("appearance.folderThemes") { self.applyTabThemes() }
                if !keys.isDisjoint(with: ChromeMetrics.keys) {
                    ChromeMetrics.apply()
                    self.applyMetrics()
                }
                if keys.contains("notifications.dockBadge") { self.updateAttentionBadge() }
                if keys.contains(where: { $0.hasPrefix("browser.") }) { self.browserSettingsChanged() }
                if keys.contains(where: { $0.hasPrefix("api.") }) { self.apiSettingsChanged() }
                if keys.contains(where: { $0.hasPrefix("notes.") }) { self.notesSettingsChanged() }
                if keys.contains(where: { $0.hasPrefix("database.") }) { self.databaseSettingsChanged() }
                if keys.contains(where: { $0.hasPrefix("docker.") }) { self.dockerSettingsChanged(keys) }
                // Agents' Kubernetes tools come and go with the settings.
                if keys.contains(where: { $0.hasPrefix("kubernetes.") }) {
                    BrowserBridge.shared.update()
                    self.kubernetesPanelSettingsChanged()
                }
                if keys.contains(where: { $0.hasPrefix("terraform.") }) {
                    self.terraformPanelSettingsChanged()
                    self.terraformPageSettingsChanged()
                }
                // Claude Code's hooks are heard by the bridge (ERA-G2).
                if keys.contains("agents.hooks") { BrowserBridge.shared.update() }
                if keys.contains("activity.interval") { self.activityIntervalChanged() }
                if keys.contains(where: { $0.hasPrefix("activity.") }) { self.activitySettingsChanged() }
                if keys.contains(where: { $0.hasPrefix("disk.") }) { self.diskSettingsChanged() }
                if !keys.isDisjoint(with: Self.sidebarPanelKeys) { self.sidebarPanelsChanged() }
                if keys.contains("general.sidebarRail") { self.sizeSidebarColumn() }
                let editorKeys = keys.filter { $0.hasPrefix("editor.") }
                if !editorKeys.isEmpty {
                    self.editor?.applySettings(editorKeys)
                    self.kubernetesPage.madeYAMLEditor?.applySettings(editorKeys)
                    self.settingsPage.madeJSONEditor?.applySettings(editorKeys)
                }
            }
            .store(in: &cancellables)
    }

    /// The sidebar card's fill, for the E2E run.
    package var sidebarCardFill: NSColor? {
        (sidebarItem?.viewController.view as? CardColumn)?.groundColor
    }

    /// A terminal theme picked in Settings changes every colour around the
    /// terminal too (`ChromeTheme`). The views hold the theme object and
    /// redraw themselves; the layers are nobody's binding, so the window,
    /// the cards and the dividers are repainted here.
    /// The chrome's colours again (a tab's own theme came or went).
    package func refreshChrome() { applyTerminalColors() }

    private func applyTerminalColors() {
        let runtime = GhosttyRuntime.shared
        guard let theme else { return }
        let accent = ChromeAccent(rawValue: Settings.shared.string("appearance.accent")) ?? .overterm
        // The selected tab's own theme (its group's, a folder's) dresses the
        // window while it is the one in front.
        let own = store.selected.flatMap { themeName(for: $0) }.flatMap(ThemeCatalog.read)
        let background = own?.background.nsColor ?? runtime.backgroundColor
        let foreground = own?.foreground.nsColor ?? runtime.foregroundColor
        theme.apply(
            background: background, foreground: foreground, opacity: windowOpacity,
            accent: accent.color(isDark: background.brightnessComponent < 0.5), highContrast: IncreaseContrast.shared.high)
        window?.isOpaque = !theme.isTranslucent
        window?.backgroundColor = theme.isTranslucent ? .clear : theme.winNS
        installGround()
        ground?.color = theme.groundNS
        ground?.isHidden = !theme.isTranslucent
        // The title bar's own material, under the strip: opaque whatever
        // the window says. Hidden while the window is translucent.
        if let titlebar = window?.contentView?.superview?.subviews.first(where: { String(describing: Swift.type(of: $0)) == "NSTitlebarContainerView" }) {
            func effects(_ view: NSView) -> [NSVisualEffectView] {
                view.subviews.flatMap { ($0 as? NSVisualEffectView).map { [$0] } ?? effects($0) }
            }
            for effect in effects(titlebar) { effect.isHidden = theme.isTranslucent }
        }
        window?.groundChanged()
        // The blur is the config's (`background-blur`, written with the
        // opacity); libghostty puts it on the window, or takes it off.
        if let app = runtime.app, let window { ghostty_set_window_background_blur(app, Unmanaged.passUnretained(window).toOpaque()) }
        window?.appearance = NSAppearance(named: theme.isDark ? .darkAqua : .aqua)
        for item in split.splitViewItems {
            (item.viewController.view as? CardColumn)?.repaint()
        }
        for host in hosts.values {
            host.dividerColor = Self.paneDivider
            host.dimColor = Self.paneDim
        }
        // The editor is painted from the terminal's colours too, and has
        // its own vocabulary for them (EditorTheme).
        editor?.applyTerminalColors()
        kubernetesPage.madeYAMLEditor?.applyTerminalColors()
        settingsPage.madeJSONEditor?.applyTerminalColors()
    }

    /// The overrides file from both files; Ghostty reloads only when it changed.
    private func writeGhosttyOverrides() {
        if Settings.shared.writeGhosttyOverrides(keybindings: Keybindings.shared.ghosttyLines) { GhosttyRuntime.shared.reloadConfig() }
    }

    // MARK: Pages over the body (Settings)

    /// A page, opened if it isn't, over the body — in place of whichever
    /// page showed: they take turns.
    package func showOverlay(_ overlay: WorkspaceOverlay) {
        guard let view = pages.made(overlay) else { return }
        hideAgentOverview()
        if peek.isOpen { peek.close() }
        hideSpotlight(keepTerminalSearch: false)
        if let showing = store.showingOverlay, showing != overlay { pages.view(showing)?.isHidden = true }
        // A review's page and these take turns too.
        hideReviewPage(focus: false)
        store.showOverlay(overlay)
        view.isHidden = false
        window?.makeFirstResponder(view)
    }

    /// A line from the Settings page (About's Homebrew upgrade, SET-U12):
    /// typed into a new tab in the home folder and left there — no Return,
    /// the person's to press —, the page put away. A scenario's recorder
    /// takes it instead.
    package func typeFromSettings(_ line: String) {
        let request = ActivityTerminalRequest(directory: FileManager.default.homeDirectoryForCurrentUser.path, command: line, run: false)
        if let settingsTabRecorder { return settingsTabRecorder(request) }
        openTab(request)
    }

    /// Uncovers the selected terminal tab; the pages stay in the strip.
    package func hideOverlay(focus: Bool = true) {
        guard let showing = store.showingOverlay else { return }
        store.hideOverlay()
        pages.view(showing)?.isHidden = true
        if focus { focusSelectedTerminal() }
    }

    /// Its ✕, or ⌘W while it shows: asked first where the page asks
    /// (`WorkspacePage.mayClose`).
    package func closeOverlay(_ overlay: WorkspaceOverlay) {
        guard let ask = pages[overlay]?.mayClose else { return closeOverlayNow(overlay) }
        ask { [weak self] in self?.closeOverlayNow(overlay) }
    }

    private func closeOverlayNow(_ overlay: WorkspaceOverlay) {
        if store.showingOverlay == overlay { hideOverlay() }
        store.closeOverlay(overlay)
        pages[overlay]?.closed?()
    }

    /// The strip's "What's new in …" chip (SET-G2, onboarding 7.9), Help ▸
    /// What's New and its ⌘K row: Settings ▸ About at its changelog — every
    /// version's entry since the last run — and the chip put away for this
    /// version. The keyboard moves only now, on the press.
    package func showWhatsNew() {
        UpdateChecker.shared.dismissWhatsNew()
        openSettings(.about, focus: Changelog.whatsNewAnchor)
    }

    /// ⌘, (and the update chip): the Settings tab, opened if it isn't, shown.
    package func openSettings(_ section: SettingsSection? = nil, focus key: String? = nil) {
        guard let section else { return showOverlay(.settings) }
        // Edits in the JSON view: asked about over the page first (SET-U2).
        guard settingsPage.draftEdited else {
            settingsPage.show(section, focus: key)
            return showOverlay(.settings)
        }
        showOverlay(.settings)
        settingsPage.settleDraft(settings: .shared, keybindings: .shared) { [weak self] in self?.settingsPage.show(section, focus: key) }
    }

    /// What closing these tabs would end — running processes by name, agents
    /// first, since an agent's conversation is what you'd lose.
    /// What closing them stops, said: the busy panes, then the forwards —
    /// which a tab's close leaves running, on the page's Forwards only (a
    /// forward is the app's, not the tab's), and quitting stops.
    package static func closeWarning(for tabs: [Tab], forwards: [KubeForward] = KubeForwards.shared.forwards, quitting: Bool = false, grace: Int = 0) -> String {
        let busy = tabs.filter { $0.terminals.contains { $0.needsConfirmClose } }
        let running = runningForwards(of: tabs, in: forwards, quitting: quitting)
        var said: String
        if busy.isEmpty {
            said = tabs.count == 1 ? "Its shell is idle." : "Their shells are idle."
        } else {
            let names = busy.prefix(3).map { tab in tab.agent.map { "\($0.name) in “\(tab.title)”" } ?? "“\(tab.title)”" }
            let more = busy.count > 3 ? " and \(busy.count - 3) more" : ""
            said = "Still running: \(names.joined(separator: ", "))\(more). "
            said +=
                grace > 0
                ? CloseGrace.sheet(busy: busy.count, seconds: grace, key: KeyHints.key("tabs.reopenClosed"))
                : "Closing kills \(busy.count == 1 ? "it" : "them")."
        }
        guard !running.isEmpty else { return said }
        let named = running.prefix(2).map { "\($0.spec.hostPort) → \($0.spec.target)" }.joined(separator: ", ")
        let more = running.count > 2 ? " and \(running.count - 2) more" : ""
        let one = running.count == 1
        if quitting {
            said += " Quitting stops \(one ? "the port-forward" : "\(running.count) port-forwards") (\(named)\(more))."
        } else {
            said +=
                " \(one ? "Its port-forward" : "Their port-forwards") (\(named)\(more)) \(one ? "keeps" : "keep") running: Kubernetes ▸ Forwards shows and stops \(one ? "it" : "them")."
        }
        return said
    }

    private func removeTab(_ tab: Tab) {
        // Its last pane ended during the grace: over, an ordinary closed tab.
        if let entry = store.closing.first(where: { $0.tab === tab }) { return endClosing(entry) }
        // Taken before its panes close: their text goes with them.
        rememberClosed(tab)
        forgetBrowser(of: tab)
        AttentionNotifier.withdraw(tab: tab)
        focus.forget(tab.id)
        broadcast.forget(tab)
        endPanes(of: tab)
        removeHost(of: tab)
        store.remove(tab)
        keyMirror.refresh()
        updateGroupBars()
        updateAttentionBadge()
        peek.relayout()
        guard store.tabs.isEmpty else { return }
        // The editor's unsaved changes keep the window: a fresh tab takes the
        // last one's place instead of the window closing — window.close()
        // skips windowShouldClose, which is where they are asked about.
        // So do the Docker page's live container shells: the window's own
        // close asks about them.
        if unsavedEditorFile != nil || !dockerPage.terminals.live.isEmpty {
            newTab(from: nil)
        } else {
            window?.close()
        }
    }

    /// Everything in `tab` ended: its processes, its agents' tools and token.
    package func endPanes(of tab: Tab) {
        for pane in tab.terminals {
            MCPCallLog.shared.forget(pane: pane.processTag)
            MCPToolListings.shared.forget(pane: pane.processTag)
            AgentToolGate.shared.forget(pane: pane.processTag)
            AgentTaskMCP.forget(pane: pane.processTag)
            retireForLeftBehind(pane, of: tab)
            pane.close()
            pane.removeFromSuperview()
            paneBlocks.remove(pane)
        }
    }

    package func removeHost(of tab: Tab) {
        hosts[tab.id]?.removeFromSuperview()
        hosts[tab.id] = nil
    }

    /// Removes tabs at once, as their shells exiting would (E2E: the last
    /// tab's close path, without a sheet).
    package func closeTabsWithoutAsking(_ tabs: [Tab]) { tabs.forEach { removeTab($0) } }

    /// The editor's file, when it has unsaved changes.
    package var unsavedEditorFile: String? { unsavedNames(everyWindow: isLastWindow).first }

    package func closeTabs(of view: TerminalView, mode: ghostty_action_close_tab_mode_e) {
        guard let tab = tab(containing: view) else { return }
        switch mode {
        case GHOSTTY_ACTION_CLOSE_TAB_MODE_OTHER:
            let scope = closeScope(.others, of: tab)
            closeTabs(scope.drawn, hidden: scope.hidden)
        case GHOSTTY_ACTION_CLOSE_TAB_MODE_RIGHT:
            let scope = closeScope(.right, of: tab)
            closeTabs(scope.drawn, hidden: scope.hidden)
        default:
            if !tab.isPinned { closeTab(tab) }
        }
    }

    /// Ghostty's goto_tab: 1-based index, or previous/next/last.
    /// Counted over the tabs the strip draws (`TabStore.drawnTabs`): ⌘3
    /// is the third tab you see, never one a stashed or collapsed island
    /// or another island's focus hides.
    package func gotoTab(_ value: Int32) -> Bool {
        let drawn = store.drawnTabs.count
        // One drawn tab is somewhere to go when the selected one is hidden
        // (its island stashed, then the drawn one's collapsed).
        guard drawn > 1 || (drawn == 1 && !(store.selected.map(store.isDrawn) ?? false)) else { return false }
        switch value {
        case GHOSTTY_GOTO_TAB_PREVIOUS.rawValue: store.selectAdjacent(-1)
        case GHOSTTY_GOTO_TAB_NEXT.rawValue: store.selectAdjacent(1)
        case GHOSTTY_GOTO_TAB_LAST.rawValue: store.select(drawnIndex: drawn - 1)
        case 1...: store.select(drawnIndex: Int(value) - 1)
        default: return false
        }
        return true
    }

    package func moveTab(of view: TerminalView, by amount: Int) {
        guard let tab = tab(containing: view) else { return }
        store.move(tab, by: amount)
    }

    package func focusSelectedTerminal() {
        guard let terminal = store.selected?.terminal else { return }
        setZoomed(nil)
        window?.makeFirstResponder(terminal)
    }

    /// Only the selected tab renders. Apart from a tab switch this is what
    /// tab peek calls to put the others back to sleep when it closes.
    package func applyTabVisibility() {
        guard let selected = store.selected else { return }
        hosts[selected.id]?.setVisible(true)
        // Hiding the view that has the keyboard makes AppKit look for the
        // next key view across the whole window, every SwiftUI view in it:
        // ~20 ms a tab switch. The keyboard goes to the tab showing first.
        let others = store.tabs.filter { $0.id != selected.id }.compactMap { hosts[$0.id] }
        if let responder = window?.firstResponder as? NSView, others.contains(where: responder.isDescendant(of:)) {
            window?.makeFirstResponder(selected.terminal)
        }
        others.forEach { $0.setVisible(false) }
    }

    private func showSelectedTab() {
        guard let selected = store.selected else { return }
        // A tab chosen from the peek selects before the peek has flown out;
        // leaving the others visible until then keeps the animation.
        if !peek.isOpen && !peek.isSettling { applyTabVisibility() }
        // Not while a tab name is being edited: that field has the keyboard.
        // Nor while tab peek shows: selection is published a turn late, so a
        // peek opened right after a tab switch would lose the keyboard to
        // the terminal behind it and stop answering the arrows.
        if store.renamingID == nil && !peek.isOpen { window?.makeFirstResponder(selected.terminal) }
        window?.title = selected.title
        noteTabVisit()
        markSelectedSeen()
        // Tree, worktrees and diff show the tab's checkout: attached, else
        // where its agent works, else the shell's directory.
        bindSearchBar(to: selected.terminal)
        agentsSubscription = selected.$paneResumes
            .map { [agent = selected.agent] resumes in Set(resumes.values.map(\.agent) + (agent.map { [$0] } ?? [])) }
            .removeDuplicates()
            .sink { [weak self] agents in self?.diff.agents = agents }
        cwdSubscription = selected.$workingDirectory
            .combineLatest(selected.$agentDirectory, selected.$attachedCheckout)
            .map { [agent = selected.agent] cwd, agentDirectory, attached in
                Tab.checkoutSource(workingDirectory: cwd, agentDirectory: agentDirectory, attached: attached, agent: agent)
            }
            .removeDuplicates { $0?.root == $1?.root && $0?.reason == $1?.reason }
            .sink { [weak self] source in
                guard let self, let source else { return }
                self.tree.setRoot(source.root)
                self.worktrees.setAnchor(source.root)
                self.worktrees.showing = source
                self.diff.setRoot(source.root)
                self.diff.showing = source.reason
                // A commit belongs to the checkout it is in: moving to
                // another one puts the pane back to nothing.
                let moved = self.overgit.root?.standardizedFileURL != source.root.standardizedFileURL
                self.overgit.setRoot(source.root)
                self.apiWorkspace.setRoot(source.root)
                if moved { self.commitDetail.show(root: source.root, sha: nil) }
            }
    }

    // MARK: Menu actions

    @objc package func newTab(_ sender: Any?) { newTab(from: store.selected?.terminal) }
    @objc package func newClaudeTab(_ sender: Any?) { newAgentTab(.claude) }
    @objc package func newCodexTab(_ sender: Any?) { newAgentTab(.codex) }
    @objc package func newOpencodeTab(_ sender: Any?) { newAgentTab(.opencode) }
    @objc package func newPiTab(_ sender: Any?) { newAgentTab(.pi) }
    @objc package func newGeminiTab(_ sender: Any?) { newAgentTab(.gemini) }
    /// ⌘W: the focused pane of a split tab, else the tab.
    @objc package func closeSelectedTab(_ sender: Any?) {
        if let overlay = store.showingOverlay { return closeOverlay(overlay) }
        if let review = shownReview { return closeReview(review) }
        guard let tab = store.selected else { return }
        if tab.isSplit {
            closePane(tab.terminal, in: tab)
        } else if tab.isPinned {
            // Says why under the tab, with the way out, rather than a beep.
            showPinnedCloseNote(for: tab)
        } else {
            closeTab(tab)
        }
    }

    @objc package func splitRight(_ sender: Any?) { split(nil, .right) }
    @objc package func splitDown(_ sender: Any?) { split(nil, .down) }
    @objc package func selectNextPane(_ sender: Any?) { focusSplit(from: nil, .next) }
    @objc package func selectPreviousPane(_ sender: Any?) { focusSplit(from: nil, .previous) }
    @objc package func equalizePanes(_ sender: Any?) { equalizeSplits(nil) }
    @objc package func togglePaneZoom(_ sender: Any?) { toggleSplitZoom(nil) }

    /// Edit ▸ Copy Mode: over the pane with the keyboard, or away again.
    @objc package func toggleCopyMode(_ sender: Any?) {
        guard let tab = store.selected, !store.pageShowing else { return NSSound.beep() }
        let pane = tab.terminal
        if pane.copyMode != nil { return pane.leaveCopyMode() }
        pane.onCopyMode = { [weak self, weak pane] in
            guard let self, let pane else { return }
            self.tab(containing: pane)?.objectWillChange.send()
            // The strip over a selection goes with Ghostty's, or comes with this one's end.
            pane.onSelectionChanged?()
        }
        guard pane.enterCopyMode() else { return NSSound.beep() }
        window?.makeFirstResponder(pane)
    }

    /// Panes ▸ Lock Pane Input (TERM-N3): the pane with the keyboard.
    @objc package func togglePaneInputLock(_ sender: Any?) {
        guard let pane = store.selected?.terminal else { return }
        setInputLock(!pane.inputLocked, on: pane)
    }

    /// Locks `pane` against typing, or unlocks it (`PaneInputLock`): its
    /// header shows the lock, and says what a locked pane refused.
    package func setInputLock(_ locked: Bool, on pane: TerminalView) {
        guard let tab = tab(containing: pane), pane.inputLocked != locked else { return }
        pane.inputLocked = locked
        pane.onLockedInput =
            locked
            ? { [weak self, weak pane] attempt in
                guard let self, let pane else { return }
                self.blocks(of: pane).say(PaneInputLock.refusal(attempt), done: false)
            } : nil
        tab.objectWillChange.send()
        blocks(of: pane).say(locked ? "Input locked: nothing typed reaches this pane" : "Input unlocked", done: true)
    }

    @objc package func toggleDiff(_ sender: Any?) {
        guard let diffItem else { return }
        let show = diffItem.isCollapsed
        // The right-hand slot is one place: the browser steps aside for it
        // (RightSlot), and gets the slot back when the pane closes.
        if show { takeRightSlot(.pane) }
        setRightPaneShown(show, remember: true)
        if !show {
            focusSelectedTerminal()
            restoreRightSlot(after: .pane)
        }
    }

    /// Opens or closes the right-hand pane itself. `remember` is for a
    /// choice of yours, which the next launch keeps; giving the slot to the
    /// browser is not one.
    package func setRightPaneShown(_ show: Bool, remember: Bool) {
        guard let diffItem else { return }
        // First: closing, the content goes before the pane animates shut.
        diff.panelVisible = show
        Motion.shared.setCollapsed(diffItem, !show)
        if remember { AppEnvironment.defaults.set(show, forKey: Self.diffVisibleKey) }
        updateRightPaneVisibility()
    }

    /// The ± badge in the title bar: opens the changes pane on what the
    /// badge counts — the uncommitted changes, or the branch's once all is
    /// committed; a plain ± keeps the scope picked last — or closes it.
    /// View ▸ Changes (⌥⌘D) opens it on the scope picked last.
    package func toggleDiffFromBadge() {
        if diffItem?.isCollapsed == true {
            rightPane.mode = .changes
            if let scope = diff.badge?.scope { diff.choose(scope) }
        }
        toggleDiff(nil)
    }

    /// The right pane, on the checkout's pull request.
    /// A pull request picked in Overgit — the checkout's branch's, or
    /// another — in the right-hand pane rather than on GitHub.
    package func showPullRequest(number pr: PullRequestSummary) {
        if pr.branch == diff.branch {
            pullRequest.unpick()
        } else if let root = diff.root ?? worktrees.main?.path {
            pullRequest.show(number: pr.number, in: root)
        }
        showPullRequest(nil)
    }

    @objc package func showPullRequest(_ sender: Any?) {
        rightPane.mode = .pullRequest
        if diffItem?.isCollapsed == true { toggleDiff(nil) }
        updateRightPaneVisibility()
    }

    /// The right pane, on what the agents have spent (⌥⌘U, the gauge in
    /// the strip, View ▸ Usage) — or, pressed again while it shows that,
    /// closed, as the ± badge closes the changes: the gauge only opened it,
    /// and a second press did nothing.
    @objc package func showUsage(_ sender: Any?) {
        if diffItem?.isCollapsed == false, rightPane.mode == .usage { return toggleDiff(nil) }
        rightPane.mode = .usage
        if diffItem?.isCollapsed == true { toggleDiff(nil) }
        updateRightPaneVisibility()
    }

    /// The usage pane shown — never closed, as a second press of the gauge
    /// closes it: the menu bar item's Open Usage.
    package func showUsagePane() {
        guard diffItem?.isCollapsed != false || rightPane.mode != .usage else { return }
        showUsage(nil)
    }

    // MARK: Pull requests

    /// The PR pane follows the checkout's branch and loads only while shown;
    /// the worktree list's pull requests are asked for again every minute.
    private func watchPullRequests() {
        diff.$root.combineLatest(diff.$branch)
            .removeDuplicates { $0 == $1 }
            .sink { [weak self] root, branch in self?.pullRequest.show(root: root, branch: branch) }
            .store(in: &cancellables)
        rightPane.$mode
            .sink { [weak self] _ in DispatchQueue.main.async { self?.updateRightPaneVisibility() } }
            .store(in: &cancellables)
        // The gauge in the strip wants the agents' limits whether or not
        // the pane is open; the walk over their logs waits for the pane.
        usage.start()
        // The spend budgets: one watch for the app, reading only while one is set (ERA-N5).
        UsageBudgetWatch.shared.start()
        // A log's folder counts under its worktree (AGT-N3).
        worktrees.$worktrees
            .map { $0.map { $0.path.standardizedFileURL.path } }
            .removeDuplicates()
            .sink { [weak self] roots in self?.usage.worktreeRoots = roots }
            .store(in: &cancellables)
        installTaskRecords()
        installBranchNotes()
        pullRequestPoll = Timer.scheduledTimer(withTimeInterval: WorktreeModel.pullRequestMaxAge, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, NSApp.isActive || AppEnvironment.isIsolated else { return }
                Task { await self.worktrees.refreshPullRequests() }
            }
        }
    }

    /// Which of the right pane's three is actually on screen. Each model
    /// reads only while it is: the pull request asks `gh`, usage walks the
    /// agents' logs.
    package func updateRightPaneVisibility() {
        let shown = diffItem?.isCollapsed == false
        if shown, rightPane.mode == .changes { Start.shared.note(.changesShown) }
        pullRequest.visible = shown && rightPane.mode == .pullRequest
        usage.visible = shown && rightPane.mode == .usage
        commitDetail.visible = shown && rightPane.mode == .commit
        compare.visible = shown && rightPane.mode == .compare
        storageObject.visible = shown && rightPane.mode == .object
        dockerPanel.slotVisible = shown && rightPane.mode == .container
        redisSlot.visible = shown && rightPane.mode == .redis
        databaseSlot.visible = shown && rightPane.mode == .database
        kubernetesPanel.slotVisible = shown && rightPane.mode == .kubernetes
        // Finish Task reads again as it comes back into view.
        if shown, rightPane.mode == .finish { finishTaskModel.refresh() }
        if shown, rightPane.mode == .agents { agentComparison.refresh() }
        searchResults.visible = shown && rightPane.mode == .search
        // An expanded chart reads (its tab's reads) only while the slot shows it.
        kubernetesPage.expandedChartOnScreen =
            shown && rightPane.mode == .manifest && kubernetesManifest.shown == .chart && kubernetesManifest.chart != nil
            && kubernetesManifest.chart === kubernetesPage.expandedChart
    }

    @objc package func toggleFileTree(_ sender: Any?) {
        guard let sidebarItem else { return }
        let show = sidebarItem.isCollapsed
        Motion.shared.setCollapsed(sidebarItem, !show)
        AppEnvironment.defaults.set(show, forKey: Self.sidebarVisibleKey)
        updateSidebarPanelsVisibility()
        // Collapsing can strand keyboard focus in the hidden panel — it goes
        // to the editor while that fills the window, not to the terminal
        // (which would end the zoom).
        if !show { isEditorZoomed ? editor?.focus() : focusSelectedTerminal() }
    }

    /// Every panel told whether it is on screen: the column opened or shut,
    /// or the panel put away by its icon. Overgit reads git only while it
    /// is on screen; the API panel the disk.
    package func updateSidebarPanelsVisibility() {
        updateOvergitVisibility()
        updateAPIVisibility()
        updateNotesVisibility()
        updateDockerVisibility()
        updateKubernetesPanelVisibility()
        updateTerraformPanelVisibility()
        updateBrowserPanelVisibility()
        updateDatabaseVisibility()
    }

    @objc package func togglePinTab(_ sender: Any?) {
        guard let tab = store.selected else { return }
        store.setPinned(tab, !tab.isPinned)
    }
    /// Mute / Unmute Tab: the selected tab, by its menu item, ⌘K's row or a
    /// key bound to `tabs.mute`.
    @objc package func toggleMuteTab(_ sender: Any?) {
        guard let tab = store.selected else { return NSSound.beep() }
        setMuted(!tab.isMuted, on: tab)
    }

    /// Muted, what it was last told goes too, and the Dock counts again.
    package func setMuted(_ muted: Bool, on tab: Tab) {
        guard tab.isMuted != muted else { return }
        tab.isMuted = muted
        if muted { AttentionNotifier.withdraw(tab: tab) }
        updateAttentionBadge()
    }

    @objc package func markTabUnread(_ sender: Any?) {
        guard let tab = store.selected, !tab.activity.needsAttention else { return NSSound.beep() }
        markUnread(tab)
    }

    /// Its mark back, silently: no notification, no notice in the window.
    package func markUnread(_ tab: Tab) {
        tab.activity.markedUnread()
        updateAttentionBadge()
    }

    @objc package func selectNextTab(_ sender: Any?) { store.selectAdjacent(1) }
    @objc package func selectPreviousTab(_ sender: Any?) { store.selectAdjacent(-1) }

    // MARK: NSWindowDelegate

    /// Full screen keeps the toolbar — the strip is in it — and so the strip
    /// comes down with the title bar when the pointer reaches the top,
    /// rather than the traffic lights coming down over the tabs.
    package func window(_ window: NSWindow, willUseFullScreenPresentationOptions proposed: NSApplication.PresentationOptions = [])
        -> NSApplication.PresentationOptions
    {
        var options = proposed
        options.remove(.autoHideToolbar)
        options.insert(.fullScreen)
        if !options.contains(.hideMenuBar) { options.insert(.autoHideMenuBar) }
        return options
    }

    package func windowDidEnterFullScreen(_ notification: Notification) {
        sizeStrip()
        applyTerminalColors()
    }

    package func windowDidExitFullScreen(_ notification: Notification) {
        sizeStrip()
        applyTerminalColors()
    }

    // MARK: The strip, in the title bar

    package static let stripItem = NSToolbarItem.Identifier("overterm.strip")

    /// The tab strip is the toolbar's one item, as Safari's tabs are. Laid
    /// under the title bar instead, the title bar's own views lay over it,
    /// and macOS moved the window for a press there before the app heard of
    /// it: dragging a tab dragged the window, whatever the strip's views
    /// answered. In the toolbar it is the title bar — after the traffic
    /// lights, and in full screen it comes down with them.
    package func installToolbar(in window: NSWindow) {
        let toolbar = NSToolbar(identifier: "overterm.main")
        toolbar.delegate = self
        toolbar.allowsUserCustomization = false
        toolbar.displayMode = .iconOnly
        toolbar.showsBaselineSeparator = false
        window.toolbar = toolbar
        window.toolbarStyle = .unified
        sizeStrip()
    }

    /// The strip as wide as the bar leaves it — after the traffic lights,
    /// or from the edge in full screen — set as the window resizes and goes
    /// in and out of full screen. Never wider: an item the bar can't hold
    /// goes into the overflow menu, and the tabs vanished behind a ».
    package func sizeStrip() {
        let width = Self.stripWidth(for: window)
        stripWidth?.constant = width
        (tabBarView as? TitleBarStrip)?.barWidth = width
    }

    /// The bar gives an item its width less 95 pt beside the traffic
    /// lights (measured); a little under, to be sure.
    package static func stripWidth(for window: NSWindow?) -> CGFloat {
        guard let window else { return 600 }
        let used: CGFloat = window.styleMask.contains(.fullScreen) ? 24 : 100
        return max(200, window.frame.width - used)
    }

    package func toolbarDefaultItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] { [Self.stripItem] }
    package func toolbarAllowedItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] { [Self.stripItem] }

    package func toolbar(_ toolbar: NSToolbar, itemForItemIdentifier identifier: NSToolbarItem.Identifier, willBeInsertedIntoToolbar flag: Bool)
        -> NSToolbarItem?
    {
        guard identifier == Self.stripItem, let strip = tabBarView else { return nil }
        (strip as? TitleBarStrip)?.barWidth = Self.stripWidth(for: window)
        let item = NSToolbarItem(itemIdentifier: identifier)
        strip.translatesAutoresizingMaskIntoConstraints = false
        if stripWidth == nil {
            // Flexible — the bar won't place an item whose width is fixed —
            // between room for a tab and what the bar leaves (`sizeStrip`),
            // as wide as it can be. The cap keeps the tabs' own width (every
            // tab, wider than the bar) from pushing the strip into the
            // overflow menu.
            let most = strip.widthAnchor.constraint(lessThanOrEqualToConstant: Self.stripWidth(for: window))
            let fill = strip.widthAnchor.constraint(equalToConstant: 10_000)
            fill.priority = .defaultLow
            NSLayoutConstraint.activate([
                most, fill, strip.widthAnchor.constraint(greaterThanOrEqualToConstant: 200),
                strip.heightAnchor.constraint(equalToConstant: TabStripHostingView<AnyView>.height),
            ])
            stripWidth = most
        }
        item.view = strip
        item.label = ""
        // Unbordered: linked against macOS 26's SDK, the bar sets an
        // item's view on a Liquid Glass platter (`NSToolbarPlatterView`
        // around an `NSGlassEffectView`), 8 pt lower than the bar and as
        // wide as the strip — its rounded bottom showed as a grey band
        // under the tabs. The strip draws its own; nothing goes behind it.
        item.isBordered = false
        item.visibilityPriority = .high
        return item
    }

    /// Closing the window closes every tab: always confirmed.
    package func windowShouldClose(_ sender: NSWindow) -> Bool {
        let unsaved = unsavedNames(everyWindow: isLastWindow)
        if let name = unsaved.first {
            let alert = NSAlert()
            let others = unsaved.count - 1
            alert.messageText = others > 0 ? "“\(name)” and \(others) more have unsaved changes." : "“\(name)” has unsaved changes."
            alert.informativeText = KeyHints.help("Save it", command: "file.save") + " — or apply a cluster object's YAML — first, or close the window and lose them."
            alert.addButton(withTitle: "Cancel")
            alert.addButton(withTitle: "Close Anyway")
            alert.beginSheetModal(for: sender) { [weak self] response in
                guard response == .alertSecondButtonReturn, let self else { return }
                // This question was the window's close question; a terraform
                // write in a pane still asks its own (4.8) before anything closes.
                let guarded = self.terraformCloseGuard(tabs: self.store.liveTabs, path: .window) { [weak self] in
                    self?.closeConfirmed = true
                    sender.close()
                }
                if guarded { return }
                // Asked: the quit that follows the last window asks nothing again.
                self.closeConfirmed = true
                sender.close()
            }
            return false
        }
        guard !store.tabs.isEmpty else { return true }
        // A terraform write in a pane asks first, whatever the setting (4.8).
        let guarded = terraformCloseGuard(tabs: store.liveTabs, path: .window) { [weak self] in
            self?.closeConfirmed = true
            sender.close()
        }
        if guarded { return false }
        // The last window's close quits, which stops every forward.
        let last = !NSApp.windows.contains { $0 !== sender && $0.isVisible && $0.windowController is TerminalWindowController }
        // The Docker page's live container shells go with it, and ask too.
        let shells = DockerTerminals.closeSentence(dockerPage.terminals.live.count)
        if !Self.needsCloseConfirmation(store.liveTabs, quitting: last), shells == nil {
            closeConfirmed = true
            return true
        }
        let alert = NSAlert()
        alert.messageText = store.tabs.count == 1 ? "Close the window?" : "Close the window and its \(store.tabs.count) tabs?"
        // What goes on running is named: under "only when something is running" it may be why this asks (D-16);
        // a checkbox each, by tab (ACT-G1).
        let groups = Self.survivorsByTab(store.liveTabs)
        alert.informativeText = [
            Self.closeWarning(for: store.tabs, quitting: last), CloseGrace.ending(store.closing.map(\.tab.title)), shells ?? "", Self.survivorsSaid(groups),
        ]
        .filter { !$0.isEmpty }.joined(separator: "\n\n")
        // The last window's close quits: it can wait for the agents too.
        let waits = last ? QuitWhenDone.question(Self.quitFacts([self]), queued: Self.queuedPrompts()) : nil
        if let waits {
            alert.informativeText = waits + "\n\n" + alert.informativeText
            alert.addButton(withTitle: "Quit When Agents Finish")
        }
        alert.addButton(withTitle: "Close Window")
        alert.addButton(withTitle: "Cancel")
        alert.alertStyle = .warning
        let boxes = Self.survivorBoxes(groups)
        Self.tick(boxes?.1 ?? [], as: store.closing)
        alert.accessoryView = boxes?.0
        alert.beginSheetModal(for: sender) { [weak self] answer in
            var response = answer
            if waits != nil {
                if answer == .alertFirstButtonReturn {
                    (NSApp.delegate as? AppDelegate)?.quitWhenAgentsFinish(.quit, survivors: boxes?.1 ?? [])
                    return
                }
                response = answer == .alertSecondButtonReturn ? .alertFirstButtonReturn : .alertSecondButtonReturn
            }
            guard response == .alertFirstButtonReturn, let self else { return }
            self.closeWindow(sender, settling: boxes?.1 ?? [])
        }
        return false
    }

    /// The peek's cards are frames in the container; a resize moves them.
    package func windowDidResize(_ notification: Notification) {
        sizeStrip()
        peek.relayout()
    }

    package func windowDidChangeOcclusionState(_ notification: Notification) {
        for page in pages.all { page.occlusionChanged?() }
        updateEditorOnScreen()
        updateLightTick()
    }

    package func windowDidMiniaturize(_ notification: Notification) { updateLightTick() }

    package func windowDidDeminiaturize(_ notification: Notification) { updateLightTick() }

    /// Shown, its tabs are the light tick's (an isolated run's window too,
    /// which may never be told its occlusion changed).
    package override func showWindow(_ sender: Any?) {
        super.showWindow(sender)
        updateLightTick()
    }

    package func windowWillClose(_ notification: Notification) {
        DiskSpaceGuard.shared.window(self, visible: false)
        if let rightClickMonitor { NSEvent.removeMonitor(rightClickMonitor) }
        if let pageKeys { NSEvent.removeMonitor(pageKeys) }
        if let keySequenceKeys { NSEvent.removeMonitor(keySequenceKeys) }
        if let dragMonitor { NSEvent.removeMonitor(dragMonitor) }
        if let peekKeys { NSEvent.removeMonitor(peekKeys) }
        for observer in tipObservers { NotificationCenter.default.removeObserver(observer) }
        tipObservers = []
        // Its sheet goes with it: put away, or no other window could show it again.
        if welcomeSheet != nil {
            welcomeSheet = nil
            Start.shared.closeWelcome()
        }
        peek.close()
        AgentTurnAwake.shared.forget(ObjectIdentifier(self))
        // Another window stays: this one's tabs were closed with it. The
        // last one's come back on the next launch, as at quit.
        if WindowList.controllers.contains(where: { $0 !== self }) {
            leaveSession()
        } else {
            saveFinalSession()
        }
        endLightTick()
        agentScreenLoop?.cancel()
        BrowserBridge.shared.hookReceivers[ObjectIdentifier(self)] = nil
        usage.stop()
        pullRequestPoll?.invalidate()
        overviewPoll?.invalidate()
        inboxPoll?.invalidate()
        NotesModel.shared.setVisible(false, for: self)
        DatabaseModel.shared.setPanelVisible(false, for: self)
        for docs in NotesModel.openedDocs { docs.setVisible(false, for: self) }
        forgetKubernetesCheckouts()
        // The API client's mock servers are this window's: they stop with it.
        apiWorkspace.stopAllMocks()
        agentAPIWorkspaces.values.forEach { $0.stopAllMocks() }
        for page in pages.all { page.windowClosing?() }
        // Every tab's pages go with the window — the full size's are a tab's
        // now — after the session above has read them.
        browser?.show(nil, ports: [])
        for workspace in browserWorkspaces.values { workspace.closeAll() }
        // The Dock badge and the menu bar item count the windows still open.
        Self.attentionCountsChanged()
        graceTimer?.invalidate()
        // The closing tabs' grace ends with the window.
        settleClosingAnswers()
        for tab in store.liveTabs {
            for pane in tab.terminals {
                // What its panes leave is a closed pane's, as a tab's close says (6.9).
                retireForLeftBehind(pane, of: tab)
                pane.close()
            }
        }
    }
}

extension TerminalWindowController: NSMenuItemValidation {
    /// View ▸ Changes is ticked while the pane shows. Everything else it
    /// handles stays enabled, as without validation.
    package func validateMenuItem(_ menuItem: NSMenuItem) -> Bool {
        let layout: [Selector] = [#selector(swapPanes(_:)), #selector(rotatePanes(_:)), #selector(movePaneToNewTab(_:))]
        if let action = menuItem.action, layout.contains(action) { return canChangePaneLayout }
        if menuItem.action == #selector(reopenClosedTab(_:)) { return !closedTabs.isEmpty || !store.closing.isEmpty }
        if let notes = validateNotesMenuItem(menuItem) { return notes }
        if let develop = validateDevelopMenuItem(menuItem) { return develop }
        if menuItem.action == #selector(moveSelectedTabToNewWindow(_:)) { return store.selected.map { canMoveToNewWindow([$0]) } == true }
        if menuItem.action == #selector(moveSelectedGroupToNewWindow(_:)) {
            guard let tab = store.selected, let group = store.group(of: tab) else { return false }
            return canMoveToNewWindow(store.tabs(in: group))
        }
        if menuItem.action == #selector(toggleKeyMirror(_:)) {
            menuItem.state = keyMirror.isOn ? .on : .off
            return keyMirror.isOn || store.selected.map { $0.isSplit || store.group(of: $0) != nil } == true
        }
        if menuItem.action == #selector(toggleSuspendTab(_:)) {
            menuItem.state = store.selected?.isSuspended == true ? .on : .off
            return store.selected != nil
        }
        if menuItem.action == #selector(toggleMuteTab(_:)) {
            menuItem.state = store.selected?.isMuted == true ? .on : .off
            return store.selected != nil
        }
        if menuItem.action == #selector(goBackInTabs(_:)) { return store.pageShowing || canStepInTabs(-1) }
        if menuItem.action == #selector(goForwardInTabs(_:)) { return canStepInTabs(1) }
        if menuItem.action == #selector(markTabUnread(_:)) { return store.selected?.activity.needsAttention == false }
        if menuItem.action == #selector(toggleCopyMode(_:)) {
            menuItem.state = store.selected?.terminal.copyMode != nil ? .on : .off
            return store.selected != nil && !store.pageShowing
        }
        if menuItem.action == #selector(togglePaneInputLock(_:)) {
            menuItem.state = store.selected?.terminal.inputLocked == true ? .on : .off
            return store.selected != nil
        }
        let compose: [Selector] = [#selector(composeUp(_:)), #selector(composeDown(_:)), #selector(composeRestart(_:)), #selector(composeWatch(_:))]
        if let action = menuItem.action, compose.contains(action), !Settings.shared.dockerEnabled { return false }
        if let action = menuItem.action, Self.gitCommandSelectors.contains(action) {
            return action == #selector(gitCheckOutBranch(_:)) ? diff.root != nil : gitCommandsEnabled
        }
        if menuItem.action == #selector(toggleBrowser(_:)) {
            menuItem.state = browserItem?.isCollapsed == false ? .on : .off
            return Settings.shared.browserEnabled
        }
        if menuItem.action == #selector(focusBrowserAddress(_:)) { return Settings.shared.browserEnabled }
        if menuItem.action == #selector(showBrowserHistory(_:)) { return Settings.shared.browserEnabled }
        if menuItem.action == #selector(toggleBrowserPage(_:)) {
            menuItem.state = store.showingOverlay == .browser ? .on : .off
            return Settings.shared.browserEnabled
        }
        if menuItem.action == #selector(newPrivateBrowserPage(_:)) { return Settings.shared.browserEnabled }
        if menuItem.action == #selector(moveShownBrowserPage(_:)) {
            // The verb's own words, what it means for the tab's agents.
            guard let page = shownMovablePage, let move = browserMove(for: page) else {
                menuItem.title = "Lock Page"
                return false
            }
            menuItem.title = move.title
            return true
        }
        let inspector: [Selector] = [
            #selector(toggleWebInspector(_:)), #selector(showWebConsole(_:)), #selector(startElementSelection(_:)), #selector(showPageSource(_:)),
            #selector(toggleTimelineRecording(_:)),
        ]
        if let action = menuItem.action, inspector.contains(action) {
            if action == #selector(toggleWebInspector(_:)) { menuItem.state = activeBrowser?.isInspectorOpen == true ? .on : .off }
            if action == #selector(toggleTimelineRecording(_:)) {
                menuItem.title = activeBrowser?.isRecordingTimeline == true ? "Stop Timeline Recording" : "Start Timeline Recording"
            }
            return store.showingOverlay == .browser ? isBrowserPageOverlayShowing : isBrowserPageShowing
        }
        if menuItem.action == #selector(toggleDiff(_:)) {
            menuItem.state = diffItem?.isCollapsed == false ? .on : .off
        }
        if menuItem.action == #selector(togglePresentation(_:)) {
            menuItem.state = isPresenting ? .on : .off
        }
        if menuItem.action == #selector(showOvergit(_:)) {
            menuItem.state = sidebarPanelOnScreen && sidebarPanel.panel == .git ? .on : .off
        }
        if menuItem.action == #selector(showAPIClient(_:)) {
            menuItem.state = sidebarPanelOnScreen && sidebarPanel.panel == .api ? .on : .off
            return Settings.shared.apiEnabled
        }
        if menuItem.action == #selector(showDatabase(_:)) {
            menuItem.state = sidebarPanelOnScreen && sidebarPanel.panel == .database ? .on : .off
            return Settings.shared.databaseEnabled
        }
        if menuItem.action == #selector(goToDatabaseTable(_:)) { return Settings.shared.databaseEnabled && DatabaseModel.shared.hasConnections }
        let panels: [Selector: SidebarPanel] = [
            #selector(showFiles(_:)): .files, #selector(showSessions(_:)): .sessions, #selector(showSnippets(_:)): .snippets, #selector(showTabList(_:)): .tabs,
            #selector(showDockerPanel(_:)): .docker, #selector(showKubernetesPanel(_:)): .kubernetes,
        ]
        if let action = menuItem.action, let panel = panels[action] {
            menuItem.state = sidebarPanelOnScreen && sidebarPanel.panel == panel ? .on : .off
            return panel.isEnabled
        }
        if menuItem.action == #selector(toggleSimulator(_:)) {
            menuItem.state = browserItem?.isCollapsed == false && browserColumn?.mode == .simulator ? .on : .off
            return Settings.shared.simulatorEnabled
        }
        if menuItem.action == #selector(showNotes(_:)) {
            menuItem.state = sidebarPanelOnScreen && sidebarPanel.panel == .notes ? .on : .off
            return Settings.shared.notesEnabled
        }
        if menuItem.action == #selector(openDailyNote(_:)) || menuItem.action == #selector(newNote(_:))
            || menuItem.action == #selector(showNotesGraph(_:))
        {
            return Settings.shared.notesEnabled
        }
        if menuItem.action == #selector(exportKubernetesList(_:)) {
            return store.showingOverlay == .kubernetes && kubernetesPage.canExport
        }
        if menuItem.action == #selector(exportShownList(_:)) { return canExportShownList }
        if menuItem.action == #selector(saveAllEditorFiles(_:)) { return editor?.editedFiles.isEmpty == false }
        if menuItem.action == #selector(saveEditorFileAs(_:)) { return editor?.canSaveAs == true }
        if menuItem.action == #selector(toggleTabPeek(_:)) {
            menuItem.state = peek.isOpen ? .on : .off
            return store.tabs.count > 1 || peek.isOpen
        }
        return true
    }
}

extension TerminalWindowController: NSPopoverDelegate {
    package func popoverDidClose(_ notification: Notification) {
        infoModel?.stop()
        infoModel = nil
        infoPopover = nil
    }
}

/// The hidden tabs' survivor boxes follow their tabs' box: usable only
/// while it is ticked, unticked again when it isn't — a process is never
/// stopped for tabs that weren't closed.
@MainActor
final class SurvivorBoxesFollow: NSObject {
    static var key = 0
    private let boxes: [NSButton]

    init(boxes: [NSButton]) { self.boxes = boxes }

    func follow(on: Bool) {
        for box in boxes {
            box.isEnabled = on
            if !on { box.state = .off }
        }
    }

    @objc func toggled(_ sender: NSButton) { follow(on: sender.state == .on) }
}
