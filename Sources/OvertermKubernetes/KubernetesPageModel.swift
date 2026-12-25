import AppKit
import Combine
import Foundation

/// What the Kubernetes page asks the window to do.
package struct KubernetesActions {
    /// A command typed into a new terminal tab (`aws sso login`): never a
    /// kubectl that changes a cluster.
    package var run: (String) -> Void
    /// Settings ▸ Kubernetes, at a setting's row when one is meant.
    package var settings: (_ focus: String?) -> Void
    package var copy: (String) -> Void
    /// One Secret value, Copy pressed for it: marked concealed, so
    /// clipboard managers that honour the marker keep no history of it.
    package var copySecret: (String) -> Void
    /// A file the user asked for (the list as CSV): a save panel, its name
    /// suggested — in a scenario, the run's own folder.
    package var save: (_ name: String, _ text: String) -> Void = { _, _ in }
    /// Lines of a log, scrubbed, to an agent (⌘L): the Ask Agent sheet,
    /// with what they come from.
    package var askAgent: (_ text: String, _ about: AskAgentModel.Part) -> Void = { _, _ in }
    /// Terminal in this context: a tab whose plain `kubectl` goes to the
    /// context, in the namespace (nil: the context's own). On production
    /// asked first, naming it.
    package var openTerminal: (_ context: KubeContext, _ namespace: String?) -> Void = { _, _ in }
    /// A pod's command — a shell, attach, a log followed (`KubeCommands`) —
    /// typed into a new tab pinned to the context, in the namespace.
    package var runInTab: (_ command: String, _ context: KubeContext, _ namespace: String) -> Void = { _, _, _ in }
    /// The same for a pod's own command, with the pod's plain env values:
    /// what ⌘L in that tab scrubs, as the page's Logs tab does. Nil:
    /// `runInTab`.
    package var runPodInTab: ((_ command: String, _ context: KubeContext, _ namespace: String, _ env: [(key: String, value: String)]) -> Void)?
    /// Asked first, with this button and Cancel (a shell on production).
    package var confirm: (_ title: String, _ detail: String, _ button: String, _ then: @escaping () -> Void) -> Void = { _, _, _, _ in }
    /// A line of text asked for, with OK and Cancel (a path in a container):
    /// `then` gets it trimmed, only when OK was pressed with something in it.
    package var askText: (_ title: String, _ detail: String, _ initial: String, _ then: @escaping (String) -> Void) -> Void = { _, _, _, _ in }
    /// Where on this Mac a file goes: a save panel, the name suggested.
    package var pickSave: (_ name: String, _ then: @escaping (URL) -> Void) -> Void = { _, _ in }
    /// A file or folder on this Mac: an open panel, one item.
    package var pickOpen: (_ message: String, _ then: @escaping (URL) -> Void) -> Void = { _, _ in }
    /// One of these chosen, or Cancel: the index of the one chosen (a container).
    package var choose: (_ title: String, _ detail: String, _ buttons: [String], _ then: @escaping (Int) -> Void) -> Void = { _, _, _, _ in }
    /// A forward's URL: the browser column (the page steps aside), or the
    /// default browser, as links open.
    package var openURL: (URL) -> Void = { _ in }
    /// The tab under the page: a forward started now is its pill's.
    package var currentTab: () -> UUID? = { nil }
    /// Where an Ingress is reached: the default browser — it is the
    /// cluster's front door, not a page of this Mac's.
    package var openExternal: (URL) -> Void = { _ in }
    /// A database pod's connection through its forward, in the Database
    /// client's form, filled in: nothing is saved or connected until the
    /// user does (a password given goes to the keychain only then).
    package var openDatabase: (DockerDatabaseGuess.Guess) -> Void = { _ in }
    /// Run Locally (3.12): the Docker page's Run window, filled in from a
    /// pod's container — its Secret-backed values asked in the tab, not here.
    package var runLocally: (DockerRunSpec) -> Void = { _ in }
    /// Scan (3.12): the image on the Docker page's Vulnerabilities tab,
    /// scanned there; what runs it, for the question when it isn't pulled.
    package var scanImage: (_ image: KubeRunLocally.Image, _ origin: String) -> Void = { _, _ in }
    /// A forward's OpenAPI document, imported into the API client on a press.
    package var importAPI: (APIDiscovery.Source) -> Void = { _ in }
    /// Ask Why: a failing pod's or a stuck rollout's brief, scrubbed, in
    /// the Ask Agent sheet — the whole brief shown before it is sent.
    package var askWhy: (KubeAgentBrief) -> Void = { _ in }
    /// Save Snapshot… (K8S-N8): the brief scrubbed, shown whole; written
    /// as a new note in the vault, or copied, only on the person's press.
    package var saveSnapshot: (KubeBriefSnapshot) -> Void = { _ in }
    /// A log line's trace (K8S-N7): the Tempo connection's console, its waterfall.
    package var openTrace: (_ tempo: DatabaseConnection, _ id: String) -> Void = { _, _ in }
    /// The selected tab's checkout's binding: the one Ask Why's brief
    /// speaks for when it is bound to the namespace (several checkouts
    /// often are).
    package var selectedBinding: () -> KubeBinding? = { nil }
    /// A write asked first (rule 3), in the window: the context and
    /// namespace, the object, the kubectl it equals, a field for the name
    /// where rule 4 asks one, the image where a debug container or a node
    /// shell runs one; `then` gets what was typed, only when the button was
    /// pressed — the page checks it.
    package var confirmWrite: (_ confirmation: KubeWriteConfirmation, _ then: @escaping (KubeWriteAnswer) -> Void) -> Void = { _, _ in }
    /// A template's copy in the editor: the page steps aside.
    package var openEditor: (URL) -> Void = { _ in }
    /// An object's YAML — its one buffer, the YAML tab's — in the window's
    /// editor (`y`): the page steps aside.
    package var openResource: (KubeResourceBuffer) -> Void = { _ in }
    /// A change of a workload's timeline, its diff masked, in the changes
    /// pane: the page steps aside.
    package var showChange: (KubeChangeDiff) -> Void = { _ in }
    /// The Snippets store's snippets: those naming `${context}`, `${pod}`…
    /// are offered in the verb menu (`KubeSnippet`).
    package var snippets: () -> [Snippet] = { [] }
    /// A snippet's own `{{…}}` asked for, as Snippets asks: `then` gets the
    /// filled line, only when the user goes on.
    package var fillSnippet: (_ snippet: Snippet, _ then: @escaping (String) -> Void) -> Void = { snippet, then in then(snippet.command) }
    /// A Metrics tab's chart alone in the window's right slot (M9): the
    /// page steps aside.
    package var expandChart: (KubeExpandedChart) -> Void = { _ in }
    /// The checkouts open in the window's tabs: where an Argo CD history
    /// entry's diff is read, when one has the Application's repository.
    package var checkouts: () -> [URL] = { [] }
    /// A review tab for a range of a checkout (an Argo CD history entry's diff).
    package var openReview: (ReviewSource, URL) -> Void = { _, _ in }

    package init(
        run: @escaping (String) -> Void, settings: @escaping (_ focus: String?) -> Void, copy: @escaping (String) -> Void, copySecret: @escaping (String) -> Void,
        save: @escaping (_ name: String, _ text: String) -> Void = { _, _ in }, askAgent: @escaping (_ text: String, _ about: AskAgentModel.Part) -> Void = { _, _ in },
        openTerminal: @escaping (_ context: KubeContext, _ namespace: String?) -> Void = { _, _ in },
        runInTab: @escaping (_ command: String, _ context: KubeContext, _ namespace: String) -> Void = { _, _, _ in },
        runPodInTab: ((_ command: String, _ context: KubeContext, _ namespace: String, _ env: [(key: String, value: String)]) -> Void)? = nil,
        confirm: @escaping (_ title: String, _ detail: String, _ button: String, _ then: @escaping () -> Void) -> Void = { _, _, _, _ in },
        askText: @escaping (_ title: String, _ detail: String, _ initial: String, _ then: @escaping (String) -> Void) -> Void = { _, _, _, _ in },
        pickSave: @escaping (_ name: String, _ then: @escaping (URL) -> Void) -> Void = { _, _ in }, pickOpen: @escaping (_ message: String, _ then: @escaping (URL) -> Void) -> Void = { _, _ in },
        choose: @escaping (_ title: String, _ detail: String, _ buttons: [String], _ then: @escaping (Int) -> Void) -> Void = { _, _, _, _ in }, openURL: @escaping (URL) -> Void = { _ in },
        currentTab: @escaping () -> UUID? = { nil }, openExternal: @escaping (URL) -> Void = { _ in }, openDatabase: @escaping (DockerDatabaseGuess.Guess) -> Void = { _ in },
        runLocally: @escaping (DockerRunSpec) -> Void = { _ in }, scanImage: @escaping (_ image: KubeRunLocally.Image, _ origin: String) -> Void = { _, _ in },
        importAPI: @escaping (APIDiscovery.Source) -> Void = { _ in }, askWhy: @escaping (KubeAgentBrief) -> Void = { _ in }, selectedBinding: @escaping () -> KubeBinding? = { nil },
        confirmWrite: @escaping (_ confirmation: KubeWriteConfirmation, _ then: @escaping (KubeWriteAnswer) -> Void) -> Void = { _, _ in }, openEditor: @escaping (URL) -> Void = { _ in },
        openResource: @escaping (KubeResourceBuffer) -> Void = { _ in }, showChange: @escaping (KubeChangeDiff) -> Void = { _ in }, snippets: @escaping () -> [Snippet] = { [] },
        fillSnippet: @escaping (_ snippet: Snippet, _ then: @escaping (String) -> Void) -> Void = { snippet, then in then(snippet.command) },
        expandChart: @escaping (KubeExpandedChart) -> Void = { _ in }, checkouts: @escaping () -> [URL] = { [] }, openReview: @escaping (ReviewSource, URL) -> Void = { _, _ in }
    ) {
        self.run = run
        self.settings = settings
        self.copy = copy
        self.copySecret = copySecret
        self.save = save
        self.askAgent = askAgent
        self.openTerminal = openTerminal
        self.runInTab = runInTab
        self.runPodInTab = runPodInTab
        self.confirm = confirm
        self.askText = askText
        self.pickSave = pickSave
        self.pickOpen = pickOpen
        self.choose = choose
        self.openURL = openURL
        self.currentTab = currentTab
        self.openExternal = openExternal
        self.openDatabase = openDatabase
        self.runLocally = runLocally
        self.scanImage = scanImage
        self.importAPI = importAPI
        self.askWhy = askWhy
        self.selectedBinding = selectedBinding
        self.confirmWrite = confirmWrite
        self.openEditor = openEditor
        self.openResource = openResource
        self.showChange = showChange
        self.snippets = snippets
        self.fillSnippet = fillSnippet
        self.expandChart = expandChart
        self.checkouts = checkouts
        self.openReview = openReview
    }
}

