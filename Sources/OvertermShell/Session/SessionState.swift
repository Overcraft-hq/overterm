import Foundation

/// What a window's tabs looked like, enough to rebuild them on the next
/// launch. Terminal contents are not saved — each tab (each pane of a split
/// one) gets a fresh shell in its old directory, and an agent tab resumes
/// its agent's last conversation there.
package struct SessionState: Codable, Equatable {
    package struct TabState: Codable, Equatable {
        package var workingDirectory: String?
        package var customTitle: String?
        package var color: String?
        package var isPinned: Bool
        package var agent: Agent?
        /// An attached checkout's path (absent in older session files).
        package var attachedCheckout: String?
        /// A split tab's panes; absent for a tab with one terminal.
        package var panes: PaneLayout?
        /// Which of `panes`, in reading order, had the keyboard.
        package var focusedPane: Int?
        /// A one-pane tab's saved text (a file in Scrollback.directory).
        package var scrollback: String?
        /// The island it belonged to — an index into `groups` (absent in
        /// older session files, and for a tab in no group).
        package var group: Int?
        /// The page its browser showed (absent in older session files, and
        /// for a tab without one).
        package var browserURL: String? = nil
        /// Every page of its browser, and which showed (absent before the
        /// browser had tabs: `browserURL` was its one page).
        package var browserPages: [String]? = nil
        package var browserPage: Int? = nil
        /// Each of `browserPages`' marks — a name given, pinned, suspended —
        /// in their order; absent when none has one (and in older files).
        package var browserMarks: [BrowserPageMark]? = nil
        /// The Kubernetes context a one-pane tab was pinned to — Terminal
        /// in this context (absent in older session files, and for a tab
        /// not pinned). Names and file paths only; restored with a new file,
        /// looked up again in the kubeconfigs as they are then.
        package var kubeContext: KubeTerminalPin? = nil
        /// A split tab's panes' pins, in reading order (as `focusedPane`):
        /// a pane moved in from another tab keeps its own, or none. Absent
        /// when no pane is pinned.
        package var paneKubeContexts: [KubeTerminalPin?]? = nil
        /// Each pane's agent, in reading order (one for a one-pane tab),
        /// and Claude's conversation: every pane resumes its own. Absent
        /// in older session files — then the first pane resumes `agent`.
        package var paneAgents: [AgentResume?]? = nil
        /// The tab's text size when it isn't the configured one (⌘+/⌘−),
        /// for every pane (absent in older session files).
        package var fontSize: Float? = nil
        /// Which of `panes`, in reading order, was zoomed alone.
        package var zoomedPane: Int? = nil
        /// Each pane's scheduled prompts (`PromptQueue.Saved`), in reading
        /// order; absent when no pane has one.
        package var paneQueues: [PromptQueue.Saved?]? = nil
        /// Mute Tab (absent in older session files, and for a tab not muted).
        package var isMuted: Bool? = nil
        /// The names given to panes by hand (Rename Pane), in reading order;
        /// absent when none has one, and in older session files.
        package var paneNames: [String?]? = nil
        /// Which panes' tasks another agent proposed (`task_start`), in
        /// reading order: their agents propose none themselves. Absent when
        /// none's was, and in older session files.
        package var paneStartedByAgent: [Bool]? = nil

        package init(
            workingDirectory: String? = nil, customTitle: String? = nil, color: String? = nil, isPinned: Bool, agent: Agent? = nil, attachedCheckout: String? = nil, panes: PaneLayout? = nil,
            focusedPane: Int? = nil, scrollback: String? = nil, group: Int? = nil, browserURL: String? = nil, browserPages: [String]? = nil, browserPage: Int? = nil,
            kubeContext: KubeTerminalPin? = nil, paneKubeContexts: [KubeTerminalPin?]? = nil, paneAgents: [AgentResume?]? = nil,
            fontSize: Float? = nil, zoomedPane: Int? = nil, paneQueues: [PromptQueue.Saved?]? = nil,
            browserMarks: [BrowserPageMark]? = nil, paneNames: [String?]? = nil, isMuted: Bool? = nil,
            paneStartedByAgent: [Bool]? = nil
        ) {
            self.workingDirectory = workingDirectory
            self.customTitle = customTitle
            self.color = color
            self.isPinned = isPinned
            self.agent = agent
            self.attachedCheckout = attachedCheckout
            self.panes = panes
            self.focusedPane = focusedPane
            self.scrollback = scrollback
            self.group = group
            self.browserURL = browserURL
            self.browserPages = browserPages
            self.browserPage = browserPage
            self.kubeContext = kubeContext
            self.paneKubeContexts = paneKubeContexts
            self.paneAgents = paneAgents
            self.fontSize = fontSize
            self.zoomedPane = zoomedPane
            self.paneQueues = paneQueues
            self.browserMarks = browserMarks
            self.isMuted = isMuted
            self.paneNames = paneNames
            self.paneStartedByAgent = paneStartedByAgent
        }

        /// Pane `index`'s (reading order) given name, if any.
        package func name(ofPane index: Int) -> String? {
            guard let paneNames, paneNames.indices.contains(index) else { return nil }
            return paneNames[index]
        }

        /// Whether pane `index`'s (reading order) task was another agent's proposal.
        package func startedByAgent(ofPane index: Int) -> Bool {
            guard let paneStartedByAgent, paneStartedByAgent.indices.contains(index) else { return false }
            return paneStartedByAgent[index]
        }

        /// Pane `index`'s (reading order) scheduled prompts, if any.
        package func queue(ofPane index: Int) -> PromptQueue.Saved? {
            guard let queues = paneQueues, queues.indices.contains(index) else { return nil }
            return queues[index]
        }

        /// Each pane's folder, in reading order.
        package var paneFolders: [String?] { panes?.folders ?? [workingDirectory] }

        /// What pane `index` (reading order) resumes. A file from before
        /// panes had their own: the tab's agent, in the first pane alone,
        /// its folder's last conversation.
        package func resume(ofPane index: Int) -> AgentResume? {
            guard let agents = paneAgents else { return index == 0 ? agent.map { AgentResume(agent: $0) } : nil }
            return agents.indices.contains(index) ? agents[index] : nil
        }

        /// The pin pane `index` (reading order) had. A file from before
        /// panes had their own: the tab's, for every pane.
        package func kubeContext(ofPane index: Int) -> KubeTerminalPin? {
            guard let pins = paneKubeContexts else { return kubeContext }
            return pins.indices.contains(index) ? pins[index] : nil
        }

        /// Whether any pane comes back pinned.
        package var hasKubeContext: Bool { kubeContext != nil || paneKubeContexts?.contains { $0 != nil } == true }
    }

    /// An island, enough to put it back (Groups/TabGroup).
    package struct GroupState: Codable, Equatable {
        package var name: String
        package var color: String
        package var isCollapsed: Bool
        package var isStashed: Bool
        /// New tabs opened under this folder join the group, ticked in the
        /// group popover.
        ///
        /// Not `folder`, which is what sessions written before the binding
        /// was a decision called it: back then every new island bound its
        /// checkout by itself, so reading that key would hand every one of
        /// them a binding nobody ticked — the bug this rule exists to fix.
        /// Under a name those files don't have, they come back unbound.
        package var boundFolder: String?
        /// Off: the group's tabs are not reopened on the next launch.
        package var restoresOnLaunch: Bool
        /// Whether tabs opened from the group join it — absent while the
        /// question has never come up (NewTabGroup).
        package var takesNewTabs: Bool?
        /// The group's terminal theme, if it has one.
        package var theme: String?
    }

    /// A split tab's layout: each pane's directory, each split's shape.
    /// Sendable spelled out: Swift 6.4 doesn't infer it for an enum that
    /// holds itself, and without it neither TabState nor SessionState is
    /// Sendable — `empty` then fails to build.
    package indirect enum PaneLayout: Codable, Equatable, Sendable {
        /// `scrollback`: the pane's saved text, a file in Scrollback.directory.
        case pane(directory: String?, scrollback: String? = nil)
        case split(axis: String, ratio: Double, first: PaneLayout, second: PaneLayout)

        package init<Leaf>(_ tree: SplitTree<Leaf>, directory: (Leaf) -> String?, scrollback: (Leaf) -> String? = { _ in nil }) {
            switch tree {
            case .leaf(let leaf):
                self = .pane(directory: directory(leaf), scrollback: scrollback(leaf))
            case .split(let axis, let ratio, let first, let second):
                self = .split(
                    axis: axis.rawValue, ratio: ratio, first: PaneLayout(first, directory: directory, scrollback: scrollback),
                    second: PaneLayout(second, directory: directory, scrollback: scrollback))
            }
        }

        /// Every saved text it refers to.
        package var scrollbackFiles: [String] {
            switch self {
            case .pane(_, let scrollback): scrollback.map { [$0] } ?? []
            case .split(_, _, let first, let second): first.scrollbackFiles + second.scrollbackFiles
            }
        }

        /// Each pane's directory, in reading order.
        package var folders: [String?] {
            switch self {
            case .pane(let directory, _): [directory]
            case .split(_, _, let first, let second): first.folders + second.folders
            }
        }

        /// The tree again, `make` building each pane from its directory and
        /// saved text (in reading order). An unknown axis falls back to side
        /// by side.
        package func tree<Leaf>(_ make: (_ directory: String?, _ scrollback: String?) -> Leaf) -> SplitTree<Leaf> {
            switch self {
            case .pane(let directory, let scrollback):
                return .leaf(make(directory, scrollback))
            case .split(let axis, let ratio, let first, let second):
                return .split(
                    axis: SplitTree<Leaf>.Axis(rawValue: axis) ?? .horizontal, ratio: min(max(ratio, 0.05), 0.95),
                    first: first.tree(make), second: second.tree(make))
            }
        }
    }

    package var tabs: [TabState]
    package var selectedIndex: Int?
    /// The islands, in strip order; a tab points at one by index. Absent
    /// in session files written before groups existed.
    package var groups: [GroupState]?
    /// Set when the panes' saved text is the autosave's copy, not the
    /// save at quit: no copy is older than this. A session read back with
    /// it was not ended by a quit (a crash, the machine going down), and
    /// each pane's line under its text says when (`Scrollback.crashNote`).
    package var scrollbackSavedAt: Date? = nil
    /// The editor's open files, which showed, caret and scroll (EDIT-G2):
    /// paths only, never a buffer's text. Absent in older session files,
    /// and when no file was open; an older version ignores it.
    package var editor: EditorSession? = nil
    /// The windows after the first (TERM-G3), each a session of its own
    /// without windows of its own. The first window stays at the top level,
    /// as every session file before it was: an older Overterm reads that
    /// window and ignores this key — so going back loses the other
    /// windows' tabs, never the file. Absent with one window.
    package var otherWindows: [SessionState]? = nil
    /// The window's Browser Page (browser Stage 3): its pages' addresses —
    /// never a Private Page's — and whether it was in the strip. Absent in
    /// older session files and for a window that never opened it; an older
    /// version ignores it.
    package var browserPage: BrowserPageSession? = nil
    /// The window's pages kept across tabs (BROW-N8): their addresses —
    /// never a Private Page's —, which of them showed, and in `open`
    /// whether one of them was the page showing in the column. Absent in
    /// older session files and when none is kept; an older version ignores
    /// it (the pages are then lost, never put in a tab).
    package var keptBrowserPages: BrowserPageSession? = nil

    package init(
        tabs: [TabState], selectedIndex: Int? = nil, groups: [GroupState]? = nil, scrollbackSavedAt: Date? = nil, editor: EditorSession? = nil,
        otherWindows: [SessionState]? = nil, browserPage: BrowserPageSession? = nil, keptBrowserPages: BrowserPageSession? = nil
    ) {
        self.browserPage = browserPage
        self.keptBrowserPages = keptBrowserPages
        self.tabs = tabs
        self.selectedIndex = selectedIndex
        self.groups = groups
        self.scrollbackSavedAt = scrollbackSavedAt
        self.editor = editor
        self.otherWindows = otherWindows
    }

    /// Every window's session, the first first; a window's own windows
    /// (a file that nests them) are not read.
    package var windows: [SessionState] {
        var first = self
        first.otherWindows = nil
        return [first]
            + (otherWindows ?? []).map { window in
                var window = window
                window.otherWindows = nil
                return window
            }
    }

    /// The windows as one file: the first at the top level, the rest in
    /// `otherWindows`. None is an empty session.
    package static func combining(_ windows: [SessionState]) -> SessionState {
        guard var first = windows.first else { return .empty }
        first.otherWindows = nil
        let rest = windows.dropFirst().map { window in
            var window = window
            window.otherWindows = nil
            return window
        }
        first.otherWindows = rest.isEmpty ? nil : Array(rest)
        return first
    }

    /// Whether restoring it brings back any tab: one in no island, or in
    /// an island that comes back on launch. A window with none isn't opened.
    package var restoresAnyTab: Bool { tabs.contains(where: restores) }

    /// What each pane's agent goes on with, by window, tab and pane (reading
    /// order): counted over every window's panes that come back
    /// (`AgentRestore`), so no two of them go on with one conversation.
    /// `folder`: where a saved path's pane starts.
    package static func agentBeginnings(of windows: [SessionState], folder: (String?) -> String) -> [[[AgentBeginning?]]] {
        var kept: [AgentRestore.Kept] = []
        // Each pane's place in `kept`; nil for one with no agent to resume.
        let places: [[[Int?]]] = windows.map { window in
            window.tabs.map { tab in
                tab.paneFolders.enumerated().map { index, path in
                    guard window.restores(tab), let resume = tab.resume(ofPane: index) else { return nil }
                    let contained = resume.isolation == .container
                    kept.append(.init(agent: resume.agent, folder: (contained ? "container " : "") + folder(path), session: contained ? nil : resume.session))
                    return kept.count - 1
                }
            }
        }
        let beginnings = AgentRestore.beginnings(kept)
        return places.map { $0.map { $0.map { place in place.map { beginnings[$0] } } } }
    }

    /// Whether `tab` comes back: in no island, or in one that comes back on launch.
    package func restores(_ tab: TabState) -> Bool {
        guard let index = tab.group, let groups, groups.indices.contains(index) else { return true }
        return groups[index].restoresOnLaunch
    }

    /// Every saved text any window points at.
    package var scrollbackFiles: Set<String> {
        var files: Set<String> = []
        for window in windows {
            for tab in window.tabs {
                if let file = tab.scrollback { files.insert(file) }
                files.formUnion(tab.panes?.scrollbackFiles ?? [])
            }
        }
        return files
    }

    package static let empty = SessionState(tabs: [], selectedIndex: nil)

    package static var defaultURL: URL {
        AppEnvironment.supportDirectory.appendingPathComponent("session.json")
    }

    /// Nil when there is no file or it can't be read — a bad session file
    /// means a fresh start, never a failed launch. The bad file is set aside
    /// (UnreadableFile), not written over by the next save.
    package static func load(from url: URL = defaultURL) -> SessionState? {
        guard let data = try? Data(contentsOf: url) else { return nil }
        guard let state = try? JSONDecoder().decode(SessionState.self, from: data) else {
            UnreadableFile.setAside(url)
            return nil
        }
        return state
    }

    package func save(to url: URL = defaultURL) throws {
        try Self.write(try encoded(), to: url)
    }

    package func encoded() throws -> Data {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        return try encoder.encode(self)
    }

    package static func write(_ data: Data, to url: URL) throws {
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try data.write(to: url, options: .atomic)
    }
}
