import Combine
import Foundation

/// A task as a record of its own (ERA-N1): what New Task started — its
/// text, branch, worktree, agent, the agent's conversation and the pull
/// request — one a worktree, kept in Overterm's support folder (never the
/// repository, D-7 (a)) so the task outlives its tab: the Agents overview
/// lists a task whose tab is closed and opens it again with its own
/// conversation. What the record holds is written as it is learnt — the
/// conversation as the census reads it, the pull request as the worktree
/// list does — never read for it.
package struct TaskRecord: Codable, Equatable, Sendable, Identifiable {
    /// The worktree's standardized path: the record's identity.
    package var worktree: String
    /// The repository New Task made it from.
    package var repo: String
    package var branch: String
    /// From, as it was typed.
    package var base: String = ""
    /// What the agent was asked to do; empty when nothing was typed.
    package var task: String = ""
    /// What started in its tab; nil: a shell.
    package var agent: Agent?
    /// The agent's conversation (Claude Code's session id), as the census
    /// last read it from the task's pane.
    package var session: String?
    package var pullRequest: PullRequestRef?
    /// The comparison it is one of (ERA-N9's Try with…): the siblings
    /// made together share it; nil for a task of its own.
    package var comparison: String?
    /// The sibling Keep This One chose.
    package var kept = false
    /// Archived (#61): its worktree removed, its branch and this record
    /// kept, to restore; nil while its worktree is there.
    package var archived: Archived?
    /// Another agent proposed it (`task_start`) and the person created it:
    /// an agent in its worktree proposes none itself. Nil for a task of
    /// the person's own, and in files from before there were any.
    package var startedByAgent: StartedByAgent?
    package var created: Date
    package var updated: Date

    package var id: String { worktree }

    /// When it was archived, the commit its branch was left at, and
    /// whether Archive Task committed what wasn't committed.
    package struct Archived: Codable, Equatable, Sendable {
        package var date: Date
        package var head: String?
        package var committed: Bool

        package init(date: Date, head: String? = nil, committed: Bool = false) {
            self.date = date
            self.head = head
            self.committed = committed
        }
    }

    package var isArchived: Bool { archived != nil }

    /// The agent that proposed a task: its name, and the pane and checkout
    /// it ran in — whose open tasks are counted.
    package struct StartedByAgent: Codable, Equatable, Sendable {
        package var agent: String
        package var pane: String
        package var checkout: String

        package init(agent: String = "", pane: String = "", checkout: String = "") {
            self.agent = agent
            self.pane = pane
            self.checkout = checkout
        }
    }

    package struct PullRequestRef: Codable, Equatable, Sendable {
        package enum State: String, Codable, Sendable { case open, draft, merged, closed }
        package var number: Int
        package var state: State

        package init(number: Int, state: State) {
            self.number = number
            self.state = state
        }
    }

    package init(
        worktree: String, repo: String, branch: String, base: String = "", task: String = "", agent: Agent? = nil, session: String? = nil,
        pullRequest: PullRequestRef? = nil, comparison: String? = nil, startedByAgent: StartedByAgent? = nil, created: Date = Date(), updated: Date? = nil
    ) {
        self.worktree = worktree
        self.repo = repo
        self.branch = branch
        self.base = base
        self.task = task
        self.agent = agent
        self.session = session
        self.pullRequest = pullRequest
        self.comparison = comparison
        self.startedByAgent = startedByAgent
        self.created = created
        self.updated = updated ?? created
    }

    private enum CodingKeys: String, CodingKey {
        case worktree, repo, branch, base, task, agent, session, pullRequest, comparison, kept, archived, startedByAgent, created, updated
    }

    /// A file edited by hand or written by an older version: what is
    /// missing is empty, an agent this version doesn't know a shell.
    package init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        worktree = try c.decode(String.self, forKey: .worktree)
        repo = try c.decodeIfPresent(String.self, forKey: .repo) ?? ""
        branch = try c.decodeIfPresent(String.self, forKey: .branch) ?? ""
        base = try c.decodeIfPresent(String.self, forKey: .base) ?? ""
        task = try c.decodeIfPresent(String.self, forKey: .task) ?? ""
        agent = (try? c.decodeIfPresent(String.self, forKey: .agent)).flatMap { $0.flatMap(Agent.init(rawValue:)) }
        session = try? c.decodeIfPresent(String.self, forKey: .session)
        pullRequest = try? c.decodeIfPresent(PullRequestRef.self, forKey: .pullRequest)
        comparison = (try? c.decodeIfPresent(String.self, forKey: .comparison)) ?? nil
        kept = (try? c.decodeIfPresent(Bool.self, forKey: .kept)) ?? false
        archived = (try? c.decodeIfPresent(Archived.self, forKey: .archived)) ?? nil
        // There but unreadable is still an agent's: never read as the person's own.
        if c.contains(.startedByAgent), (try? c.decodeNil(forKey: .startedByAgent)) != true {
            startedByAgent = (try? c.decode(StartedByAgent.self, forKey: .startedByAgent)) ?? StartedByAgent()
        }
        created = (try? c.decodeIfPresent(Date.self, forKey: .created)) ?? Date(timeIntervalSince1970: 0)
        updated = (try? c.decodeIfPresent(Date.self, forKey: .updated)) ?? created
    }

    /// The task's first line, else its branch: what a row is called. Pure.
    package var title: String {
        let line = task.split(whereSeparator: \.isNewline).first.map { $0.trimmingCharacters(in: .whitespaces) } ?? ""
        return line.isEmpty ? branch : line
    }

    /// What opening the task again types to start its agent: Claude its
    /// own conversation (`--resume <id>`), any other agent — or a Claude
    /// whose conversation wasn't read — its CLI's last one in the folder.
    /// Nil for a shell. Pure.
    package func reopenCommand(_ launch: AgentLaunch) -> String? {
        guard let agent else { return nil }
        return AgentResume(agent: agent, session: session).command(launch)
    }

    /// The worktree among `paths` that holds `directory`: the longest one
    /// it is in — a worktree inside the repository (`.worktrees/x`) is in
    /// the main checkout's path too. Pure.
    package static func worktree(containing directory: String, among paths: [String]) -> String? {
        let directory = URL(fileURLWithPath: directory).standardizedFileURL.path
        var best: String?
        for path in paths where directory == path || directory.hasPrefix(path.hasSuffix("/") ? path : path + "/") {
            if path.count > (best?.count ?? -1) { best = path }
        }
        return best
    }

    /// The key a worktree's record goes by.
    package static func key(_ worktree: URL) -> String { worktree.standardizedFileURL.path }
}