/// The Kubernetes lists' keys (`ResourceKey`), only while the list has the
/// keyboard. More join with their stages (docs/design/kubernetes/analysis.md,
/// Section 7); the writes (`r`, `+`, `-`, `=`, ⌫) each go through the
/// guard path — the access review, the confirmation, a typed name where
/// rule 4 says. Pure.
package enum KubernetesKey: String, ResourceKey {
    case overview, workloads, network, config, storage, cluster, custom, helm, gitops, forwards
    case open, quickLook, back, forward, close, previousTab, nextTab, logs, yaml, events, history, tree, metrics, earlierRange, laterRange, followInTab, shell,
        attach, portForward, quickForward, openForward, database, compare, askWhy
    case restart, scaleUp, scaleDown, scaleTo, pause, trigger, cordon, drain, newNamespace, debug, delete, edit
    case command, namespace, context, wide, allNamespaces, copyKubectl, groupBy, filter, help

    package var section: KubeSection? { KubeSection(rawValue: rawValue) }

    package var key: String {
        if let section { return section.key }
        switch self {
        case .open: return "↩"
        case .quickLook: return "Space"
        case .back: return "["
        case .forward: return "]"
        case .close: return "Esc"
        case .previousTab: return "{"
        case .nextTab: return "}"
        case .logs: return "l"
        case .yaml: return "i"
        case .events: return "v"
        case .history: return "h"
        case .tree: return "x"
        case .metrics: return "m"
        case .earlierRange: return ","
        case .laterRange: return "."
        case .followInTab: return "t"
        case .shell: return "e"
        case .attach: return "A"
        case .portForward: return "f"
        case .quickForward: return "F"
        case .compare: return "C"
        case .openForward: return "o"
        case .database: return "d"
        case .askWhy: return "a"
        case .restart: return "r"
        case .scaleUp: return "+"
        case .scaleDown: return "-"
        case .scaleTo: return "="
        case .pause: return "p"
        case .trigger: return "s"
        case .cordon: return "u"
        case .drain: return "D"
        case .newNamespace: return "N"
        case .debug: return "E"
        case .delete: return "⌫"
        case .edit: return "y"
        case .command: return ":"
        case .namespace: return "n"
        case .context: return "c"
        case .wide: return "w"
        case .allNamespaces: return "0"
        case .copyKubectl: return "k"
        case .groupBy: return "G"
        case .filter: return "/"
        default: return "?"
        }
    }

    package var title: String {
        if let section { return section.title }
        switch self {
        case .open: return "The detail: overview, YAML, events — a pod's logs (a click opens it too)"
        case .quickLook:
            return "Quick look: a card over the list — the row, why it fails, a pod's last log lines, the newest events; ↑ ↓ follow the selection, any other key closes it"
        case .previousTab: return "The detail's tab before the one showing"
        case .nextTab: return "The detail's tab after the one showing"
        case .yaml: return "YAML: the object's, followed while it shows (y edits it)"
        case .events: return "Events: what the cluster said of the object, warnings first"
        case .logs: return "Logs: the pod's, followed — its containers, previous, since; a workload's, its pods' merged"
        case .history:
            return
                "History: a Deployment's, Argo Rollout's, StatefulSet's or DaemonSet's changes, newest first — revisions, restarts, Helm, scaling, warnings; each opens its diff. A ConfigMap's or most other objects': who last wrote which fields, and when. A namespace's: all of its changes as one feed, each row opening its object. A CronJob's Runs: its Jobs, when they ran, how long, how they ended, the next run; Tab into them, ↩ a run's logs"
        case .tree:
            return
                "Dependency tree: what it owns down to containers, what it uses (ConfigMaps, Secrets by name, PVCs), the Services and routes to it — a missing one red; Argo CD's and Flux's, what they manage"
        case .metrics:
            return
                "Metrics: a pod's CPU and memory by container against its requests and limits, restarts and OOMKills marked; a workload's by pod and revision with its replicas; an HPA's replicas and metrics; a node's against its pods' requests and allocatable; a namespace's by workload — sampled while shown"
        case .earlierRange: return "The charts' range: the one before (Live, 6h…)"
        case .laterRange: return "The charts' range: the one after"
        case .followInTab: return "Follow the pod's log in a tab (kubectl logs -f), pinned to the context"
        case .shell: return "Shell in a tab (kubectl exec -it) — after kubectl auth can-i; asked first on production"
        case .attach: return "Attach in a tab (kubectl attach -it) — after kubectl auth can-i; asked first on production"
        case .portForward: return "Port-forward a pod, a Service or a Deployment — kubectl port-forward, started again on its next pod"
        case .quickForward: return "Quick Forward: the first port, a free local port, no sheet — opened in the browser column"
        case .compare: return "Compare with… the same object in another context or namespace — masked, in the changes pane"
        case .openForward:
            return "Open a forward in the browser column — the selected object's, or the one picked in Forwards; an Ingress in your browser"
        case .database:
            return "Database client: a database pod (\(KubeDatabase.spoken)) forwarded, its connection form filled in"
        case .askWhy:
            return
                "Ask an agent why: a failing pod (CrashLoopBackOff, OOMKilled, ImagePullBackOff, Pending…), a stuck rollout, an Argo CD or Flux object Failed, Blocked or Stuck — its brief, scrubbed, shown before it is sent (Ask an Agent About the Selection too)"
        case .restart:
            return "Rollout restart a Deployment, StatefulSet or DaemonSet; on a pod, delete it so its controller makes it again; reconcile a Flux object, refresh an Argo CD Application — asked first"
        case .scaleUp: return "Scale up by one — asked first"
        case .scaleDown: return "Scale down by one — asked first; to 0 on production, the name typed"
        case .scaleTo: return "Scale to a number — asked first"
        case .pause: return "Pause or resume a Deployment's rollout; suspend or resume a CronJob, or Flux's reconciliation of an object — asked first"
        case .trigger: return "Trigger a CronJob now: a Job made from its template, as kubectl create job --from; sync an Argo CD Application with argocd in a tab — asked first"
        case .cordon: return "Cordon or uncordon a node — asked first"
        case .drain: return "Drain a node in a tab (kubectl drain) — asked first, the name typed on production"
        case .newNamespace: return "New namespace — its name, then asked first; on a writable context"
        case .debug:
            return "Debug container in a tab (kubectl debug --target); on a node, a node shell (a privileged pod, its nodeShell setting on, the name typed) — writable contexts only, asked first"
        case .delete: return "Delete — asked first, warned what goes with it; several rows picked (⌘-click, ⇧-click), all of them at once"
        case .edit:
            return "Edit the YAML in the editor — Overterm's copy, values masked; Diff with Cluster there, then Apply on a writable context, asked first"
        case .back: return "Back in the detail's history (⌘[ too)"
        case .forward: return "Forward in the detail's history (⌘] too)"
        case .close: return "Close the detail"
        case .command: return "A kind by name — :deploy, :po shop, :svc @fake-dev, :widgets /blue; :ctx, :ns"
        case .namespace: return "Namespaces — one listed or typed; several ticked (⌥↩), or typed a,b"
        case .context: return "Context"
        case .wide: return "Wide columns — what kubectl get -o wide adds (IP, Node…)"
        case .allNamespaces: return "All namespaces"
        case .copyKubectl: return "Copy as kubectl — the selected object's command, else the list's (its namespace and selectors)"
        case .groupBy: return "GitOps: group by tool, source, owner or destination, then none again — in the GitOps section"
        case .filter:
            return
                "Filter — web status:crashloopbackoff ns:shop -status:running label:app=web field:status.phase=Running; in GitOps is:failed kind:ks tool:argo repo:fleet"
        default: return "These keys"
        }
    }
}

/// One row of a list: the server's row, and — for a pod — what its cells say of it.
package struct KubeListRow: ResourceTableRow {
    package let row: KubeRow
    package let summary: KubePodSummary?
    /// A Deployment's state off its cells, where the Table has no Status.
    package var hint: KubeDeploymentHint? = nil
    /// Made once: the table compares every row's at each update.
    package let id: String

    package init(row: KubeRow, summary: KubePodSummary?, hint: KubeDeploymentHint? = nil) {
        self.row = row
        self.summary = summary
        self.hint = hint
        id = row.id.description
    }

    package var height: CGFloat { KubeListCells.rowHeight }
}

/// What the list worked out of each row — its summary, whether the filter
/// lets it through — kept until that row changes: a page of 10,000 pods is
/// drawn again at every batch of changes, a few rows of them new.
@MainActor
package final class KubeReadRows {
    private struct Read {
        var row: KubeListRow
        var shows: Bool
    }

    private var reads: [Int: Read] = [:]
    private var columns: [KubeColumn] = []
    private var kind = ""
    private var filter = ""
    /// How many rows were read: the tests'.
    package private(set) var made = 0

    package init() {}

    /// `byAge`: the filter's answer changes by itself, asked each time.
    package func rows(
        of rows: KubeRows, kind: KubeResourceKind, filter: String, byAge: Bool, read: (KubeRow) -> KubeListRow, matches: (KubeListRow) -> Bool
    ) -> [KubeListRow] {
        if rows.columns != columns || kind.fullName != self.kind || filter != self.filter {
            columns = rows.columns
            self.kind = kind.fullName
            self.filter = filter
            reads = [:]
        }
        var shown: [KubeListRow] = []
        shown.reserveCapacity(rows.count)
        for (stamp, row) in zip(rows.stamps, rows.sorted) {
            if let known = reads[stamp] {
                if byAge ? matches(known.row) : known.shows { shown.append(known.row) }
                continue
            }
            let made = read(row)
            let shows = matches(made)
            self.made += 1
            reads[stamp] = Read(row: made, shows: shows)
            if shows { shown.append(made) }
        }
        // The rows changed or gone since, forgotten now and then.
        if reads.count > rows.count + max(500, rows.count / 4) {
            let there = Set(rows.stamps)
            reads = reads.filter { there.contains($0.key) }
        }
        return shown
    }
}

/// A window's Kubernetes page: which section, what the filter says, what is
/// selected, how the list is sorted, the `:` bar. The contexts, the kind
/// shown and its rows are the app's (`KubernetesModel`).
@MainActor
package final class KubernetesPageModel: ObservableObject {
    /// The section shown: the kind's, else one picked whose kinds aren't
    /// known yet (discovery not read) or that has none.
    /// The sidebar's filter over every kind (`KubeSidebarKinds`).
    @Published package var kindFilter = ""
    /// The sections their chevron unfolded: they stay so whatever shows. The one shown is unfolded besides (`isOpen`).
    @Published package var openSections: Set<KubeSection> = []
    /// The section shown, folded by its chevron: until it is gone to again.
    @Published package var shownSectionFolded = false
    @Published package private(set) var section: KubeSection = .workloads {
        didSet {
            guard section != oldValue else { return }
            shownSectionFolded = false
            closeQuickLook()
            updateHelmReading()
            updateGitOpsReading()
            updateOverviewReading()
            updateMetricsWanted()
            // GitOps' table stands in for the list's: the keyboard to
            // whichever shows (`listIdentifier`), once it is in the window —
            // the table before may still be there, on its way out.
            if section == .gitops || oldValue == .gitops { giveListTheKeyboard() }
        }
    }
    /// `:`: the command bar over the page.
    @Published package var command: KubeCommandBar?
    /// What the filter field says. Its `label:` and `field:` words go to
    /// the server (`KubeListSelectors`), a moment after the typing stops.
    @Published package var filter = "" {
        didSet { if filter != oldValue { selectorChanged() } }
    }
    /// Rows by `namespace/name` (`KubeRowID.description`).
    @Published package var selection: Set<String> = [] {
        didSet { if quickLook != nil, selection != oldValue { followQuickLook() } }
    }
    /// Space's card over the list (K8S-N10): the selected row's glance, while it shows.
    @Published package internal(set) var quickLook: KubeQuickLookSession?
    /// Nil: by namespace, then name. Kept a kind each (`KubeListLayout`).
    @Published package var sort: ResourceSort? {
        didSet { if sort != oldValue { keepLayout() } }
    }
    /// Every column, `-o wide`'s too (`w`). Kept a kind each.
    @Published package var wide = false {
        didSet { if wide != oldValue { keepLayout() } }
    }
    /// The columns the header's menu took out, by id. Kept a kind each.
    @Published package private(set) var hiddenColumns: Set<String> = [] {
        didSet { if hiddenColumns != oldValue { keepLayout() } }
    }
    /// The order and widths the header's columns were dragged into. Kept a kind each.
    @Published package private(set) var columnOrder: [String] = []
    @Published package private(set) var columnWidths: [String: Double] = [:]
    /// The kind whose layout `sort`, `wide`, `hiddenColumns` and the two above hold.
    private var layoutKind: String?
    private var restoringLayout = false
    @Published package private(set) var recentFilters: [String] = []
    @Published package var cheatSheet = false
    /// `n` or `c`: the namespace or context picker over the page.
    @Published package var picker: KubePicker?
    /// Bumped to give the list the keyboard (`focusPageList`), and the filter field.
    @Published package private(set) var focusList = 0
    /// Bumped when the list may take the keyboard if nobody has it.
    @Published package private(set) var offerList = 0
    @Published package private(set) var focusFilter = 0
    /// Bumped to give a pod's Logs tab's filter the keyboard (⌘F there).
    @Published package private(set) var focusLogFilter = 0
    /// Whether the page shows in its window. Shown, its filter's selector
    /// is the list's again — another window's page may have had its own;
    /// hidden, it gives the list back, so nothing is narrowed by a filter
    /// that isn't on screen (the ⌃⌘J switcher's pods, another page's).
    @Published package var visible = false {
        didSet {
            guard visible != oldValue else { return }
            if visible {
                applySelector()
            } else {
                selecting?.cancel()
                selecting = nil
                model.releaseSelectors(for: self)
                closeQuickLook()
                // A Secret's values never outlive the page on screen.
                detail?.secret?.drop(.pageHidden)
                endCompare()
                versionMap.hide()
            }
            updateLogsReading()
            updateHelmReading()
            updateGitOpsReading()
            updateOverviewReading()
            updateMetricsWanted()
        }
    }
    /// Whether its window is on screen at all.
    @Published package var windowVisible = true {
        didSet {
            if !windowVisible {
                closeQuickLook()
                detail?.secret?.drop(.pageHidden)
                endCompare()
                versionMap.hide()
            }
            updateLogsReading()
            if windowVisible != oldValue {
                updateHelmReading()
                updateGitOpsReading()
                updateOverviewReading()
                updateMetricsWanted()
            }
        }
    }
    /// How a pod's log shows — wrap, timestamps, newest first, the search
    /// as a regular expression or marking matches — kept for the window.
    @Published package var logOptions = LogViewOptions()
    /// How far back a pod's log goes, kept for the window.
    @Published package var logSince: KubeLogSince = .all {
        didSet { if logSince != oldValue { updateLogsReading() } }
    }
    package var actions: KubernetesActions?

    package let model: KubernetesModel
    /// The app's port-forwards: the Forwards section, `f`, `o`.
    package let forwards: KubeForwards
    /// The Helm section's releases and the one opened: this window's.
    package let helm: KubeHelmSession
    private var helmWatch: AnyCancellable?
    /// The GitOps section's reading and its summaries: this window's.
    package let gitOps = KubeGitOpsSession()
    /// How the GitOps section is looked at: selection, order, chip, filters.
    /// Another row picked (a click, the arrows): the keyboard leaves an
    /// app's tree for the rows.
    @Published package var gitOpsView = KubeGitOpsViewState() {
        didSet { if gitOpsView.selection != oldValue.selection, markedNode != nil { markedNode = nil } }
    }
    /// An app read from marks whose detail shows beside the GitOps section
    /// (gitops.md 14.2.3): set by `openMarkedApp` and `closeMarkedApp` alone.
    @Published package var markedDetail: KubeMarkedDetailRef?
    /// The node of that detail's tree the keyboard is on (14.2.3, ↩ on a
    /// node; `markedTreePress`): nil, the section's rows have the arrows.
    @Published package var markedNode: String?
    /// What that detail reads of its app (M4): only while it shows.
    package let markedRead = KubeMarkedDetailSession()
    /// An object opened from that detail: `[` comes back to the app's
    /// detail, and — one of the app's own — its writes say Argo CD may
    /// undo them.
    package var markedOrigin: KubeMarkedOrigin?
    private var markedAppsWatch: AnyCancellable?
    /// What the marks' reads could say, and the section's mode, kept with
    /// its apps for the rail and `k8s_gitops` as they change.
    private var markedKeepWatch: AnyCancellable?
    /// The checks', Helm's and the trees' answers kept for agents as they come (`watchAgentFacts`).
    private var agentFactsWatch: [AnyCancellable] = []
    private var gitOpsWatch: AnyCancellable?
    /// The section a detail opened from a section's row goes back to (`[`).
    package var detailOpenedFrom: KubeSection = .overview
    /// The Overview section's reading: this window's, while it shows.
    package let clusterOverview = KubeClusterOverviewSession()
    /// The Overview's health checks (3.9): read once while it shows.
    package let health = KubeHealthSession()
    /// The pinned contexts' cards on the Overview, read only while one shows:
    /// the app's, every window's Overview the same.
    package var pinnedHealth: KubePinnedHealthSession { model.pinnedHealth }
    /// Which version runs where (K8S-N11): a workload detail's map across the pinned contexts.
    package let versionMap = KubeVersionMapSession()
    /// "All Pinned" (K8S-G9): the kind shown, in every pinned context at
    /// once, read-only — its reads, its selection and its order.
    @Published package var allPinned = false
    package let allPinnedRead = KubeAllPinnedSession()
    @Published package var allPinnedSelection: Set<String> = []
    @Published package var allPinnedSort: ResourceSort?
    private var allPinnedWatch: AnyCancellable?
    /// "Compare with…": the object its picker is for, and the comparison being read.
    package var compareRef: KubeObjectRef?
    /// Compare Namespace with…'s first side while its picker shows (K8S-N6).
    package var compareNamespaceFrom: (context: String, namespace: String)?
    /// Its comparison, while its sheet shows.
    @Published package var namespaceCompare: KubeNamespaceCompareSession?
    package var comparing: Task<Void, Never>?
    /// How the last comparison stands, said for the object it is of —
    /// in its detail, or on the list's bar with no detail open.
    @Published package var compareStatus: KubeCompareStatus?
    private var overviewWatch: AnyCancellable?
    private var metricsKindWatch: AnyCancellable?
    private var prometheusWatch: AnyCancellable?
    private var metricsTabWatch: AnyCancellable?
    /// How long the typing must stop before `label:` or `field:` asks the server again.
    package var selectorDelay: Duration = .milliseconds(350)
    private var selecting: Task<Void, Never>?
    private var pickerWatch: AnyCancellable?
    private var kindWatch: AnyCancellable?
    /// The kind last shown in each section.
    private var lastKind: [KubeSection: String] = [:]
    private var selectionWatch: AnyCancellable?
    /// The list's rows, for the detail's object's row moving (K8S-U2).
    private var detailRowWatch: AnyCancellable?
    /// The detail's object's row as last seen in the list.
    package var detailRowSeen: (ref: KubeObjectRef, row: KubeRow?)?
    private var contextWatch: AnyCancellable?
    private var scopeWatch: AnyCancellable?

    /// `f`: the forward sheet over the page — a target's ports, the local
    /// port, the address, https — or one being edited.
    @Published package var forwardDraft: KubeForwardDraft?
    /// Why the sheet's forward can't start as it stands.
    @Published package var forwardProblem: String?
    /// The forward picked in the Forwards section (`o` opens it).
    @Published package var forwardSelection: UUID?
    /// Whether something on this Mac listens on a port: a test's stands in.
    package var isPortBound: (Int) -> Bool = { ListeningPorts.isBound($0) }

    /// The object Ask Why is reading a brief for, while it does.
    @Published package var askingWhy: KubeObjectRef?
    /// The app read from marks Ask Why is reading a brief for, while it does.
    @Published package var askingWhyApp: KubeTrackingID.AppKey?
    /// The finding Fix in Checkout is reading for, while it does (K8S-N3).
    @Published package var fixingInCheckout: String?

    /// The detail beside the list: one object, read once as it opens.
    /// How the last write stands: asked, sent, done or why not. Its end
    /// is said to VoiceOver too (A11Y-G4, `KubeWriteStatus.announcement`).
    @Published package var writeStatus: KubeWriteStatus? {
        didSet {
            // A write landed: the detail read again where nothing follows it (K8S-U2).
            if writeStatus != oldValue, case .done? = writeStatus { detail?.refreshSoon() }
            guard writeStatus != oldValue, let (text, priority) = writeStatus?.announcement else { return }
            Announcer.shared.announce(text, priority: priority)
        }
    }
    /// Makes the YAML tab's editor (the window's: its theme, its opener,
    /// its confirmations); nil in a test without a window.
    package var makeYAMLEditor: (() -> EditorViewController)?
    package var madeYAMLEditor: EditorViewController?
    /// `=`: the scale sheet, over the page.
    @Published package var scaleDraft: KubeScaleDraft?
    /// Resize in Place…: the pod's containers' values, over the page.
    @Published package var resizeDraft: KubeResizeDraft?
    /// `N`: the new namespace's sheet, over the page.
    @Published package var namespaceDraft: KubeNamespaceDraft?
    /// A context's settings, over the page (`openContextSettings`).
    @Published package var contextSettingsDraft: KubeContextSettingsDraft?
    /// The sidebar's hidden contexts drawn too, dimmed (K8S-U8); memory only.
    @Published package var showHiddenContexts = false
    /// My Access over the page (`openMyAccess`, K8S-G7).
    @Published package var myAccess: KubeMyAccessSession?
    /// Where they are written: settings.json — a test's own file instead.
    package var settingsStore: Settings = .shared
    /// What a write is stamped with (a rollout restart's `restartedAt`).
    package var clock: () -> Date = { Date() }
    /// Whether Docker is on (`docker.enabled`): a test's own answer instead of the user's settings.
    package var dockerEnabled: () -> Bool = { Settings.shared.dockerEnabled }
    /// A triggered Job's name's last five characters.
    package var jobSuffix: () -> String = { KubeWrites.randomSuffix() }
    /// The write between its key and its confirmation (the access review,
    /// the reads): another one isn't started meanwhile — two triggers
    /// confirmed would make two Jobs. Its token, so a later one isn't
    /// ended by an earlier one's finish.
    package var writeChecking: Int?
    package var writeChecks = 0
    @Published package private(set) var detail: KubeDetailSession?
    @Published package var detailTab: KubeDetailTab = .overview
    /// The Overview's long sections shown open, by title: this page's, in memory.
    @Published package private(set) var unfolded: Set<String> = []
    package func toggleFold(_ title: String) {
        if unfolded.remove(title) == nil { unfolded.insert(title) }
    }
    /// The run the keyboard is on in a CronJob's Runs tab (Tab into them);
    /// nil: the list has the keyboard.
    @Published package var runFocus: String?
    /// The CronJob a run's logs were opened from: back to it is its Runs tab.
    package var runOpenedFrom: KubeObjectRef?
    /// The Metrics tab's range: one a page, in memory, never saved (metrics.md 3.4).
    @Published package var metricsRange: KubeMetricsRange = .live
    /// Whether a range was picked on this page: until one is, the tab opens
    /// on Live where metrics-server answers, else on 1h (decision 7).
    package var metricsRangePicked = false
    /// The windows over it, the last the one shown — a marker's ± 30 min
    /// (metrics.md 3.2), a drag across a chart (a zoom, 3.3), Custom's
    /// dates — until a range is picked, or another object shows; Reset or
    /// Esc pops one.
    @Published package var metricsZoom: [KubeChartWindow] = []
    /// Live paused: 15 minutes without input in the window (metrics.md 3.5).
    @Published package var metricsPaused = false
    /// The last key or mouse move over the page: what Live's pause counts from.
    package var metricsLastInput = Date()
    /// How long Live runs without input (15 minutes; a scenario's shorter).
    package var metricsIdleLimit: TimeInterval = 900
    package var metricsIdleTask: Task<Void, Never>?
    /// The groups read only while on screen that are (their view says), by title: a node's top pods, its disks and network.
    package var metricsGroupsShown: Set<String> = []
    /// The Metrics tab's chart expanded into the window's right slot, the
    /// last one (metrics.md 2.1, M9): the slot holds one.
    @Published package var expandedChart: KubeExpandedChart?
    /// Whether the slot shows it in a window on screen (the window says):
    /// the page hidden, its tab's reads go on for it (`chartsShown`).
    package var expandedChartOnScreen = false {
        didSet { if expandedChartOnScreen != oldValue { updateMetricsWanted() } }
    }
    /// A claim's inodes (V2) shown beside its usage: read only while it is on.
    @Published package var volumeInodesShown = false
    /// Custom's popover, shown (its button, or `.` past 7d).
    @Published package var customRangeShown = false
    /// A pod's or a workload's facts the tab's queries need, by its object's version.
    package var tabFactsCache: (key: String, subject: KubeTabSubject?)?
    /// The detail's GPUs as its objects say them (decision 12), by what they were read from.
    package var gpuCache: (key: String, allocation: KubeGPUAllocation?)?
    /// The pods' states read for the Metrics tab's markers (the pod's,
    /// a workload's pods'), and the restarts seen between reads: the
    /// detail shown's, dropped with it.
    @Published package var podStates: KubePodStatesReading?
    package var podStatesTask: Task<Void, Never>?
    /// How often they are read while the tab shows (a scenario's shorter).
    package var podStatesInterval: Duration = .seconds(60)
    /// The most of their answer read (a test's smaller).
    package var podStatesMaxBytes = KubePodStates.maxBytes
    /// The History entry or the event a marker opened: marked where it is listed.
    @Published package var markedEntry: String?
    /// The Metrics tab's charts, as last built, and what they were built
    /// from (`podCharts`): built again only when that changes.
    package var podChartsCache: (key: KubePodChartsKey, charts: KubePodCharts?)?
    /// How many times they were built, for the tests.
    package var podChartsBuilds = 0
    /// A workload's, an HPA's, a node's or a namespace's charts, as last
    /// built (`objectCharts`), and how many times they were.
    package var objectChartsCache: (key: KubeObjectChartsKey, charts: KubeObjectCharts?)?
    package var objectChartsBuilds = 0
    /// What the tab looked up once as it opened: a workload's HPA, a namespace's quota.
    @Published package var chartLookups = KubeChartLookups()
    /// A workload's charts: Total or Per pod, picked for the page (nil: by its pods' count).
    @Published package var workloadChartView: KubeWorkloadView?
    /// The last press of Sizing (M10): its want stands while its object's
    /// Metrics tab shows, until it is read; its answer is the monitor's.
    @Published package var sizingAsked: KubeSizingRequest?
    /// A node's "Sample top pods", while on (and after, stopped).
    @Published package var topPodsSampling: KubeTopPodsSampling?
    package var topPodsStop: Task<Void, Never>?
    /// How long "Sample top pods" reads (15 minutes; a scenario's shorter).
    package var topPodsDuration: Duration = .seconds(900)
    /// Bumped for `x`: the Overview scrolls its dependency tree into view.
    @Published package var revealTree = 0
    /// Where the detail has been, back and forward: this page's, across
    /// kinds, in the context shown.
    @Published package private(set) var history = KubeHistory()
    /// Why a link couldn't be followed (its kind isn't served).
    @Published package private(set) var linkProblem: String?

    /// The window shown over the Metrics tab's range: the last of `metricsZoom`.
    package var metricsWindow: KubeChartWindow? {
        get { metricsZoom.last }
        set { metricsZoom = newValue.map { [$0] } ?? [] }
    }

    package init(model: KubernetesModel = .shared, forwards: KubeForwards = .shared) {
        self.model = model
        self.forwards = forwards
        helm = KubeHelmSession(consent: model.secretConsent)
        // The marks' GETs within each context's minute, the app's: every window's section shares it.
        gitOps.marked.ledger = model.markedMinutes
        // A picker that shows follows what comes in: the namespaces listed
        // after it opened, the kubeconfig read again. The emitted values:
        // the model's properties aren't set yet.
        // All Pinned reads while it shows: the kind, the pins, the page on screen.
        allPinnedWatch = $allPinned.map { _ in () }
            .merge(
                with: $section.map { _ in () }, $visible.map { _ in () }, $windowVisible.map { _ in () }, model.$kind.map { _ in () },
                model.$pinnedContexts.map { _ in () }, model.$contexts.map { _ in () }, model.$enabled.map { _ in () }
            )
            .dropFirst()
            .sink { [weak self] in DispatchQueue.main.async { self?.updateAllPinnedReading() } }
        pickerWatch = model.$namespaces.map { _ in () }
            .merge(with: model.$namespacesRefused.map { _ in () }, model.$contexts.map { _ in () }, model.$clusterListRefused.map { _ in () })
            .dropFirst()
            .sink { [weak self] in DispatchQueue.main.async { self?.refreshPicker() } }
        // The section follows the kind shown, whoever picked it (another
        // window's page, the switcher); a section picked before its kinds
        // were known shows its first once they are. Emitted values, again.
        kindWatch = model.$kind.combineLatest(model.$catalog)
            .dropFirst()
            .sink { [weak self] kind, catalog in self?.follow(kind, catalog) }
        section = model.catalog.section(of: model.kind) ?? .workloads
        restoreLayout(of: model.kind.fullName)
        // An open detail follows the list's one selected row (the arrows,
        // a click): the emitted value, the property isn't set yet.
        selectionWatch = $selection.dropFirst()
            .sink { [weak self] ids in
                // Why the last command didn't open was about the pod picked then.
                self?.commandProblem = nil
                self?.askAccess(for: ids)
                self?.askWriteAccess(for: ids)
                guard let self, self.detail != nil, ids.count == 1, let id = ids.first, let ref = self.ref(for: id) else { return }
                self.open(ref, from: .list)
            }
        // The detail's object's row moved while nothing follows it: read
        // again (the emitted value: the property isn't set yet).
        detailRowWatch = model.$rows.dropFirst()
            .sink { [weak self] rows in self?.detailRowMoved(rows) }
        // Another context: its objects aren't this one's — the detail and
        // its history go.
        // Another context or namespace: the last command's problem was
        // about the one before.
        scopeWatch = model.$selectedName.removeDuplicates().dropFirst().map { _ in () }
            .merge(with: model.$scope.removeDuplicates().dropFirst().map { _ in () })
            .sink { [weak self] in
                self?.commandProblem = nil
                self?.writeStatus = nil
                self?.endCompare()
            }
        // Helm's list is of the context and namespace shown: read again
        // with them while it shows (the emitted values: after the change).
        helmWatch = model.$selectedName.removeDuplicates().dropFirst().map { _ in () }
            .merge(with: model.$scope.removeDuplicates().dropFirst().map { _ in () })
            .sink { [weak self] in DispatchQueue.main.async { self?.helmScopeChanged() } }
        // GitOps reads the context shown as it serves it; another scope
        // filters again (after the change).
        gitOpsWatch = model.$selectedName.removeDuplicates().dropFirst().map { _ in () }
            .merge(with: model.$scope.removeDuplicates().dropFirst().map { _ in () }, model.$discovery.removeDuplicates().dropFirst().map { _ in () })
            .sink { [weak self] in DispatchQueue.main.async { self?.updateGitOpsReading() } }
        // An app's detail reads its members again when they change (after
        // the change); the checkout's rail takes them as they are ranked.
        markedAppsWatch = gitOps.marked.$apps.dropFirst().map { _ in () }
            .sink { [weak self] in
                DispatchQueue.main.async {
                    self?.updateMarkedDetailReading()
                    self?.keepMarkedApps()
                }
            }
        // A refusal or a cut with no app changed, the mode again: kept as they are (after the change).
        markedKeepWatch = gitOps.marked.$reading.dropFirst().map { _ in () }
            .merge(with: gitOps.$marksMode.removeDuplicates().dropFirst().map { _ in () })
            .sink { [weak self] in DispatchQueue.main.async { self?.keepMarkedApps() } }
        agentFactsWatch = watchAgentFacts()
        // What the detail reads, the section keeps: it settles nothing twice (gitops.md 14.4.2).
        markedRead.settled = { [weak self] id, wire, at in self?.gitOps.marked.settled(byDetail: id, wire, at: at) }
        // The context's marks mode, for an apply's warning there.
        gitOps.marksModeSaid = { [weak model] context, mode in model?.noteMarksMode(mode, in: context) }
        // The Overview reads the context and namespace shown, as the
        // cluster serves them: again with each (after the change).
        overviewWatch = model.$selectedName.removeDuplicates().dropFirst().map { _ in () }
            .merge(
                with: model.$scope.removeDuplicates().dropFirst().map { _ in () }, model.$discovery.removeDuplicates().dropFirst().map { _ in () },
                model.$contexts.removeDuplicates().dropFirst().map { _ in () }, model.$pinnedContexts.removeDuplicates().dropFirst().map { _ in () }
            )
            .sink { [weak self] in DispatchQueue.main.async { self?.updateOverviewReading() } }
        // Usage is wanted for the kind shown: pods' or nodes'.
        metricsKindWatch = model.$kind.removeDuplicates().dropFirst()
            .sink { [weak self] _ in DispatchQueue.main.async { self?.updateMetricsWanted() } }
        // Prometheus is wanted for what shows: a detail's chart, the PVC
        // list's column — where the context shown opts in; and a pod's
        // detail reads its own usage.
        prometheusWatch = $detail.map { _ in () }.merge(
            with: $detailTab.map { _ in () }, model.$selectedName.map { _ in () }, model.$contexts.map { _ in () }, model.$kind.map { _ in () },
            // A workload's selector is known once its object is read: its pods are wanted then.
            $detail.map { $0?.$overview.map { _ in () }.eraseToAnyPublisher() ?? Empty().eraseToAnyPublisher() }.switchToLatest(),
            // A node's pods read: "Sample top pods" knows their namespaces.
            model.metrics.$readings.map { _ in () }.filter { [weak self] in self?.topPodsSampling?.stopped == false },
            // metrics-server found serving (discovery read): a tab other than a pod's reads, and looks up, only then.
            model.metrics.$availability.removeDuplicates().dropFirst().map { _ in () }
        )
        // Wide: the Pods list's shares, read only while they show.
        .merge(
            with: $wide.removeDuplicates().map { _ in () },
            // The Overview's CPU by namespace follows the namespaces picked; a claim's inodes their toggle.
            model.$scope.removeDuplicates().dropFirst().map { _ in () }, $volumeInodesShown.removeDuplicates().dropFirst().map { _ in () }
        )
        .sink { [weak self] in DispatchQueue.main.async { self?.updateMetricsWanted() } }
        // The Metrics tab's range, its windows, its pause, where Prometheus
        // is, the object read: what its queries are (M6).
        metricsTabWatch = $metricsRange.removeDuplicates().dropFirst().map { _ in () }
            .merge(
                with: $metricsZoom.removeDuplicates().dropFirst().map { _ in () }, $metricsPaused.removeDuplicates().dropFirst().map { _ in () },
                model.prometheus.$state.removeDuplicates().dropFirst().map { _ in () },
                $detail.map { $0?.$object.map { _ in () }.eraseToAnyPublisher() ?? Empty().eraseToAnyPublisher() }.switchToLatest()
            )
            .sink { [weak self] in DispatchQueue.main.async { self?.updateMetricsWanted() } }
        contextWatch = model.$selectedName.dropFirst().removeDuplicates()
            .sink { [weak self] name in
                guard let self, let shown = self.history.current?.context ?? self.history.back.last?.context, shown != name else { return }
                // Said as the context's, before cancel() says navigation.
                self.detail?.secret?.drop(.contextChanged)
                self.sayKeptEdits()
                self.detail?.cancel()
                self.detail = nil
                self.linkProblem = nil
                self.history.clear()
            }
    }

    private func follow(_ kind: KubeResourceKind, _ catalog: KubeKindCatalog) {
        // Whoever changed the kind, its list comes back as it was left.
        restoreLayout(of: kind.fullName)
        // Forwards shows the app's forwards, Helm its releases, whatever
        // kind the list is on.
        if !section.listsKinds {
            if let shown = catalog.section(of: kind) { lastKind[shown] = kind.fullName }
            return
        }
        if waitingForSection {
            // A section picked with no kind to show: its first, once it has one.
            guard let first = catalog.kinds(in: section).first else { return }
            waitingForSection = false
            if catalog.section(of: kind) == section {
                lastKind[section] = kind.fullName
            } else {
                DispatchQueue.main.async { [weak self] in self?.showKind(first) }
            }
            return
        }
        if let shown = catalog.section(of: kind) {
            if section != shown { section = shown }
            lastKind[shown] = kind.fullName
        }
    }

    /// A section picked that has no kind to show: discovery not read yet,
    /// or none of its kinds served (no CRDs).
    @Published package private(set) var waitingForSection = false

    /// A section's digit: its kind last shown, else its first — or, while
    /// it has none, the section alone until it has.
    package func showSection(_ section: KubeSection) {
        // `g` opens GitOps on every context: where Argo CD isn't served its
        // apps are read from marks (gitops.md 14.2.1). A Flux-only filter
        // left from `:flux` goes where Flux isn't served.
        if section == .gitops, gitOpsView.tool == .flux, Self.gitOpsRefusal(tool: .flux, discovery: model.discovery, context: model.selectedName) != nil {
            gitOpsView.tool = nil
        }
        guard section.listsKinds else {
            waitingForSection = false
            self.section = section
            return
        }
        // Gone to again after its chevron folded it: unfolded.
        shownSectionFolded = false
        let kinds = model.catalog.kinds(in: section)
        if let kind = lastKind[section].flatMap({ name in kinds.first { $0.fullName == name } }) ?? kinds.first {
            showKind(kind)
        } else if section == .workloads, model.catalog.isEmpty {
            // Before discovery: Pods, which every cluster serves.
            waitingForSection = false
            self.section = section
            showKind(.pods)
        } else {
            waitingForSection = true
            self.section = section
        }
    }

    /// The list on `kind`, its section with it.
    package func showKind(_ kind: KubeResourceKind) {
        waitingForSection = false
        closeQuickLook()
        if let shown = model.catalog.section(of: kind) {
            section = shown
            lastKind[shown] = kind.fullName
        } else if !section.listsKinds {
            // Before discovery (Pods): off Forwards, onto the list.
            section = .workloads
        }
        if kind.fullName != model.kind.fullName {
            selection = []
        }
        restoreLayout(of: kind.fullName)
        model.setKind(kind)
    }

    // MARK: Each kind's layout (K8S-U5)

    /// `kind`'s sort, wide and hidden columns, as it was left.
    private func restoreLayout(of kind: String) {
        guard layoutKind != kind else { return }
        layoutKind = kind
        let layout = model.listLayout(of: kind)
        restoringLayout = true
        defer { restoringLayout = false }
        sort = layout.sortColumn.map { ResourceSort(column: $0, ascending: layout.ascending) }
        wide = layout.wide
        hiddenColumns = Set(layout.hidden)
        columnOrder = layout.columnOrder
        columnWidths = layout.widths
    }

    private func keepLayout() {
        guard !restoringLayout else { return }
        let kind = layoutKind ?? model.kind.fullName
        layoutKind = kind
        model.keepListLayout(
            KubeListLayout(
                sortColumn: sort?.column, ascending: sort?.ascending ?? true, wide: wide, hidden: hiddenColumns.sorted(), columnOrder: columnOrder,
                widths: columnWidths), for: kind)
    }

    /// A header dragged to another place or width: kept for the kind.
    package func columnsChanged(_ shown: [ResourceColumn]) {
        let natural = allColumns.map(\.id)
        let all = KubeListLayout.arranged(natural, order: columnOrder)
        let order = KubeListLayout.moved(all, shown: shown.map(\.id))
        var widths = columnWidths
        for column in shown { widths[column.id] = Double(column.width) }
        guard order != all || widths != columnWidths else { return }
        // In the list's own order still: none is kept.
        columnOrder = order == natural ? [] : order
        columnWidths = widths
        keepLayout()
    }

    /// Whether the header's columns were dragged, and the list's own order
    /// and widths again.
    package var hasDraggedColumns: Bool { !columnOrder.isEmpty || !columnWidths.isEmpty }

    package func resetColumns() {
        columnOrder = []
        columnWidths = [:]
        keepLayout()
    }

    /// The header's menu: every column the kind's list may show — the
    /// server's, wide's too, and the page's own — Name always shown, so
    /// never offered.
    package var columnChoices: [ResourceColumn] {
        allColumns.filter { !Self.isNameColumn($0) }
    }

    /// The header's menu: `id` shown or hidden. A wide column picked while
    /// the list isn't wide makes it so.
    package func toggleColumn(_ id: String) {
        guard let column = allColumns.first(where: { $0.id == id }), !Self.isNameColumn(column) else { return }
        if hiddenColumns.contains(id) {
            hiddenColumns.remove(id)
            if !wide, !columnsShown(wide: false).contains(where: { $0.id == id }) { wide = true }
        } else if columns.contains(where: { $0.id == id }) {
            hiddenColumns.insert(id)
        } else {
            // A wide column, not shown: shown, the list wide.
            wide = true
        }
    }

    private static func isNameColumn(_ column: ResourceColumn) -> Bool { column.title.caseInsensitiveCompare("Name") == .orderedSame }

    /// Whether the list shows the section's kind: false while a section is
    /// picked that has none to show.
    package var showsSection: Bool { !waitingForSection && section.listsKinds }

    /// The list's title: the kind's, as the page calls it.
    package var title: String { showsSection ? KubeKindCatalog.title(of: model.kind) : section.title }

    // MARK: Keys

    /// A key down while the list has the keyboard: true when it meant something.
    package func press(_ characters: String) -> Bool {
        noteMetricsInput()
        // The forward sheet's fields have the keys; Esc closes it.
        if forwardDraft != nil {
            guard characters == "\u{1B}" else { return false }
            closeForwardSheet()
            return true
        }
        // So do the scale sheet's.
        if scaleDraft != nil {
            guard characters == "\u{1B}" else { return false }
            closeScaleSheet()
            return true
        }
        // And the resize sheet's.
        if resizeDraft != nil {
            guard characters == "\u{1B}" else { return false }
            closeResizeSheet()
            return true
        }
        // And a context's settings'.
        if contextSettingsDraft != nil {
            guard characters == "\u{1B}" else { return false }
            closeContextSettings()
            return true
        }
        // And My Access.
        if myAccess != nil {
            guard characters == "\u{1B}" else { return false }
            closeMyAccess()
            return true
        }
        // And a namespace comparison's.
        if namespaceCompare != nil {
            guard characters == "\u{1B}" else { return false }
            closeNamespaceCompare()
            return true
        }
        // And the new namespace's.
        if namespaceDraft != nil {
            guard characters == "\u{1B}" else { return false }
            closeNamespaceSheet()
            return true
        }
        // `?`'s sheet: Esc or `?` closes it; `:` and `/` close it and go on to
        // the bar and the filter; nothing else does anything under it.
        if cheatSheet {
            if KubeKeySheet.closes(characters) {
                cheatSheet = false
                return true
            }
            guard KubeKeySheet.passesThrough(characters) else { return true }
            cheatSheet = false
        }
        if let handled = quickLookPress(characters) { return handled }
        if let handled = runsPress(characters) { return handled }
        if section == .helm, let handled = helmPress(characters) { return handled }
        if section == .gitops, let handled = gitOpsPress(characters) { return handled }
        if section == .overview, let handled = overviewPress(characters) { return handled }
        if allPinnedShows, let handled = allPinnedPress(characters) { return handled }
        guard let press = KubernetesKey.press(characters, sheetShowing: cheatSheet) else { return false }
        switch press {
        case .closeSheet: cheatSheet = false
        case .section(let section): showSection(section)
        case .help: cheatSheet = true
        case .filter: focusFilter += 1
        case .key(let key):
            // Several rows picked: a key of one object's is said, never run
            // on the first of them; ⌫ and `r` go to the rows' own first.
            if key != .delete, key != .restart, oneAtATimeKey(key) { return true }
            if keyPress(key) { return true }
            return oneAtATimeKey(key)
        }
        return true
    }

    /// A key of the list's own: true when it meant something.
    private func keyPress(_ key: KubernetesKey) -> Bool {
        switch key {
        case .open: return openSelected()
        case .quickLook: return toggleQuickLook()
        case .back: goBack()
        case .forward: goForward()
        case .close:
            guard detail != nil else { return false }
            // A custom window over the charts goes first.
            if resetMetricsWindow() { return true }
            closeDetail()
        case .command: openCommand()
        case .namespace: openPicker(.namespace)
        case .context: openPicker(.context)
        case .wide: wide.toggle()
        case .allNamespaces: model.setScope(.all)
        case .copyKubectl: copyKubectl()
        case .previousTab: return stepDetailTab(-1)
        case .nextTab: return stepDetailTab(1)
        case .logs: return openLogs()
        case .yaml: return openDetailTab(.yaml)
        case .events: return openDetailTab(.events)
        case .history: return openHistory()
        case .tree: return openTree()
        case .metrics: return openMetrics()
        case .earlierRange: return stepMetricsRange(-1)
        case .laterRange: return stepMetricsRange(1)
        case .followInTab: return runPodCommand(.followLogs)
        case .shell: return runPodCommand(.shell)
        case .attach: return runPodCommand(.attach)
        case .portForward: return portForward()
        case .quickForward: return quickForwardKey()
        case .compare: return compareKey()
        case .openForward: return openForward()
        case .database: return openInDatabase()
        case .askWhy: return askWhy()
        case .restart: return restartKey()
        case .scaleUp: return scaleKey(.by(1))
        case .scaleDown: return scaleKey(.by(-1))
        case .scaleTo: return scaleKey(nil)
        case .pause: return pauseKey()
        case .trigger: return triggerKey()
        case .cordon: return cordonKey()
        case .drain: return drainKey()
        case .newNamespace: return openNamespaceSheet()
        case .debug: return debugKey()
        case .delete: return deleteKey()
        case .edit: return editKey()
        default: return false
        }
        return true
    }

    // MARK: The detail

    /// The object a row of the list is: the kind shown, in the context shown.
    package func ref(for id: String) -> KubeObjectRef? {
        guard let context = model.selectedName, let row = model.rows.sorted.first(where: { $0.id.description == id }) else { return nil }
        return KubeObjectRef(context: context, kind: model.kind, namespace: row.id.namespace, name: row.id.name)
    }

    /// ↩: the detail of the selected row (the first, of several, in the
    /// list's order).
    @discardableResult
    package func openSelected() -> Bool {
        guard let row = rows.first(where: { selection.contains($0.id) }), let ref = ref(for: row.id) else { return false }
        // A pod's ↩ is its logs (docs/design/kubernetes/analysis.md, Section
        // 7); another kind's is its detail — a workload's logs are `l`.
        if ref.isPod { detailTab = .logs } else if detailTab == .logs { detailTab = .overview }
        open(ref, from: .list)
        updateLogsReading()
        return true
    }

    /// `l`: the selected pod's logs, or a workload's (a Job's, a Service's)
    /// pods' merged; nothing for another kind.
    @discardableResult
    package func openLogs() -> Bool {
        guard let row = rows.first(where: { selection.contains($0.id) }), let ref = ref(for: row.id), ref.hasLogs else { return false }
        detailTab = .logs
        open(ref, from: .list)
        updateLogsReading()
        return true
    }

    /// The Logs tab reads while it shows — the page on screen, in a window
    /// on screen — and closes its stream otherwise.
    package func updateLogsReading() {
        updateYAMLReading()
        guard let detail, detail.ref.hasLogs else { return }
        if visible && windowVisible && detailTab == .logs { detail.showLogs(since: logSince) } else { detail.hideLogs() }
    }

    /// Lines picked out of a pod's log (⌘L, its right-click menu): scrubbed
    /// of what looks secret — the pod's own env values, tokens, keys — then
    /// to the Ask Agent sheet with the pod they come from.
    package func askAboutLogLines(_ picked: String) {
        if let merged = detail?.merged { return askAboutMergedLines(picked, merged) }
        guard let detail, let logs = detail.logs else { return }
        let ref = detail.ref
        let command = KubectlLine.logs(
            context: ref.context, namespace: logs.namespace, pod: logs.pod, container: logs.container, previous: logs.previous, since: .all,
            timestamps: true)
        let about =
            "They come from the log of pod \(logs.namespace)/\(logs.pod)"
            + (logs.container.map { ", container \($0)" } ?? "") + (logs.previous ? " (its previous, terminated instance)" : "")
            + ", in Kubernetes context \(ref.context)"
            + ((model.contexts.context(named: ref.context)?.isProduction ?? true) ? " (production: read-only)" : "") + ".\nRead it with: \(command)"
        actions?.askAgent(logs.scrubbed(picked), AskAgentModel.Part(title: "pod/\(logs.pod)", text: logs.scrubbed(about)))
    }

    /// Lines picked out of a workload's merged log: scrubbed of every
    /// pod's env values and what looks like a credential, then to the Ask
    /// Agent sheet with what picks the pods and how kubectl reads them.
    private func askAboutMergedLines(_ picked: String, _ merged: KubeMergedLogSession) {
        let production = model.contexts.context(named: merged.context)?.isProduction ?? true
        let about =
            "They come from the logs of the pods \(merged.title) picks (\(merged.selector)) in namespace \(merged.namespace), merged by time, "
            + "each line prefixed with its pod/container, in Kubernetes context \(merged.context)" + (production ? " (production: read-only)" : "")
            + ".\nRead them with: \(merged.kubectl(timestamps: true))"
        actions?.askAgent(merged.scrubbed(picked), AskAgentModel.Part(title: merged.title, text: merged.scrubbed(about)))
    }

    /// Save As… for a pod's log, or a workload's merged one: the lines
    /// shown, under a timestamped name.
    package func saveLogs(_ text: String) {
        if let merged = detail?.merged {
            actions?.save(merged.fileName, text)
            return
        }
        guard let logs = detail?.logs else { return }
        actions?.save(logs.fileName, text)
    }

    /// A plain click on a row: its detail.
    package func pressed(_ id: String) {
        guard let ref = ref(for: id) else { return }
        open(ref, from: .list)
    }

    /// The detail on `ref`: a visit in the history, one GET.
    package func open(_ ref: KubeObjectRef, from origin: KubeHistory.Origin) {
        history.visit(ref, from: origin)
        show(ref)
    }

    /// A link in a detail (an owner, a node, a selected pod): its object,
    /// as the context serves its kind.
    @discardableResult
    package func follow(_ link: KubeLink) -> Bool {
        guard let context = detail?.ref.context ?? model.selectedName else { return false }
        guard let discovery = model.knownDiscovery(of: context), let ref = link.resolve(in: discovery, context: context) else {
            linkProblem = "\(context) serves no \(link.kind) (\(link.apiVersion))."
            return false
        }
        open(ref, from: .link)
        return true
    }

    /// A pod of a detail's selected pods.
    package func openPod(_ row: KubeListRow) {
        guard let context = detail?.ref.context ?? model.selectedName else { return }
        let kind = model.knownDiscovery(of: context)?.kind(apiVersion: "v1", kind: "Pod") ?? .pods
        open(KubeObjectRef(context: context, kind: kind, namespace: row.row.id.namespace, name: row.row.id.name), from: .link)
    }

    /// `[` or ⌘[: the object shown before.
    package func goBack() {
        // Opened from the Overview (metrics.md 3.7): the Overview again.
        if history.backToOverview() {
            // An object opened from an app's detail (gitops.md 14.2.3): that
            // detail again — the keyboard on its node, when it opened it.
            let origin = markedOrigin
            closeDetail()
            showSection(detailOpenedFrom)
            if detailOpenedFrom == .gitops, let origin, origin.app.context == model.selectedName {
                openMarkedApp(origin.app)
                if let node = origin.node { markedNode = node }
            }
            return
        }
        guard let ref = history.goBack() else { return }
        show(ref)
    }

    /// `]` or ⌘]: the one after.
    package func goForward() {
        guard let ref = history.goForward() else { return }
        show(ref)
    }

    /// ⌘[ and ⌘] while the page shows: the detail's, when it has somewhere
    /// to go — else the menus' (the panes). ⌘F with a pod's Logs tab
    /// showing: its filter (`/` is the list's).
    package func commandPress(_ characters: String) -> Bool {
        switch characters {
        case "r" where section == .gitops:
            // ⌘R: GitOps' summaries read again.
            refreshGitOps()
            return true
        case "f" where detailTab == .logs && (detail?.logs != nil || detail?.merged != nil):
            focusLogFilter += 1
            return true
        case "[" where history.canGoBack:
            goBack()
            return true
        case "]" where history.canGoForward:
            goForward()
            return true
        default: return false
        }
    }

    /// Esc, or its ×: the detail goes — what it read with it — and the list
    /// has the keyboard. Back (`[`) shows it again.
    package func closeDetail() {
        guard detail != nil else { return }
        lokiProblem = nil
        lokiCount = 0
        markedOrigin = nil
        sayKeptEdits()
        detail?.cancel()
        detail = nil
        versionMap.hide()
        podStatesTask?.cancel()
        podStatesTask = nil
        podStates = nil
        metricsWindow = nil
        linkProblem = nil
        endCompare()
        history.leave()
        giveListTheKeyboard()
    }

    /// The detail leaves an object whose YAML has edits not applied: they
    /// are kept (in memory, never on disk — closing the window or quitting
    /// asks about them), and said, so they aren't lost from sight.
    private func sayKeptEdits() {
        guard let detail, detail.keepsEdits else { return }
        writeStatus = .done(Self.keptEdits(detail.ref))
    }

    package static func keptEdits(_ ref: KubeObjectRef) -> String {
        "Your edits to \(KubeWriteOutcome.spoken(ref))'s YAML are kept, not applied: open it again to apply or revert them."
    }

    /// The object whose read failed, asked for again: a session of its own,
    /// since each of its tabs was told of the failure.
    package func retryDetail() {
        guard let detail, case .failed = detail.state else { return }
        let ref = detail.ref
        detail.cancel()
        self.detail = nil
        show(ref)
    }

    private func show(_ ref: KubeObjectRef) {
        closeQuickLook()
        linkProblem = nil
        guard detail?.ref != ref else { return }
        commandProblem = nil
        // Another object than the one an app's detail opened: its writes say nothing of Argo CD.
        if let origin = markedOrigin, !Self.sameObject(origin.object, ref) { markedOrigin = nil }
        // Another object: a comparison of the one before is ended.
        if let status = compareStatus, status.ref != ref { endCompare() }
        sayKeptEdits()
        detail?.cancel()
        let client = model.client(for: ref.context)
        let session = KubeDetailSession(
            ref: ref, client: client, secret: ref.isSecret ? secretSession(for: ref, client: client) : nil, discovery: model.knownDiscovery(of: ref.context))
        detail = session
        keepTreeFacts(of: session)
        // Logs are a pod's or a workload's: another kind's detail opens on its Overview.
        if detailTab == .logs && !ref.hasLogs { detailTab = ref == runOpenedFrom ? .runs : .overview }
        if detailTab == .runs && !ref.isCronJob { detailTab = .overview }
        if detailTab == .network && !ref.hasNetwork { detailTab = .overview }
        if detailTab == .files && !ref.isPod { detailTab = .overview }
        runFocus = nil
        if detailTab == .history && !ref.hasHistory { detailTab = .overview }
        if detailTab == .metrics && !ref.hasMetrics { detailTab = .overview }
        metricsWindow = nil
        markedEntry = nil
        if podStates?.ref != ref {
            podStatesTask?.cancel()
            podStatesTask = nil
            podStates = nil
        }
        if topPodsSampling?.node != ref.name || ref.metricsSubject != .node {
            topPodsStop?.cancel()
            topPodsSampling = nil
        }
        session.load()
        // Asked once the object is read, by its uid (the session waits).
        if detailTab == .events { session.loadEvents() }
        if detailTab == .history { session.showHistory() }
        if detailTab == .runs { session.showRuns() }
        if detailTab == .network { session.showNetwork() }
        if detailTab == .files { showPodFiles() }
        if detailTab == .overview { session.showTree() }
        updateLogsReading()
    }

    /// A Secret's Show, with what its row says (Type, how many keys) and
    /// whether its context is production — unknown counts as production.
    private func secretSession(for ref: KubeObjectRef, client: KubeClient?) -> KubeSecretSession {
        let row = model.kind.fullName == ref.kind.fullName ? model.rows[KubeRowID(namespace: ref.namespace, name: ref.name)] : nil
        let type = row?.cell("Type", in: model.rows.columns)?.text
        let keys: Int? =
            switch row?.cell("Data", in: model.rows.columns) {
            case .integer(let count)?: count
            case .text(let text)?: Int(text)
            default: nil
            }
        let production = model.contexts.context(named: ref.context)?.isProduction ?? true
        return KubeSecretSession(
            ref: ref, client: client, consent: model.secretConsent, isProduction: production, listedType: type.flatMap { $0.isEmpty ? nil : $0 },
            listedKeys: keys)
    }

    /// Show, for the Secret the detail shows (its Overview's button, its YAML's).
    package func showSecret() -> Bool {
        guard let secret = detail?.secret else { return false }
        secret.show()
        return true
    }

    /// Copy, for one value of the Secret shown: asked for by the user.
    package func copySecretValue(_ key: String) {
        guard let text = detail?.secret?.copyValue(key) else { return }
        actions?.copySecret(text)
    }

    /// The detail's tab shown: what it reads is asked for then.
    package func showTab(_ tab: KubeDetailTab) {
        detailTab = tab
        if tab == .events { detail?.loadEvents() }
        if tab == .history { detail?.showHistory() }
        if tab == .runs { detail?.showRuns() }
        if tab == .network { detail?.showNetwork() }
        if tab == .files { showPodFiles() }
        if tab != .runs { runFocus = nil }
        if tab == .overview { detail?.showTree() }
        updateLogsReading()
    }

    // MARK: The command bar

    /// `:`: the bar, over the page, with what it completes from.
    package func openCommand() {
        cheatSheet = false
        picker = nil
        command = KubeCommandBar(kinds: model.catalog.all, namespaces: model.namespaces, contexts: model.contexts.contexts.map(\.name))
    }

    /// Esc: closed, the list has the keyboard again.
    package func closeCommand() {
        command = nil
        giveListTheKeyboard()
    }

    /// ↩: what the bar says, done — or, when it means nothing, why, the
    /// bar left open.
    package func runCommand() {
        guard var bar = command else { return }
        guard let parsed = bar.command() else {
            bar.problem = bar.text.trimmingCharacters(in: .whitespaces).isEmpty ? nil : "Not a command: \(bar.text)"
            command = bar
            return
        }
        if let problem = run(parsed) {
            bar.problem = problem
            command = bar
            return
        }
        command = nil
        giveListTheKeyboard()
    }

    /// A command done; why not, when it can't be. All of it is checked
    /// before anything changes: a typo (`:nope @fake-prod`) switches no
    /// context — its proxy isn't started, nothing is asked of it. The kind
    /// is read as the context named serves it, when that is known (read
    /// lately), else as the one shown does.
    @discardableResult
    package func run(_ command: KubeCommand) -> String? {
        var target = model.selected
        if let wanted = command.context {
            guard let context = Self.context(wanted, in: model.contexts) else { return "No context called \(wanted)." }
            target = context
        }
        let targetName = target?.name ?? model.selectedName
        var scope: KubeScope?
        if command.allNamespaces {
            scope = .all
        } else if let namespace = command.namespace, command.action == .kind(command.target) {
            guard let typed = KubePicker.typedNamespaces(namespace) else { return "Not a namespace's name: \(namespace)" }
            scope = .of(typed)
        }
        var kind: KubeResourceKind?
        switch command.action {
        case .context(let name):
            guard let name else {
                openPicker(.context)
                return nil
            }
            guard let context = Self.context(name, in: model.contexts) else { return "No context called \(name)." }
            model.select(context.name)
            return nil
        case .namespace(let name):
            switch name {
            case nil, "*": break
            case let name?:
                // `:ns a,b`: several.
                guard let typed = KubePicker.typedNamespaces(name) else { return "Not a namespace's name: \(name)" }
                scope = .of(typed)
            }
        case .gitops(let tool):
            let served = targetName.flatMap(model.knownDiscovery(of:)) ?? model.discovery
            if let refusal = Self.gitOpsRefusal(tool: tool, discovery: served, context: targetName ?? "the context") { return refusal }
        case .kind(let name):
            let served = targetName.flatMap(model.knownDiscovery(of:)) ?? model.discovery
            guard let discovery = served else { return "What \(targetName ?? "the context") serves isn't known yet." }
            guard let resolved = KubeKinds.resolve(name, in: discovery, catalog: KubeKindCatalog(discovery)) else {
                return "\(targetName ?? "The context") serves no kind called \(name)."
            }
            guard KubeKindCatalog.isOffered(resolved) else {
                return "\(resolved.fullName) can't be listed and watched (\(resolved.verbs.joined(separator: ", ")))."
            }
            kind = resolved
        }
        // Checked: now done.
        if let target, target.name != model.selectedName { model.select(target.name) }
        switch command.action {
        case .namespace(nil):
            openPicker(.namespace)
            return nil
        case .namespace("*"):
            model.setScope(.all)
            return nil
        case .namespace:
            if let scope { model.setScope(scope) }
            return nil
        case .gitops(let tool):
            if let scope { model.setScope(scope) }
            gitOpsView.tool = tool
            gitOpsView.chip = nil
            showSection(.gitops)
            return nil
        default: break
        }
        if let kind { showKind(kind) }
        if let scope { model.setScope(scope) }
        if command.filter != nil || command.labels != nil {
            filter = [command.filter, command.labels.map { "label:\($0)" }].compactMap { $0 }.joined(separator: " ")
            applySelector()
        }
        return nil
    }

    /// A context by its name or the name its settings give it.
    private static func context(_ name: String, in list: KubeContextList) -> KubeContext? {
        list.contexts.first { $0.name == name || $0.displayName == name }
    }

    package func giveListTheKeyboard() { focusList += 1 }

    /// The accessibility identifier of the table that is the page's list
    /// now — the one given the keyboard (`WorkspacePage.listIdentifier`):
    /// GitOps' own in its section, the pinned contexts' across them, else
    /// the kind's.
    package var listIdentifier: String {
        if section == .gitops { return Self.gitOpsTable }
        return allPinnedShows ? Self.allPinnedTable : Self.kindTable
    }
    package static let kindTable = "kubernetes.list"
    package static let gitOpsTable = "kubernetes.gitops"
    package static let allPinnedTable = "kubernetes.allPinned.list"

    /// The keyboard to the list, unless something has it (the filter, the palette).
    package func offerListTheKeyboard() { offerList += 1 }

    // MARK: The pickers

    /// `n` or `c`: the picker, on what shows now.
    package func openPicker(_ kind: KubePicker.Kind) {
        cheatSheet = false
        command = nil
        picker = makePicker(kind)
    }

    /// Esc: the list has the keyboard again.
    package func closePicker() {
        picker = nil
        giveListTheKeyboard()
    }

    /// ⌥↩, or a click on a namespace's box: it ticked or not, shown at
    /// once, the picker left open.
    package func togglePicked() {
        guard picker?.kind == .namespace, let scope = picker?.toggle() else { return }
        // Every listed one ticked is All — or, refused across the cluster, them.
        model.setScope(scope, refusedAcross: picker?.collapsed)
    }

    /// ↩: the namespace or context highlighted, or typed.
    package func choosePicked() {
        guard let choice = picker?.chosen else { return }
        picker = nil
        switch choice {
        case .scope(let scope): model.setScope(scope)
        case .context(let name): model.select(name)
        case .compare(let context, let namespace):
            if let from = compareNamespaceFrom {
                compareNamespaceFrom = nil
                compareNamespace(context: from.context, namespace: from.namespace, with: context, otherNamespace: namespace ?? from.namespace)
                break
            }
            guard let ref = compareRef else { break }
            compareRef = nil
            compare(ref, with: context, namespace: namespace)
        }
        giveListTheKeyboard()
    }

    private func makePicker(_ kind: KubePicker.Kind) -> KubePicker? {
        switch kind {
        case .namespace:
            guard let context = model.selected else { return nil }
            let settings = context.settings
            var picker = KubePicker.namespaces(
                listed: model.namespaces, favourites: settings.favouriteNamespaces, own: settings.defaultNamespace ?? context.namespace,
                current: model.scope, refused: model.namespacesRefused,
                listedAll: settings.accessibleNamespaces.isEmpty && !model.clusterListRefused)
            if picker.note == nil { picker.note = scopeNote }
            return picker
        case .context:
            guard !model.contexts.contexts.isEmpty else { return nil }
            return KubePicker.contexts(model.contexts, selected: model.selectedName)
        case .compare:
            if let from = compareNamespaceFrom {
                return KubePicker.compare(
                    context: from.context, namespace: from.namespace, contexts: model.contexts,
                    namespaces: from.context == model.selectedName ? model.namespaces : [])
            }
            guard let ref = compareRef else { return nil }
            return comparePicker(ref)
        }
    }

    /// The picker showing made again from what the model has now, what is
    /// typed and highlighted kept.
    package func refreshPicker() {
        guard let old = picker, var new = makePicker(old.kind) else { return }
        guard new.items != old.items || new.note != old.note || new.checked != old.checked || new.listedAll != old.listedAll else { return }
        let highlighted = old.selected?.id
        new.query = old.query
        if let highlighted, let at = new.results.firstIndex(where: { $0.id == highlighted }) { new.index = at }
        picker = new
    }

    // MARK: The selector

    /// What the filter's `label:` words say.
    package var labelReading: KubeLabelSelector.Reading { KubeLabelSelector.read(filter) }

    /// What the filter's `label:` and `field:` words ask the server for,
    /// and the words that couldn't be read as either.
    package var selectorReading: KubeListSelectors.Reading { KubeListSelectors.read(filter) }

    private func selectorChanged() {
        selecting?.cancel()
        let delay = selectorDelay
        selecting = Task { [weak self] in
            try? await Task.sleep(for: delay)
            guard !Task.isCancelled else { return }
            self?.applySelector()
        }
    }

    /// The list asked for with the filter's selector now — on ↩ in the
    /// field, once the typing stops, or when its window becomes key while it
    /// shows. A page that doesn't show asks for nothing.
    package func applySelector() {
        selecting?.cancel()
        selecting = nil
        guard visible else { return }
        model.setSelectors(selectorReading.selectors, for: self)
    }

    /// Whether the list is the one this page's filter asks for: false while
    /// another window's page, showing too, asked last with its own `label:`
    /// or `field:`.
    package var listIsOurs: Bool { model.isSelector(selectorReading.selectors, of: self) }

    // MARK: What the page says

    /// The red band over the whole page on a production context; nil elsewhere.
    package var band: String? {
        guard let context = model.selected, context.isProduction else { return nil }
        guard context.isWritable else { return "PRODUCTION · \(context.displayName) · read-only: Overterm changes nothing here (its writable setting)" }
        return "PRODUCTION · \(context.displayName) · each change asked"
    }

    /// The selected context's class and whether Overterm may write there.
    package var classLabel: String? {
        guard let context = model.selected else { return nil }
        return "\(context.contextClass.title) · \(context.isWritable ? "writable" : "read-only")"
    }

    /// The namespace chip's words: `All namespaces`, `shop`, `acme-api +2`.
    package var scopeLabel: String { model.scope.title }

    /// Past the cap, said: the namespaces aren't watched one by one.
    package var scopeNote: String? {
        guard model.kind.namespaced, model.scope.isFilteredAcross(for: model.kind), let count = model.scope.names?.count else { return nil }
        return "\(count) namespaces — more than \(KubeScope.watchCap): listed across the cluster, kept to them here"
    }

    /// The columns the list shows: the server's (priority 0, or all of
    /// them wide), each by its index in the Table; across all namespaces a
    /// namespaced kind's Namespace column first, as `kubectl get -A` adds it
    /// — across several too.
    package var columns: [ResourceColumn] {
        let hidden = hiddenColumns
        let shown = columnsShown(wide: wide).filter { !hidden.contains($0.id) || Self.isNameColumn($0) }
        guard hasDraggedColumns else { return shown }
        // Placed among every column, so one that follows a hidden one keeps its place.
        let place = Dictionary(uniqueKeysWithValues: KubeListLayout.arranged(allColumns.map(\.id), order: columnOrder).enumerated().map { ($1, $0) })
        return shown.sorted { (place[$0.id] ?? .max) < (place[$1.id] ?? .max) }.map { column in
            var column = column
            if let width = columnWidths[column.id] { column.width = max(column.minWidth, CGFloat(width)) }
            return column
        }
    }

    /// Every column the list may show, wide's too: the header menu's.
    private var allColumns: [ResourceColumn] { columnsShown(wide: true) }

    private func columnsShown(wide: Bool) -> [ResourceColumn] {
        var columns = model.rows.columns.enumerated().filter { wide || $0.element.priority == 0 }.map { index, column in
            ResourceColumn(
                id: "c\(index)", title: column.name, width: Self.width(of: column.name), minWidth: Self.minWidth(of: column.name),
                help: column.description.isEmpty ? nil : column.description, numeric: KubeListCells.isNumeric(column, of: model.kind))
        }
        if model.scope.spansNamespaces, model.kind.namespaced, !columns.isEmpty,
            !model.rows.columns.contains(where: { $0.name.caseInsensitiveCompare("Namespace") == .orderedSame })
        {
            columns.insert(ResourceColumn(id: Self.namespaceColumn, title: "Namespace", width: 150), at: 0)
        }
        if hasStatusHint {
            // Before Age, where kubectl's other lists have their Status.
            let age = columns.firstIndex { $0.title.caseInsensitiveCompare("Age") == .orderedSame } ?? columns.count
            columns.insert(
                ResourceColumn(
                    id: KubeDeploymentHint.column, title: "Status", width: 150, minWidth: 40,
                    help: "Read off Ready, Up-to-date and Available — the server's Table has no Status. The detail's Rollout says why."), at: age)
        }
        if let want = metricsWant, !columns.isEmpty {
            // Before Age, as the Status hint is.
            let age = columns.firstIndex { $0.title.caseInsensitiveCompare("Age") == .orderedSame } ?? columns.count
            columns.insert(contentsOf: Self.metricsColumns(want) + (showsShareColumns ? Self.shareColumns : []), at: age)
        }
        if showsVolumeColumn, !columns.isEmpty {
            let age = columns.firstIndex { $0.title.caseInsensitiveCompare("Age") == .orderedSame } ?? columns.count
            columns.insert(Self.volumeColumnSpec, at: age)
        }
        return columns
    }

    /// Whether the list gets a Status column of the page's own: a
    /// Deployments list whose Table has none (`KubeDeploymentHint`).
    package var hasStatusHint: Bool { KubeDeploymentHint.applies(to: model.kind, columns: model.rows.columns) }

    package static let namespaceColumn = "namespace"

    package static func width(of column: String) -> CGFloat {
        switch column.lowercased() {
        case "name": 280
        case "ready": 64
        case "status": 210
        case "restarts": 120
        case "age": 72
        case "ip": 120
        case "node": 170
        // A Flux source's: the address is what the row is read by, and
        // at 130 it was cut in the middle while Name had room to spare.
        case "url": 300
        default: 130
        }
    }

    /// How narrow a column may be made, by the window or a drag. A
    /// Status is what a person reads a failing row by — CrashLoopBackOff
    /// beside its Why button, a node's Ready,SchedulingDisabled — so the
    /// table shrinks the others before it cuts that; an age keeps room for
    /// "3m17s", the rest go to 40.
    package static func minWidth(of column: String) -> CGFloat {
        switch column.lowercased() {
        case "status": 190
        case "age": 50
        default: 40
        }
    }

    /// The server's column a list column shows; nil for the Namespace one.
    package func column(_ id: String) -> (index: Int, column: KubeColumn)? {
        guard id.hasPrefix("c"), let index = Int(id.dropFirst()), model.rows.columns.indices.contains(index) else { return nil }
        return (index, model.rows.columns[index])
    }

    /// The words the filter reads where the page is, as `?` and the
    /// field's tooltip list them (CON-U5): GitOps' in its section, else
    /// the lists'.
    package var filterWords: [ResourceFilterWord] { section == .gitops ? KubeGitOpsFilter.Key.help : KubeFilterKey.help }

    /// Whether the list is of pods: their Status read for failures.
    package var isPods: Bool { model.kind.fullName == KubeResourceKind.pods.fullName }

    /// The rows the filter lets through, in the list's order. `label:` is
    /// the server's: the rows came filtered by it — or by another page's,
    /// which the page says (`listIsOurs`).
    package var rows: [KubeListRow] {
        let columns = model.rows.columns
        var filter = ResourceFilter<KubeFilterKey>(self.filter)
        filter.terms.removeAll { $0.key.isServers }
        let pods = isPods
        let hints = hasStatusHint
        let kind = model.kind
        let anchors = model.anchors
        let now = Date()
        let rows = readRows.rows(of: model.rows, kind: kind, filter: self.filter, byAge: filter.terms.contains { $0.key == .age }) {
            KubeListRow(
                row: $0, summary: pods ? KubePodSummary(row: $0, columns: columns) : nil, hint: hints ? KubeDeploymentHint(row: $0, columns: columns) : nil)
        } matches: {
            filter.terms.isEmpty || Self.matches($0, filter, columns: columns, kind: kind, age: anchors[$0.row.id]?.age(at: now))
        }
        guard let sort else { return rows }
        return KubeSortOrder.sorted(rows, sort) { sortKey($0, sort.column, now: now) }
    }

    /// Every pod that fails, with why — whatever the filter shows.
    package var failing: [KubePodSummary] {
        guard isPods else { return [] }
        if let kept = failingRead, kept.version == model.rows.version { return kept.failing }
        let columns = model.rows.columns
        let failing = model.rows.sorted.compactMap { KubePodSummary(row: $0, columns: columns) }.filter(\.isFailing)
        failingRead = (model.rows.version, failing)
        return failing
    }
    private var failingRead: (version: Int, failing: [KubePodSummary])?
    private let readRows = KubeReadRows()

    /// How many rows of the kind shown are wrong — a pod failing, a
    /// workload short of its replicas, a Job failed, a node not Ready —
    /// whatever the filter shows: the header's, whose press is `showFailing`.
    package var wrongCount: Int {
        if isPods { return failing.count }
        let columns = model.rows.columns
        let kind = model.kind
        guard Self.saysWrong(kind) else { return 0 }
        if let kept = wrongRead, kept.version == model.rows.version, kept.kind == kind.fullName { return kept.count }
        let count = model.rows.sorted.reduce(0) { $0 + (Self.isWrong($1, columns: columns, kind: kind) ? 1 : 0) }
        wrongRead = (model.rows.version, kind.fullName, count)
        return count
    }

    private var wrongRead: (version: Int, kind: String, count: Int)?

    /// The filter's word for them, the same for every kind.
    package static let failingFilter = "is:failing"

    /// Only what fails, of the kind shown or of `kind` (an Overview card's
    /// count); pressed again over the same list, every row.
    package func showFailing(_ kind: KubeResourceKind? = nil) {
        if let kind {
            showKind(kind)
            filter = Self.failingFilter
        } else {
            filter = filter == Self.failingFilter ? "" : Self.failingFilter
        }
        applySelector()
        giveListTheKeyboard()
    }

    /// The filters asked for with ↩ or cleared, newest first, this page's
    /// alone and in memory; `KubeSavedFilters` are the ones kept.
    private func noteFilter() {
        let text = filter.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        recentFilters.removeAll { $0 == text }
        recentFilters.insert(text, at: 0)
        if recentFilters.count > 8 { recentFilters.removeLast() }
    }

    /// ↩ in the field: its `label:` and `field:` asked of the server, the list the keyboard's.
    package func submitFilter() {
        noteFilter()
        applySelector()
        giveListTheKeyboard()
    }

    /// The field's menu: one filtered by before, as it was.
    package func useFilter(_ text: String) {
        filter = text
        submitFilter()
    }

    /// The field's menu: a key (`status:`) typed after what is there, its value to follow.
    package func addFilterWord(_ word: String) {
        filter = filter.isEmpty || filter.hasSuffix(" ") ? filter + word : filter + " " + word
    }

    /// The filter emptied: its words, and what they asked of the server.
    package func clearFilter() {
        noteFilter()
        filter = ""
        applySelector()
        giveListTheKeyboard()
    }

    /// The kinds, but pods, whose row says whether it is wrong.
    package static func saysWrong(_ kind: KubeResourceKind) -> Bool {
        switch kind.fullName {
        case "deployments.apps", "statefulsets.apps", "replicasets.apps", "daemonsets.apps", "jobs.batch", "nodes": true
        default: false
        }
    }

    /// As the Overview counts them: a workload by `KubeWorkloadState`, a
    /// node by its Status' first word.
    package static func isWrong(_ row: KubeRow, columns: [KubeColumn], kind: KubeResourceKind) -> Bool {
        guard saysWrong(kind) else { return false }
        guard kind.fullName == "nodes" else { return KubeWorkloadState.ready(row, columns: columns, kind: kind.resource) == false }
        return KubeClusterOverview.isNotReady(node: row, columns: columns)
    }

    /// Text matches the name, the namespace or the Status (a Deployment's
    /// read off its cells; for a kind with no Status, its Type: a Service's,
    /// a Secret's, an event's). `age:` compares `age`, the seconds since the
    /// object was made as the Age column counts them (K8S-U9); a row with
    /// none, or a value that isn't a time, matches nothing.
    package static func matches(
        _ row: KubeListRow, _ filter: ResourceFilter<KubeFilterKey>, columns: [KubeColumn], kind: KubeResourceKind? = nil, age: TimeInterval? = nil
    ) -> Bool {
        filter.matchesAny { term in
            let namespace = row.row.id.namespace?.lowercased() ?? ""
            let status =
                (row.summary?.status ?? row.hint?.text ?? (row.row.cell("Status", in: columns) ?? row.row.cell("Type", in: columns))?.text ?? "")
                .lowercased()
            switch term.key {
            case .text: return row.row.id.name.lowercased().contains(term.value) || namespace.contains(term.value) || status.contains(term.value)
            case .name: return row.row.id.name.lowercased().contains(term.value)
            case .namespace: return namespace == term.value
            case .status: return status.contains(term.value)
            case .flag:
                switch term.value {
                case "failing", "failed": return row.summary?.isFailing ?? kind.map { isWrong(row.row, columns: columns, kind: $0) } ?? false
                default: return status.contains(term.value)
                }
            case .restarts: return row.summary?.restarts.map { term.compare($0) } ?? false
            case .age:
                guard let age, let quantity = ResourceFilterQuantity(term.value, unit: .seconds) else { return false }
                return quantity.holds(for: age)
            case .label, .field, .node: return true
            }
        }
    }

    /// What a column sorts a row by: numbers as numbers, ages by age, text as text.
    package enum SortKey: Comparable {
        case number(Double)
        case text(String)
    }

    package func sortKey(_ row: KubeListRow, _ id: String, now: Date) -> SortKey? {
        if id == Self.namespaceColumn { return row.row.id.namespace.map { .text($0) } }
        if id == KubeDeploymentHint.column { return row.hint.map { .text($0.text.lowercased()) } }
        if let measure = Self.measure(of: id) { return usage(measure, of: row, now: now).sort.map { .number($0) } }
        if let share = KubePodShares.Column(rawValue: id) { return self.share(share, of: row, now: now).sort.map { .number($0) } }
        if id == Self.volumeColumn { return volumeUsage(of: row).sort.map { .number($0) } }
        guard let (index, column) = column(id), index < row.row.cells.count else { return nil }
        switch column.name.lowercased() {
        case "age", "created at": return age(of: row.row.id, at: now).map { .number($0) }
        case "restarts": return row.summary?.restarts.map { .number(Double($0)) }
        default: break
        }
        switch row.row.cells[index] {
        case .integer(let value): return .number(Double(value))
        case .number(let value): return .number(value)
        case .none: return nil
        case let cell: return .text(cell.text.lowercased())
        }
    }

    /// A row's age now, counted on from when it came.
    package func age(of id: KubeRowID, at now: Date) -> TimeInterval? { model.anchors[id]?.age(at: now) }

    /// The selected rows' names, for ⌘C.
    package var selectedNames: [String] {
        rows.filter { selection.contains($0.id) }.map(\.row.id.name)
    }

    /// The right-click menu: only what reads or copies — this page changes
    /// nothing — and a terminal pinned to the context (the user's own kubectl).
    package func verbs(for ids: Set<String>) -> [ResourceVerb] {
        let picked = model.rows.sorted.filter { ids.contains($0.id.description) }
        guard !picked.isEmpty else { return [] }
        let names = picked.map(\.id.name).joined(separator: "\n")
        let qualified = picked.map { $0.id.description }.joined(separator: "\n")
        let commands = kubectl(for: Set(picked.map(\.id.description)))
        let list = listKubectl
        let copies: [ResourceVerb] = [
            ResourceVerb(title: picked.count == 1 ? "Copy Name" : "Copy Names", symbol: "doc.on.doc") { [weak self] in self?.actions?.copy(names) },
            ResourceVerb(title: "Copy Namespace/Name", symbol: "doc.on.doc") { [weak self] in self?.actions?.copy(qualified) },
            ResourceVerb(title: "Copy as kubectl", symbol: "terminal", key: KubernetesKey.copyKubectl.key, group: 1) { [weak self] in
                self?.actions?.copy(commands)
            },
            ResourceVerb(title: "Copy List as kubectl", symbol: "terminal", unavailable: list == nil ? "No context" : nil, group: 1) { [weak self] in
                if let list { self?.actions?.copy(list) }
            },
        ]
        guard picked.count == 1 else {
            // Several: what they take together, then what one object takes,
            // greyed with why rather than gone (K8S-U4).
            let together = copies + bulkWriteVerbs(for: picked)
            let greyed = Self.oneAtATime(oneObjectVerbs(for: [picked[0]]), besides: together, count: picked.count)
            // The reason first of all: the menu draws its buttons' place first, Restart N among them.
            return Array(greyed.prefix(1)) + together + greyed.dropFirst()
        }
        return copies + oneObjectVerbs(for: picked)
    }

    /// What one row picked takes besides the copies.
    private func oneObjectVerbs(for picked: [KubeRow]) -> [ResourceVerb] {
        var verbs: [ResourceVerb] = []
        if let terminal = terminalVerb(for: picked) { verbs.append(terminal) }
        verbs += askWhyVerbs(for: picked)
        verbs += saveSnapshotVerbs(for: picked)
        verbs += followVerbs(for: picked)
        verbs += podVerbs(for: picked)
        verbs += podFileVerbs(for: picked)
        verbs += dockerVerbs(for: picked)
        verbs += forwardVerbs(for: picked)
        verbs += editVerbs(for: picked)
        verbs += compareVerbs(for: picked)
        verbs += writeVerbs(for: picked)
        verbs += tabWriteVerbs(for: picked)
        verbs += snippetVerbs(for: picked)
        return verbs
    }

    /// Why a verb of one object is greyed while several rows are picked.
    package static func oneAtATimeReason(_ count: Int) -> String { "One object at a time, \(count) selected" }

    /// One object's verbs, greyed with why for `count` rows picked: those
    /// the rows take together (`besides` — a key they share, ⌫ and `r`,
    /// is theirs) left out, a submenu's items dropped, the reason itself
    /// the menu's first line so it is read without hovering. Pure.
    package static func oneAtATime(_ single: [ResourceVerb], besides together: [ResourceVerb], count: Int) -> [ResourceVerb] {
        let keys = Set(together.compactMap(\.key))
        let titles = Set(together.map(\.title))
        let why = oneAtATimeReason(count)
        let greyed = single.filter { !titles.contains($0.title) && ($0.key.map { !keys.contains($0) } ?? true) }.map { verb in
            var verb = verb
            verb.unavailable = why
            verb.children = []
            verb.note = nil
            verb.perform = {}
            return verb
        }
        guard !greyed.isEmpty else { return [] }
        return [ResourceVerb(title: why, symbol: "info.circle", place: .button, unavailable: why, group: -1)] + greyed
    }

    /// A key that acts on one object, pressed with several rows picked and
    /// nothing else taking it: said over the list, not ignored (K8S-U4).
    /// True when it was said.
    package func oneAtATimeKey(_ key: KubernetesKey) -> Bool {
        guard section != .gitops, detail == nil, selection.count > 1,
            let first = model.rows.sorted.first(where: { selection.contains($0.id.description) }),
            oneObjectVerbs(for: [first]).contains(where: { $0.key == Self.verbKey(key) })
        else { return false }
        writeStatus = .failed(Self.oneAtATimeReason(selection.count))
        return true
    }

    /// The key a verb is listed under for `key`: `+` and `-` are Scale's, listed as `=`.
    private static func verbKey(_ key: KubernetesKey) -> String {
        key == .scaleUp || key == .scaleDown ? KubernetesKey.scaleTo.key : key.key
    }

    /// A pod's tab verbs, for the one pod picked in the pod list.
    private func podVerbs(for picked: [KubeRow]) -> [ResourceVerb] {
        guard isPods, picked.count == 1, let row = picked.first, let ref = ref(for: row.id.description) else { return [] }
        return podVerbs(for: ref)
    }

    // MARK: Copy as kubectl

    /// The list's command: the kind, the namespace (or `-A`), the
    /// selectors sent to the server, `-o wide` when wide. The filter's text
    /// words have no kubectl twin and are left out. Nil with no context.
    package var listKubectl: String? {
        guard let context = model.selectedName else { return nil }
        return KubectlLine.list(
            context: context, kind: model.kind, scope: model.scope, selectors: selectorReading.selectors, wide: wide,
            discovery: model.knownDiscovery(of: context))
    }

    /// Each row's own command, a line each.
    package func kubectl(for ids: Set<String>) -> String {
        let discovery = model.selectedName.flatMap(model.knownDiscovery(of:))
        return rows.filter { ids.contains($0.id) }.compactMap { ref(for: $0.id) }.map { KubectlLine.object($0, discovery: discovery) }
            .joined(separator: "\n")
    }

    /// What the detail shows, as kubectl: its object, or on the Events tab
    /// its events.
    package var detailKubectl: String? {
        guard let ref = detail?.ref else { return nil }
        let discovery = model.knownDiscovery(of: ref.context)
        if detailTab == .logs, let merged = detail?.merged { return merged.kubectl(timestamps: logOptions.timestamps) }
        if detailTab == .logs, let logs = detail?.logs {
            return KubectlLine.logs(
                context: ref.context, namespace: logs.namespace, pod: logs.pod, container: logs.container, previous: logs.previous, since: logSince,
                timestamps: logOptions.timestamps, sinceTime: logs.from)
        }
        if detailTab == .metrics, ref.isPod, let namespace = ref.namespace {
            return KubectlLine.top(context: ref.context, namespace: namespace, pod: ref.name)
        }
        if detailTab == .metrics, let line = KubectlLine.top(ref, selector: detail?.overview?.pods?.selector) { return line }
        return detailTab == .events ? KubectlLine.events(for: ref, discovery: discovery) : KubectlLine.object(ref, discovery: discovery)
    }

    /// What `k` copies: the selected rows' commands, else the list's.
    package var copyTarget: String? {
        let selected = kubectl(for: selection)
        return selected.isEmpty ? listKubectl : selected
    }

    /// `k`: `copyTarget`, on the pasteboard.
    @discardableResult
    package func copyKubectl() -> String? {
        guard let text = copyTarget else { return nil }
        actions?.copy(text)
        return text
    }

    /// The detail's Copy as kubectl.
    package func copyDetailKubectl() {
        guard let text = detailKubectl else { return }
        actions?.copy(text)
    }

    // MARK: CSV

    /// The list as the page shows it: its columns, the rows its filter lets
    /// through in its order, each cell as drawn — an age as it reads now.
    package func csv(now: Date = Date()) -> String { rowsText(.csv, now: now) }

    /// The rows as `format`, the shown columns' titles first: those of
    /// `ids` that the filter shows, in the list's order — every shown row
    /// when `ids` is nil.
    package func rowsText(_ format: ResultExport.Format, ids: Set<String>? = nil, now: Date = Date()) -> String {
        let columns = self.columns
        let picked = ids.map { ids in rows.filter { ids.contains($0.id) } } ?? rows
        let lines = picked.map { row in columns.map { cellText(row, $0, now: now) } }
        return KubeListExport.text(format, columns: columns.map(\.title), rows: lines)
    }

    /// The list as the shared table's Copy Rows and Export List read it
    /// (CON-G2): the shown columns, every shown row by its id.
    package func listText(now: Date = Date()) -> ResourceListText {
        let columns = self.columns
        let rows = self.rows
        return ResourceListText(
            columns: columns.map(\.title), ids: rows.map(\.id), rows: rows.map { row in columns.map { cellText(row, $0, now: now) } })
    }

    /// Copy Rows as TSV and CSV and Export List as CSV…, for the list's
    /// table: the right-clicked rows, else every one shown.
    package var listExport: ResourceListExport {
        ResourceListExport(
            list: { [weak self] in self?.listText() ?? ResourceListText(columns: [], rows: []) },
            fileName: { [weak self] in self?.csvFileName ?? "kubernetes.csv" },
            copy: { [weak self] text in self?.actions?.copy(text) },
            save: { [weak self] name, text in self?.actions?.save(name, text) },
            unavailable: { [weak self] in self?.canExport == true ? nil : "No list shown" })
    }

    /// Copy Rows as TSV or CSV: these rows, else the selected ones, else
    /// every row the filter shows.
    @discardableResult
    package func copyRows(_ format: ResultExport.Format, ids: Set<String>? = nil) -> String? {
        guard canExport else { return nil }
        let chosen = ids ?? selection
        let shown = rows.contains { chosen.contains($0.id) }
        let text = rowsText(format, ids: shown ? chosen : nil)
        actions?.copy(text)
        return text
    }

    /// A cell's text, as the list draws it.
    package func cellText(_ row: KubeListRow, _ column: ResourceColumn, now: Date) -> String {
        if column.id == Self.namespaceColumn { return row.row.id.namespace ?? "" }
        if column.id == KubeDeploymentHint.column { return row.hint?.text ?? "" }
        if let measure = Self.measure(of: column.id) { return usage(measure, of: row, now: now).text }
        if let share = KubePodShares.Column(rawValue: column.id) { return self.share(share, of: row, now: now).text }
        if column.id == Self.volumeColumn { return volumeUsage(of: row).text }
        guard let (index, server) = self.column(column.id), index < row.row.cells.count else { return "" }
        let text = row.row.cells[index].text
        switch server.name.lowercased() {
        case "age", "created at": return age(of: row.row.id, at: now).map(KubeAge.format) ?? text
        case "status" where row.summary?.isFailing == true: return row.summary?.exitReason ?? text
        default: return text
        }
    }

    package var csvFileName: String {
        KubeListExport.fileName(context: model.selectedName ?? "kubernetes", kind: model.kind, scope: model.scope)
    }

    /// Whether there is a list to export.
    package var canExport: Bool { showsSection && !columns.isEmpty }

    /// Why the last export wrote no file (a read-only folder, a full
    /// disk), nil once one is written; the window says it too.
    package var exportProblem: String?

    /// The list, saved where the user says.
    package func exportCSV() {
        guard canExport else { return }
        actions?.save(csvFileName, csv())
    }

    // MARK: A pod's commands in a tab

    /// Why the last shell, attach or followed log didn't open (a refused
    /// `kubectl auth can-i`, the pod unread); nil once one did.
    @Published package var commandProblem: String?
    /// Older in Loki (K8S-N7): a read going, what it couldn't do, how many lines it put in front.
    @Published package var lokiReading = false
    @Published package var lokiProblem: String?
    @Published package var lokiCount = 0

    /// What a pod offers, in this order.
    package static let podCommands: [KubeProcessVerb] = [.shell, .attach, .followLogs]

    /// A pod's tab verbs — its detail's buttons and its right-click menu:
    /// each greyed with why while `kubectl auth can-i` hasn't said yes, or
    /// where the process check refuses it.
    package func podVerbs(for ref: KubeObjectRef) -> [ResourceVerb] {
        guard ref.isPod, let context = model.contexts.context(named: ref.context), let namespace = ref.namespace else { return [] }
        return Self.podCommands.map { verb in
            let (title, label, symbol, key): (String, String, String, KubernetesKey) =
                switch verb {
                case .shell: ("Shell in a Tab", "Shell", "apple.terminal", .shell)
                case .attach: ("Attach in a Tab", "Attach", "link", .attach)
                default: ("Follow Logs in a Tab", "Follow", "text.line.last.and.arrowtriangle.forward", .followInTab)
                }
            return ResourceVerb(
                title: title, label: label, symbol: symbol, place: .button, key: key.key, unavailable: unavailable(verb, context, namespace), group: 4
            ) { [weak self] in self?.run(verb, on: ref) }
        }
    }

    /// Why `verb` can't be used on the context's namespace now; nil when it
    /// can. Asks `kubectl auth can-i` when its answer isn't known.
    package func unavailable(_ verb: KubeProcessVerb, _ context: KubeContext, _ namespace: String) -> String? {
        let rule = KubeProcessCheck.rule(verb, for: context)
        if let refused = rule.refused { return refused }
        guard let access = rule.access else { return nil }
        let state = model.access.state(context.name, namespace: namespace, access)
        if state == .unknown { model.access.check(context, namespace: namespace, access) }
        return state.unavailable(access, namespace: namespace)
    }

    /// One pod picked in the pod list: what its verbs need asked before the
    /// menu or a key wants them.
    private func askAccess(for ids: Set<String>) {
        guard isPods, ids.count == 1, let id = ids.first, let ref = ref(for: id), let namespace = ref.namespace,
            let context = model.contexts.context(named: ref.context)
        else { return }
        for verb in Self.podCommands {
            let rule = KubeProcessCheck.rule(verb, for: context)
            if rule.allowed, let access = rule.access { model.access.check(context, namespace: namespace, access) }
        }
    }

    /// `e`, `A`, `t`: the pod the detail shows, while it shows one — a
    /// link followed, or back and forward, leaves the list's selection
    /// where it was — else the list's selected pod. A detail on another
    /// kind has no pod to run it in.
    @discardableResult
    package func runPodCommand(_ verb: KubeProcessVerb) -> Bool {
        if let detail {
            guard detail.ref.isPod else { return false }
            run(verb, on: detail.ref)
            return true
        }
        guard isPods, let row = rows.first(where: { selection.contains($0.id) }), let ref = ref(for: row.id), ref.isPod else { return false }
        run(verb, on: ref)
        return true
    }

    /// `verb` on the pod: the process check, `kubectl auth can-i`, its
    /// containers read (one GET) and one chosen when there are several, on
    /// production a shell or attach asked first (once per pod and session),
    /// then the command typed into a tab pinned to the context.
    package func run(_ verb: KubeProcessVerb, on ref: KubeObjectRef) {
        commandProblem = nil
        guard let context = model.contexts.context(named: ref.context), let namespace = ref.namespace else {
            commandProblem = "No context called \(ref.context)."
            return
        }
        let rule = KubeProcessCheck.rule(verb, for: context)
        if let refused = rule.refused {
            commandProblem = refused
            return
        }
        guard let client = model.client(for: ref.context) else {
            commandProblem = "Kubernetes is off, or the context is gone."
            return
        }
        Task { [weak self] in
            if let access = rule.access {
                let answer = await self?.model.access.answer(context, namespace: namespace, access) ?? .failed("")
                guard let self else { return }
                if let why = KubeAccessState.answered(answer).unavailable(access, namespace: namespace) {
                    self.commandProblem = why
                    return
                }
            }
            let pick: KubeContainerPick
            let env: [(key: String, value: String)]
            do {
                let object = try await client.object(ref.kind, namespace: namespace, name: ref.name)
                pick = KubeContainerPick.of(object.json, for: verb)
                env = KubeLogScrub.env(of: object.json)
            } catch {
                self?.commandProblem = "Couldn't read pod \(namespace)/\(ref.name): \(KubernetesModel.said(error))"
                return
            }
            self?.choose(pick, verb, context: context, namespace: namespace, pod: ref.name) { container in
                self?.confirm(verb, rule, context: context, namespace: namespace, pod: ref.name, container: container, env: env)
            }
        }
    }

    package func choose(
        _ pick: KubeContainerPick, _ verb: KubeProcessVerb, context: KubeContext, namespace: String, pod: String,
        then: @escaping (String?) -> Void
    ) {
        switch pick {
        case .none: then(nil)
        case .one(let container): then(container)
        case .several(let containers, let chosen):
            actions?.choose(
                "Which container?", "\(verb.title) — pod \(namespace)/\(pod) in \(context.displayName).",
                containers.map { $0 == chosen ? "\($0) (default)" : $0 }
            ) { index in
                guard containers.indices.contains(index) else { return }
                then(containers[index])
            }
        }
    }

    /// The context as it is now, if it is still the cluster, user and class
    /// `captured` was (the can-i and the pod read may have waited minutes
    /// behind a browser sign-in), with its rule worked out again — a class
    /// made production, `shells: false` meanwhile count. Nil, said why.
    private func recheck(_ verb: KubeProcessVerb, _ captured: KubeContext) -> (KubeContext, KubeProcessRule)? {
        guard let now = model.contexts.context(named: captured.name), KubernetesModel.sameAccess(captured, now) else {
            commandProblem = Self.contextChanged
            return nil
        }
        let rule = KubeProcessCheck.rule(verb, for: now)
        if let refused = rule.refused {
            commandProblem = refused
            return nil
        }
        return (now, rule)
    }

    private func confirm(
        _ verb: KubeProcessVerb, _: KubeProcessRule, context reading: KubeContext, namespace: String, pod: String, container: String?,
        env: [(key: String, value: String)]
    ) {
        guard let (context, rule) = recheck(verb, reading) else { return }
        let open = { [weak self] in self?.open(verb, context: context, namespace: namespace, pod: pod, container: container, env: env) }
        // A followed log's tab is a pinned shell once the follow ends: asked
        // once per context, as Terminal in this context would be.
        let consent = verb == .followLogs ? (namespace: "", pod: "") : (namespace: namespace, pod: pod)
        guard rule.confirm, !model.shellConsent.isGranted(verb, context: context.name, namespace: consent.namespace, pod: consent.pod) else {
            open()
            return
        }
        if verb == .followLogs {
            actions?.confirm(
                "Follow a production pod's log in a pinned tab?",
                "PRODUCTION · \(context.name) · namespace \(namespace)\nThe tab follows pod \(namespace)/\(pod)'s log, and is pinned to "
                    + "\(context.displayName): once the follow ends, a plain kubectl, helm or k9s in it goes to \(context.name) — with your own "
                    + "credentials and rights. Nothing Overterm checks reaches into a terminal. Your current context stays as it is. "
                    + "Asked once for this context this session.",
                "Follow in \(context.displayName)"
            ) { [weak self] in
                self?.model.shellConsent.grant(verb, context: context.name, namespace: consent.namespace, pod: consent.pod)
                open()
            }
            return
        }
        let what = verb == .attach ? "attach to" : "open a shell in"
        let target = "pod \(namespace)/\(pod)" + (container.map { ", container \($0)" } ?? "")
        actions?.confirm(
            "\(verb == .attach ? "Attach to" : "Open a shell in") a production pod?",
            "PRODUCTION · \(context.name) · namespace \(namespace)\nYou are about to \(what) \(target). Inside the container it can do anything "
                + "the container can, with your own credentials. The tab is pinned to \(context.displayName); a plain kubectl there goes to production. "
                + "Asked once per pod this session.",
            verb == .attach ? "Attach in \(context.displayName)" : "Open Shell in \(context.displayName)"
        ) { [weak self] in
            self?.model.shellConsent.grant(verb, context: context.name, namespace: namespace, pod: pod)
            open()
        }
    }

    private func open(
        _ verb: KubeProcessVerb, context captured: KubeContext, namespace: String, pod: String, container: String?, env: [(key: String, value: String)]
    ) {
        // Again after the confirmation: the context as it is when the tab opens.
        guard let (context, rule) = recheck(verb, captured) else { return }
        let consent = verb == .followLogs ? (namespace: "", pod: "") : (namespace: namespace, pod: pod)
        if rule.confirm, !model.shellConsent.isGranted(verb, context: context.name, namespace: consent.namespace, pod: consent.pod) {
            // It needs asking now and wasn't asked: asked.
            return confirm(verb, rule, context: context, namespace: namespace, pod: pod, container: container, env: env)
        }
        do {
            let command = try KubeCommands.command(verb, in: context, namespace: namespace, pod: pod, container: container)
            commandProblem = nil
            if let run = actions?.runPodInTab { run(command, context, namespace, env) } else { actions?.runInTab(command, context, namespace) }
        } catch {
            commandProblem = "\(error)"
        }
    }

    // MARK: Terminal in this context

    /// Why the last Terminal in this context didn't open; nil once one did.
    package var terminalProblem: String?

    /// The namespace the page shows for the selected context: the tab's,
    /// unless it shows several or all of them (then the context's own) —
    /// a tab's commands carry one `-n`.
    package var shownNamespace: String? {
        if case .namespace(let name) = model.scope { return name }
        return nil
    }

    /// A tab pinned to the context shown, in the namespace shown.
    package func openTerminal() {
        guard let context = model.selected else { return }
        openTerminal(in: context)
    }

    /// A context card's right-click: the namespace shown for the context
    /// shown, another context's own.
    package func openTerminal(in context: KubeContext) {
        actions?.openTerminal(context, context.name == model.selectedName ? shownNamespace : nil)
    }

    /// From a row's menu: a namespace's own row pins that namespace; a
    /// namespaced object's, its namespace; a cluster-wide one's, the one shown.
    package func terminalVerb(for picked: [KubeRow]) -> ResourceVerb? {
        guard let context = model.selected, picked.count == 1, let row = picked.first else { return nil }
        let isNamespace = model.kind.fullName == KubeResourceKind.namespaces.fullName
        let namespace = isNamespace ? row.id.name : row.id.namespace ?? shownNamespace
        let title = isNamespace ? "Terminal in This Namespace" : "Terminal in This Context"
        return ResourceVerb(title: title, symbol: "helm", group: 3) { [weak self] in self?.actions?.openTerminal(context, namespace) }
    }
}