/// The records, in `AppEnvironment.taskRecordsFile`, 0600: a list, oldest
/// first. Never in the repository. One that can't be read is set aside
/// (`UnreadableFile`), never taken for an empty one and written over.
package enum TaskRecordStore {
    package static func load(file: URL) -> [TaskRecord] {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return UnreadableFile.read([TaskRecord].self, from: file, decoder: decoder) ?? []
    }

    package static func write(_ records: [TaskRecord], to file: URL) throws {
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
        encoder.dateEncodingStrategy = .iso8601
        try encoder.encode(records).write(to: file, options: .atomic)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file.path)
    }
}

/// The app's task records (ERA-N1), one a worktree: New Task adds one, the
/// census notes its agent's conversation, the worktree list its pull
/// request; a worktree removed — by Overterm or outside it — takes its
/// record with it (`pruneGone`). Written only when something changed.
@MainActor
package final class TaskRecords: ObservableObject {
    package static let shared = TaskRecords(file: AppEnvironment.taskRecordsFile)

    @Published package private(set) var records: [TaskRecord]
    package let file: URL

    package init(file: URL) {
        self.file = file
        self.records = TaskRecordStore.load(file: file)
    }

    package func record(for worktree: String) -> TaskRecord? { records.first { $0.worktree == worktree } }

    /// The record of the worktree `directory` is in, if it has one.
    package func record(containing directory: String) -> TaskRecord? {
        TaskRecord.worktree(containing: directory, among: records.filter { !$0.isArchived }.map(\.worktree)).flatMap(record(for:))
    }

    /// Whether any of `directories` is in a worktree an agent's proposal made.
    package func startedByAgent(anyOf directories: [String?]) -> Bool {
        directories.contains { $0.flatMap(record(containing:))?.startedByAgent != nil }
    }

    /// The tasks proposed from `pane`, or from its checkout — a relaunch
    /// gives the pane another tag —, whose worktree is still there.
    package func openTasks(proposedFrom pane: String, checkout: String, exists: (String) -> Bool = { FileManager.default.fileExists(atPath: $0) }) -> Int {
        records.count { record in
            guard !record.isArchived, let by = record.startedByAgent else { return false }
            return (by.pane == pane || by.checkout == checkout) && exists(record.worktree)
        }
    }

    /// New Task's record: a worktree made again replaces what was kept
    /// for its path.
    package func started(_ record: TaskRecord) {
        var list = records.filter { $0.worktree != record.worktree }
        list.append(record)
        save(list)
    }

    /// Its agent and conversation as a pane in `directory` runs them. A
    /// conversation is only ever replaced by another (`/clear`, `/resume`),
    /// never forgotten because a read came back empty.
    package func noteAgent(_ agent: Agent, session: String?, in directory: String, now: Date = Date()) {
        guard let found = record(containing: directory), let index = records.firstIndex(where: { $0.worktree == found.worktree }) else { return }
        var record = records[index]
        let session = agent == record.agent || record.agent == nil ? (session ?? record.session) : session
        guard record.agent != agent || record.session != session else { return }
        record.agent = agent
        record.session = session
        record.updated = now
        var list = records
        list[index] = record
        save(list)
    }

    /// The pull requests of `repo`'s branches, as the worktree list read
    /// them: each record of that repository whose branch has one keeps
    /// its number and state.
    package func notePullRequests(_ byBranch: [String: TaskRecord.PullRequestRef], repo: String, now: Date = Date()) {
        var list = records
        var changed = false
        for index in list.indices where list[index].repo == repo {
            guard let pr = byBranch[list[index].branch], list[index].pullRequest != pr else { continue }
            list[index].pullRequest = pr
            list[index].updated = now
            changed = true
        }
        if changed { save(list) }
    }

    /// Keep This One (ERA-N9): `worktree` the one kept of its comparison,
    /// any other sibling no longer. Nothing on disk is touched.
    package func keep(_ worktree: String, now: Date = Date()) {
        guard let comparison = record(for: worktree)?.comparison else { return }
        var list = records
        for index in list.indices where list[index].comparison == comparison {
            let kept = list[index].worktree == worktree
            guard list[index].kept != kept else { continue }
            list[index].kept = kept
            list[index].updated = now
        }
        if list != records { save(list) }
    }

    package func forget(_ worktree: String) {
        guard records.contains(where: { $0.worktree == worktree }) else { return }
        save(records.filter { $0.worktree != worktree })
    }

    /// Archive Task (#61): `record` kept as archived, its worktree about
    /// to go — the board lists it, `pruneGone` keeps it.
    package func archive(_ record: TaskRecord, head: String?, committed: Bool, now: Date = Date()) {
        var record = record
        record.archived = TaskRecord.Archived(date: now, head: head, committed: committed)
        record.updated = now
        started(record)
    }

    /// Restore (#61): the archived record live again, at `worktree` — its
    /// old place or the one Restore found free.
    package func restore(_ record: TaskRecord, at worktree: String, now: Date = Date()) {
        var restored = record
        restored.archived = nil
        restored.worktree = worktree
        restored.updated = now
        save(records.filter { $0.worktree != record.worktree && $0.worktree != worktree } + [restored])
    }

    /// The records whose worktree was deleted, forgotten — but an archived
    /// one, whose worktree is gone on purpose, and one on a disk that isn't
    /// connected (`GoneFolder`).
    package func pruneGone(exists: (String) -> Bool = { !GoneFolder.isGone($0) }) {
        let kept = records.filter { $0.isArchived || exists($0.worktree) }
        if kept.count != records.count { save(kept) }
    }

    private func save(_ list: [TaskRecord]) {
        records = list
        try? TaskRecordStore.write(list, to: file)
    }
}

/// The tasks as a board (ERA-N1): one row a worktree — a task's record,
/// or a linked worktree New Task didn't make — in the column its state
/// puts it: needs you, working, in review, open, no tab, done. Pure.
package enum TaskBoard {
    package enum Column: Int, CaseIterable, Sendable, Comparable {
        case needsYou, working, review, open, noTab, done, archived

        package var title: String {
            switch self {
            case .needsYou: "Needs You"
            case .working: "Working"
            case .review: "In Review"
            case .open: "Open"
            case .noTab: "No Tab"
            case .done: "Done"
            case .archived: "Archived"
            }
        }

        package static func < (a: Column, b: Column) -> Bool { a.rawValue < b.rawValue }
    }

    /// A tab as the board needs it: where it works and what it says.
    package struct TabFacts: Equatable, Sendable {
        package var id: UUID
        package var directory: String
        package var mark: TabActivity.Mark
        package var working: Bool

        package init(id: UUID, directory: String, mark: TabActivity.Mark = .none, working: Bool = false) {
            self.id = id
            self.directory = directory
            self.mark = mark
            self.working = working
        }
    }

    /// A linked worktree as the window's list has it.
    package struct WorktreeFacts: Equatable, Sendable {
        package var path: String
        package var branch: String?
        package var pullRequest: TaskRecord.PullRequestRef?

        package init(path: String, branch: String?, pullRequest: TaskRecord.PullRequestRef? = nil) {
            self.path = path
            self.branch = branch
            self.pullRequest = pullRequest
        }
    }

    package struct Row: Identifiable, Equatable, Sendable {
        package var id: String { worktree }
        package var worktree: String
        package var branch: String
        /// The task's first line, else the branch.
        package var title: String
        package var task: String
        package var agent: Agent?
        /// The tab working in it — the most urgent one where several do.
        package var tab: UUID?
        package var tabs: Int
        package var pullRequest: TaskRecord.PullRequestRef?
        package var column: Column
        /// The record it comes from; nil for a worktree made by hand.
        package var record: TaskRecord?
    }

    /// Which column: what a tab in it says first (it waits, it failed, it
    /// works), then its pull request (merged or closed is done, open or a
    /// draft in review), then whether a tab is open at all.
    package static func column(tab: TabFacts?, pullRequest: TaskRecord.PullRequestRef?) -> Column {
        if let tab, tab.mark == .waiting || tab.mark == .failed { return .needsYou }
        if tab?.working == true { return .working }
        switch pullRequest?.state {
        case .merged?, .closed?: return .done
        case .open?, .draft?: return .review
        case nil: break
        }
        return tab == nil ? .noTab : .open
    }

    /// Every row: the records, and the linked worktrees listed without one
    /// (`worktrees`, the window's repository's). Each tab counts for the
    /// worktree it works in. Ordered by column, then newest first.
    package static func rows(records: [TaskRecord], worktrees: [WorktreeFacts], tabs: [TabFacts]) -> [Row] {
        var listed = records.filter { !$0.isArchived }.map(\.worktree)
        for worktree in worktrees where !listed.contains(worktree.path) { listed.append(worktree.path) }
        var byWorktree: [String: [TabFacts]] = [:]
        for tab in tabs {
            guard let path = TaskRecord.worktree(containing: tab.directory, among: listed) else { continue }
            byWorktree[path, default: []].append(tab)
        }
        func lead(_ tabs: [TabFacts]) -> TabFacts? {
            tabs.max { a, b in (a.mark, a.working ? 1 : 0) < (b.mark, b.working ? 1 : 0) }
        }
        var rows: [(Row, Date)] = []
        for record in records {
            // Archived (#61): no worktree, so no tab; Restore puts it back.
            if record.isArchived {
                rows.append(
                    (
                        Row(
                            worktree: record.worktree, branch: record.branch, title: record.title, task: record.task, agent: record.agent, tab: nil,
                            tabs: 0, pullRequest: record.pullRequest, column: .archived, record: record), record.created
                    ))
                continue
            }
            let tabs = byWorktree[record.worktree] ?? []
            let live = worktrees.first { $0.path == record.worktree }?.pullRequest
            let pr = live ?? record.pullRequest
            let tab = lead(tabs)
            rows.append(
                (
                    Row(
                        worktree: record.worktree, branch: record.branch, title: record.title, task: record.task, agent: record.agent, tab: tab?.id,
                        tabs: tabs.count, pullRequest: pr, column: column(tab: tab, pullRequest: pr), record: record), record.created
                ))
        }
        for worktree in worktrees where !records.contains(where: { $0.worktree == worktree.path }) {
            let tabs = byWorktree[worktree.path] ?? []
            let tab = lead(tabs)
            let branch = worktree.branch ?? (worktree.path as NSString).lastPathComponent
            rows.append(
                (
                    Row(
                        worktree: worktree.path, branch: branch, title: branch, task: "", agent: nil, tab: tab?.id, tabs: tabs.count,
                        pullRequest: worktree.pullRequest, column: column(tab: tab, pullRequest: worktree.pullRequest), record: nil), .distantPast
                ))
        }
        return rows.sorted { ($0.0.column, $1.1) < ($1.0.column, $0.1) }.map(\.0)
    }
}
