import SwiftUI

/// What New Task's Create asks for.
package struct NewTaskRequest {
    package var branch: String
    package var base: String
    /// nil: a plain shell.
    package var agent: Agent?
    /// A preset's arguments, after Settings ▸ Agents' (GIT-N10).
    package var arguments: String = ""
    /// A permission mode for this task, over Settings ▸ Agents' (ERA-N6);
    /// nil: Settings'.
    package var permissionMode: String?
    /// The task's Isolation (`AgentSandbox`, Decision Y15): the agent's own
    /// sandbox, offered only for an agent that takes one.
    package var isolation: AgentIsolation = .none
    /// Its container's network, when Isolation is Container.
    package var containerNetwork: AgentContainerNetwork = .open
    package var startStack: Bool = false
    /// The context to pin the tab to.
    package var kubeContext: String?
    /// Where that context stood in this sheet's offer.
    package var kubeOrigin: [URL?]?
    /// What the agent is to do.
    package var task: String = ""
    /// The repository's setup.
    package var setup = TaskSetup()
    /// The layout to open beside it.
    package var layout: SavedLayout?
    /// The preset the fields came from, if one was picked: its setup is
    /// the preset's, not kept as the repository's.
    package var preset: String?
    /// Try with… (ERA-N9): two or three agents, each on a sibling branch;
    /// empty for one task.
    package var agents: [Agent] = []
    /// Clone Dependencies: the repository's dependency folders cloned into
    /// the worktree (`TaskDependencyClone`).
    package var cloneDependencies = false
}

/// The New Task sheet: branch, base, and what to start in it.
package struct NewTaskView: View {
    package let repo: URL
    package let defaultBase: String
    /// Settings ▸ Agents: what to start, and where the worktree goes.
    package let defaultAgent: Agent?
    package let location: Settings.WorktreeLocation
    /// The repository's compose file, when Docker is on and it has one:
    /// the new worktree's stack can be started with it.
    package var composeFile: String?
    /// The contexts the task's tab may be pinned to (Terminal in this
    /// context, 3.11), read as the sheet opens; nil with Kubernetes off.
    package var kubernetes: (() async -> KubeTaskPin.Offer)?
    /// The repository's setup as kept (`TaskSetupStore`): what the fields
    /// start with; what they say at Create is kept for the next task.
    package var setup = TaskSetup()
    /// Where each agent's CLI is, as a new tab's shell would find it
    /// (`AgentFinder`), read as the sheet opens: one it wouldn't find is
    /// marked, and isn't what the sheet starts with.
    package var agents: [Agent: AgentFinder.Result] = [:]
    /// The saved layouts (TERM-N2): one picked opens beside the task's tab,
    /// in the worktree.
    package var layouts: [SavedLayout] = []
    /// The repository's presets (GIT-N10), and the one the sheet opens
    /// with (⌘K's New Task: <name>).
    package var presets: [TaskPreset] = []
    package var initialPreset: String?
    /// What an agent proposed (`task_start`): the fields start with it, and
    /// the sheet says whose it is. Nil: the person's own New Task.
    package var proposal: NewTaskProposal?
    /// The branch's note in the vault, as the agent's first prompt — its
    /// Brief section, else its text (NOTE-N1); nil when it has none.
    package var branchNoteBrief: ((String) async -> String?)?
    /// The repository is a macOS project (`AgentSandbox.isMacOSProject`):
    /// a sandboxed agent's builds and tests run outside, asked (Y12).
    package var macOSProject = false
    /// What Docker says of a container for the task (`AgentContainerOffer`),
    /// asked as the sheet opens; nil: never offered.
    package var container: (() async -> AgentContainerOffer.Docker)?
    /// The container's image, named in its notes.
    package var containerImage = ""
    /// Build Image…: `docker build` in a tab behind the sheet.
    package var onBuildImage: () -> Void = {}
    /// Saves a preset; the repository's presets, or why it wasn't saved.
    package var onSavePreset: (TaskPreset) -> Result<[TaskPreset], TaskPresetStore.Problem> = { _ in .success([]) }
    /// Forgets a preset; the repository's presets.
    package var onDeletePreset: (String) -> [TaskPreset] = { _ in [] }
    /// Returns an error message to show, or nil when the task was created.
    package let onCreate: (NewTaskRequest) async -> String?
    package let onCancel: () -> Void

    @State private var branch = ""
    @State private var base = ""
    @State private var agent: Agent?
    @State private var error: String?
    @State private var working = false
    @State private var startStack = false
    @State private var offer: KubeTaskPin.Offer?
    @State private var pin: String?
    @State private var task = ""
    @State private var layout: String?
    @State private var copyField = ""
    @State private var setupCommand = ""
    @State private var showsSetup = false
    @State private var runCommand = ""
    @State private var archiveCommand = ""
    @State private var portsOn = false
    @State private var portSize = TaskPorts.defaultSize
    @State private var portVariables = ""
    /// The repository's branches, read once as the sheet opens (From's menu,
    /// and whether Branch exists).
    @State private var localBranches: [String] = []
    @State private var remoteBranches: [String] = []
    /// Whether From names a commit; nil while it is read.
    @State private var baseResolves: Bool?
    /// How far From is behind its upstream, as last fetched (GIT-G12).
    @State private var behind: TaskFields.Behind?
    @State private var fetching = false
    @State private var presetList: [TaskPreset] = []
    /// The preset the fields came from; nil: none.
    @State private var preset: String?
    @State private var presetNotes: [String] = []
    @State private var arguments = ""
    /// nil: Settings ▸ Agents' mode for the agent.
    @State private var permissionMode: String?
    @State private var isolation: AgentIsolation = .none
    @State private var containerNetwork: AgentContainerNetwork = .open
    /// Docker's answer; nil while it is asked.
    @State private var docker: AgentContainerOffer.Docker?
    @State private var buildStarted = false
    @State private var savingPreset = false
    @State private var presetName = ""
    @State private var presetError: String?
    /// What the branch's note offers as the task, while Branch names one.
    @State private var noteBrief: String?
    /// Try with… (ERA-N9): several agents, a sibling worktree each.
    @State private var trying = false
    @State private var tried: [Agent] = []
    @State private var cloneDependencies = Settings.shared.cloneDependencies
    /// The end of a proposal's text has been on screen.
    @State private var readToEnd = false

    private var branchNote: (text: String, isProblem: Bool)? { TaskFields.branchNote(branch, local: Set(localBranches)) }
    private var branchExists: Bool { localBranches.contains(branch.trimmingCharacters(in: .whitespaces)) }
    private var baseNote: (text: String, isProblem: Bool)? {
        TaskFields.baseNote(base, resolves: baseResolves, branchExists: branchExists)
    }
    private var blocked: Bool {
        branchNote?.isProblem == true || baseNote?.isProblem == true || (trying && (AgentComparison.problem(tried) != nil || branchExists)) || holdsCreate
    }
    /// A proposal's own text waits to be read to its end.
    private var holdsCreate: Bool { proposal?.holdsCreate(text: task, startsAgent: taskAgent != nil, readToEnd: readToEnd) == true }
    /// The Isolation `agent` starts with: none, but for a sandboxed agent's proposal.
    private func startingIsolation(_ agent: Agent?) -> AgentIsolation {
        proposal?.startingIsolation(offered: agent.map(AgentSandbox.offered) ?? false) ?? .none
    }
    /// The task would run less kept in than the agent that proposed it.
    private var weakerNote: String? {
        guard let proposal else { return nil }
        if trying {
            return proposal.weakerNote(requestedIsolation, conflict: tried.contains { !AgentSandbox.offered($0) })
        }
        guard let agent else { return nil }
        return proposal.weakerNote(
            requestedIsolation, conflict: requestedIsolation == .sandbox && AgentSandbox.conflict(agent, arguments: sandboxArguments(agent)) != nil)
    }
    /// The agent the fields are for: Try with…'s first, else Start's.
    private var taskAgent: Agent? { trying ? tried.first : agent }

    package var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("New Task").font(.headline)
            Text("A worktree on its own branch, with a tab in it.")
                .font(.callout)
                .foregroundStyle(.secondary)
            if let proposal {
                Label {
                    Text(verbatim: proposal.note).fixedSize(horizontal: false, vertical: true)
                } icon: {
                    Image(systemName: "arrow.triangle.branch").accessibilityHidden(true)
                }
                .font(.callout)
                .padding(8)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(RoundedRectangle(cornerRadius: 6).fill(Color.accentColor.opacity(0.12)))
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("newTask.proposal")
            }

            if !presetList.isEmpty {
                Form {
                    Picker("Preset", selection: Binding(get: { preset }, set: { pick($0) })) {
                        Text("None").tag(String?.none)
                        ForEach(presetList) { Text(verbatim: $0.name).tag(String?.some($0.name)) }
                    }
                    .help("Your saved settings for a kind of task in this repository: picking one fills the fields below")
                    .accessibilityIdentifier("newTask.preset")
                    ForEach(presetNotes, id: \.self) { fieldNote(($0, false)) }
                }
            }

            Form {
                TextField("Branch", text: $branch, prompt: Text("feat/something"))
                    .help("A new branch for the task, or an existing one to check out as it is")
                    .accessibilityIdentifier("newTask.branch")
                if let note = branchNote { fieldNote(note) }
                HStack(spacing: 4) {
                    TextField("From", text: $base, prompt: Text("main"))
                        .help("Where the new branch starts: a branch, a remote branch, a tag or a commit")
                        .accessibilityIdentifier("newTask.from")
                    Menu {
                        if !localBranches.isEmpty {
                            Section("Branches") { ForEach(localBranches.prefix(30), id: \.self) { name in Button(name) { base = name } } }
                        }
                        if !remoteBranches.isEmpty {
                            Section("Remote branches") { ForEach(remoteBranches.prefix(30), id: \.self) { name in Button(name) { base = name } } }
                        }
                    } label: {
                        Image(systemName: "chevron.up.chevron.down")
                    }
                    .menuStyle(.borderlessButton)
                    .fixedSize()
                    .disabled(localBranches.isEmpty && remoteBranches.isEmpty)
                    .help("Pick a branch to start from")
                }
                .disabled(branchExists)
                if let note = baseNote { fieldNote(note) }
                if !branchExists, let behind, let note = TaskFields.behindNote(behind) {
                    // Said, never fetched for: Fetch is a press, or start from the upstream.
                    HStack(spacing: 8) {
                        fieldNote((note, false)).accessibilityIdentifier("newTask.behind")
                        Button(fetching ? "Fetching…" : "Fetch") { fetch(behind) }.controlSize(.small).disabled(fetching)
                        Button("Use \(behind.upstream)" as String) { base = behind.upstream }.controlSize(.small)
                    }
                }
                if !trying {
                    Picker("Start", selection: $agent) {
                        ForEach(Agent.allCases) { Text(verbatim: Self.pickerTitle($0, agents[$0])).tag(Agent?.some($0)) }
                        Text("Shell only").tag(Agent?.none)
                    }
                    .onChange(of: agent) {
                        permissionMode = nil
                        isolation = startingIsolation(agent)
                    }
                }
                // ERA-N9: the same task to two or three agents, side by side.
                Toggle("Try with several agents", isOn: $trying)
                    .help("Two or three agents get the same task, each in a worktree of its own on a sibling branch from the same base, all in one group; then compare them and keep one")
                    .accessibilityIdentifier("newTask.tryWith")
                if trying {
                    HStack(spacing: 10) {
                        ForEach(Agent.allCases) { candidate in
                            Toggle(Self.pickerTitle(candidate, agents[candidate]), isOn: tryBinding(candidate)).toggleStyle(.checkbox)
                        }
                    }
                    fieldNote(tryNote)
                    // Stage 2: the siblings sandboxed too, each as its own launch takes it.
                    let boxed = tried.filter(AgentSandbox.offered)
                    if !boxed.isEmpty {
                        Picker("Isolation", selection: $isolation) {
                            ForEach([AgentIsolation.none, .sandbox]) { Text(verbatim: $0.label).tag($0) }
                        }
                        .help("Each agent's own sandbox, for these tasks only; an agent without one says so on its pane." as String)
                        .accessibilityIdentifier("newTask.tryIsolation")
                        if isolation == .sandbox {
                            let without = tried.filter { !AgentSandbox.offered($0) }
                            if !without.isEmpty {
                                fieldNote(
                                    (without.map { "\($0.productName): " + AgentSandbox.whyNot($0) }.joined(separator: "; ") + ".", false))
                            }
                            if macOSProject { fieldNote((AgentSandbox.buildsNote + ".", false)) }
                        }
                    }
                }
                if !trying, let agent {
                    TextField("Arguments", text: $arguments, prompt: Text(agent.argumentsPlaceholder))
                        .help("Added after Settings ▸ Agents’ arguments for \(agent.name), for this task only" as String)
                        .accessibilityIdentifier("newTask.arguments")
                    // ERA-N6: how it asks, picked — no mode that skips every permission.
                    if let settings = Settings.shared.permissionMode(for: agent) {
                        Picker("Permissions", selection: $permissionMode) {
                            Text(verbatim: "As in Settings — \(settings.label)").tag(String?.none)
                            ForEach(agent.permissionModes) { Text(verbatim: $0.label).tag(String?.some($0.value)) }
                        }
                        .help("How \(agent.name) asks before acting, for this task only. No mode that skips every permission is offered." as String)
                        .accessibilityIdentifier("newTask.permissionMode")
                    } else if let note = agent.permissionModeNote {
                        fieldNote((note, false))
                    }
                    // Y13/Y15: one Isolation choice, offered where the launch takes it.
                    let boxed = containerOffer(agent)
                    if AgentSandbox.offered(agent) || boxed.isOffered {
                        Picker("Isolation", selection: $isolation) {
                            ForEach(AgentContainerOffer.choices(sandbox: AgentSandbox.offered(agent), container: boxed)) {
                                Text(verbatim: $0.label).tag($0)
                            }
                        }
                        .help(
                            "\(agent.productName)'s own sandbox, for this task only: its shell commands write only in the worktree, temp and the repository's shared .git (never its config, hooks or info); ~/.ssh, ~/.aws, ~/.kube and the other worktrees can't be read; Docker's socket and SSH's agent out of reach. Its pane says so."
                                as String
                        )
                        .accessibilityIdentifier("newTask.isolation")
                        if isolation == .sandbox {
                            fieldNote((AgentSandbox.networkNote(agent, loopback: Settings.shared.agentSandboxLoopback) + ".", false))
                            if let flag = AgentSandbox.conflict(agent, arguments: sandboxArguments(agent)) {
                                fieldNote((AgentSandbox.conflictNote(agent, flag: flag) + ".", true)).accessibilityIdentifier("newTask.isolationConflict")
                            }
                            if macOSProject { fieldNote((AgentSandbox.buildsNote + ".", false)).accessibilityIdentifier("newTask.isolationBuilds") }
                        }
                        if isolation == .container, case .offered(let built) = boxed {
                            Picker("Network", selection: $containerNetwork) {
                                ForEach(AgentContainerNetwork.allCases) { Text(verbatim: $0.label).tag($0) }
                            }
                            .help(
                                "Where the container may reach. Overterm's bridge is reached in all three; Settings ▸ Agents says which a new one starts with and which hosts are allowed."
                                    as String
                            )
                            .accessibilityIdentifier("newTask.containerNetwork")
                            ForEach(
                                AgentContainerOffer.notes(
                                    imageBuilt: built || buildStarted, image: containerImage,
                                    hasTask: !task.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, hasPin: pin != nil, network: containerNetwork,
                                    agent: agent), id: \.self
                            ) { fieldNote(($0 + ".", false)) }
                            if !built {
                                Button(buildStarted ? "Building in a Tab…" : "Build Image…") {
                                    buildStarted = true
                                    onBuildImage()
                                }
                                .controlSize(.small)
                                .disabled(buildStarted)
                                .help("Runs docker build of Overterm's Dockerfile in a tab behind this sheet; Create once it has finished" as String)
                                .accessibilityIdentifier("newTask.buildImage")
                            }
                        }
                    } else {
                        fieldNote(("Isolation: " + AgentSandbox.whyNot(agent) + ".", false))
                    }
                    if container != nil, case .unavailable(let why) = boxed {
                        fieldNote(("Container: " + why + ".", false)).accessibilityIdentifier("newTask.containerWhyNot")
                    }
                }
                if let weakerNote { fieldNote((weakerNote, true)).accessibilityIdentifier("newTask.weaker") }
                if let agent = taskAgent {
                    // GIT-G11: what it is to do, typed into it once it is up.
                    if let proposal {
                        LabeledContent("Task") {
                            ProposedTaskText(text: $task) { readToEnd = true }
                                .frame(height: ProposedTaskText.height)
                                // The label beside its first line, as the fields' are.
                                .alignmentGuide(.firstTextBaseline) { _ in 20 }
                        }
                        fieldNote(
                            (
                                holdsCreate
                                    ? "\(proposal.by)’s words. Scroll to the end to create the task."
                                    : task == proposal.text ? "\(proposal.by)’s words, sent to \(agent.name) as they are." : "Changed by you.", false
                            )
                        )
                        .accessibilityIdentifier("newTask.words")
                    } else {
                        TextField(
                            "Task", text: $task,
                            prompt: Text(verbatim: trying ? "What each agent should do — sent when it starts" : "What \(agent.name) should do — sent when it starts"),
                            axis: .vertical
                        )
                        .lineLimit(3...8)
                        .help("Typed into \(trying ? "each agent" : agent.name) once it is ready, then Return. Leave it empty to start \(trying ? "them" : agent.name) as before." as String)
                        .accessibilityIdentifier("newTask.task")
                    }
                    if let noteBrief, noteBrief != task {
                        HStack(spacing: 6) {
                            Image(systemName: "note.text").foregroundStyle(.secondary)
                            Text("This branch has a note.").font(.caption).foregroundStyle(.secondary)
                            Button("Start from the Branch Note") { task = noteBrief }
                                .controlSize(.small)
                                .help("Puts the note’s Brief section — or the whole note, without its title — in Task, to edit before it is sent")
                                .accessibilityIdentifier("newTask.fromBranchNote")
                        }
                    }
                }
                if let composeFile, !trying {
                    Toggle("Start its compose stack (\(composeFile))" as String, isOn: $startStack)
                        .help("docker compose up -d in the new worktree, in a tab, beside the other worktrees' stacks. A port another one holds is offered elsewhere first.")
                }
                if let offer, !offer.choices.isEmpty || offer.note != nil {
                    Picker("Kubernetes", selection: $pin) {
                        Text("Your current context").tag(String?.none)
                        ForEach(offer.choices) { Text(verbatim: "⎈ " + $0.title).tag(String?.some($0.context)) }
                    }
                    .help("The tab's plain kubectl, helm and k9s go to this context — the agent's too. Your current context stays as it is.")
                    if let note = offer.note {
                        Text(verbatim: note).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                    }
                }
            }

            if !trying {
                Toggle("Clone dependencies from \(repo.lastPathComponent)" as String, isOn: $cloneDependencies)
                    .help(
                        "node_modules, .venv, Pods… — the folders Disk's rules call dependencies and git ignores — cloned into the new worktree on APFS: no space taken until they change. Never a copy, never over a folder it has, never across volumes."
                    )
                    .accessibilityIdentifier("newTask.cloneDependencies")
            }

            if !layouts.isEmpty, !trying {
                Form {
                    Picker("Layout", selection: $layout) {
                        Text("Just the task’s tab").tag(String?.none)
                        ForEach(layouts) { Text(verbatim: "\($0.name) — \($0.summary)").tag(String?.some($0.name)) }
                    }
                    .help("A saved layout’s tabs and panes, opened in the new worktree beside the task’s tab, all in one group")
                    .accessibilityIdentifier("newTask.layout")
                }
            }

            // D-7 (a): kept in Overterm's folder for this repository, never in it.
            DisclosureGroup("Setup for \(repo.lastPathComponent)" as String, isExpanded: $showsSetup) {
                Form {
                    TextField("Copy", text: $copyField, prompt: Text(".env, .env.local"))
                        .help("Untracked files of the repository copied into the new worktree — copied, never read. Only paths inside the repository.")
                        .accessibilityIdentifier("newTask.copy")
                    TextField("Then run", text: $setupCommand, prompt: Text("npm ci"))
                        .help("Typed in the task's tab before its agent starts, which starts only if this succeeds.")
                        .accessibilityIdentifier("newTask.setup")
                    TextField("Run", text: $runCommand, prompt: Text("npm run dev"))
                        .help("Typed in a new tab of a checkout by Run, from its tab's menu, its worktree's row and the command palette.")
                        .accessibilityIdentifier("newTask.run")
                    TextField("Archive", text: $archiveCommand, prompt: Text("docker compose down -v"))
                        .help("Typed in a tab of a checkout before Finish Task or Archive Task removes its worktree; a failure stops the removal unless you go on.")
                        .accessibilityIdentifier("newTask.archive")
                    Toggle("Give each new checkout its own ports", isOn: $portsOn)
                        .help(
                            "New Task reserves a block of ports for each new checkout; its tabs get PORT, the block's first, and the variables named below the next ones. Tools that read PORT start there instead of their default."
                        )
                        .accessibilityIdentifier("newTask.ports")
                    if portsOn {
                        Stepper(value: $portSize, in: TaskPorts.sizes) {
                            Text(verbatim: "\(portSize) ports a checkout")
                        }
                        TextField("Variables", text: $portVariables, prompt: Text("VITE_PORT, API_PORT"))
                            .help("Given the block's next ports after PORT, in this order")
                            .accessibilityIdentifier("newTask.portVariables")
                        if let problem = currentSetup.ports.problem { fieldNote((problem, true)) }
                    }
                }
                .padding(.top, 4)
                Text("Kept by Overterm for this repository, not in it.").font(.caption).foregroundStyle(.secondary)
            }

            presetSaving

            Text(branch.isEmpty ? " " : previewPath)
                .font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                .foregroundStyle(.secondary)
                .lineLimit(1)
                .truncationMode(.head)

            if let error {
                Text(error).font(.callout).foregroundStyle(.red).fixedSize(horizontal: false, vertical: true)
            }

            HStack {
                Spacer()
                Button("Cancel", role: .cancel, action: onCancel)
                    .keyboardShortcut(.cancelAction)
                Button(working ? "Creating…" : "Create") { create() }
                    .keyboardShortcut(.defaultAction)
                    .accessibilityIdentifier("newTask.create")
                    .disabled(branch.trimmingCharacters(in: .whitespaces).isEmpty || working || blocked)
            }
        }
        .padding(20)
        .frame(width: 440)
        .onAppear {
            base = defaultBase
            containerNetwork = Settings.shared.agentContainerNetwork
            agent = Self.startingAgent(defaultAgent, agents)
            copyField = setup.copy.joined(separator: ", ")
            setupCommand = setup.command
            runCommand = setup.run
            archiveCommand = setup.archive
            portsOn = setup.ports.enabled
            portSize = setup.ports.size
            portVariables = setup.ports.variables.joined(separator: ", ")
            showsSetup = !setup.isEmpty
            presetList = presets
            if let proposal {
                branch = proposal.branch
                agent = proposal.agent
                isolation = startingIsolation(proposal.agent)
                task = proposal.text
            }
            if let initialPreset, presets.contains(where: { $0.name == initialPreset }) { pick(initialPreset) }
        }
        .task {
            let refs = await TaskFields.refs(in: repo)
            localBranches = refs.local
            remoteBranches = refs.remote
        }
        .task(id: branch) {
            // A pause while typing, then the note's brief, if the vault has one.
            noteBrief = nil
            guard let branchNoteBrief else { return }
            try? await Task.sleep(nanoseconds: 250_000_000)
            guard !Task.isCancelled else { return }
            let brief = await branchNoteBrief(branch)
            guard !Task.isCancelled else { return }
            noteBrief = brief
        }
        .task(id: base) {
            // A pause while typing, then git says whether it names a commit.
            baseResolves = nil
            try? await Task.sleep(nanoseconds: 250_000_000)
            guard !Task.isCancelled else { return }
            let resolved = await TaskFields.resolves(base, in: repo)
            guard !Task.isCancelled else { return }
            baseResolves = resolved
            let read = await TaskFields.behind(base, in: repo)
            guard !Task.isCancelled else { return }
            behind = read
        }
        .task {
            guard let container else { return }
            docker = await container()
        }
        .task {
            guard let kubernetes else { return }
            let read = await kubernetes()
            offer = read
            pin = read.suggested
            // A preset's context, now that the choices are known.
            if let picked = presetList.first(where: { $0.name == preset }), picked.kubeContext != nil {
                let applied = apply(picked)
                pin = applied.kubeContext ?? read.suggested
            }
        }
    }

    /// The setup as the fields say it: the copies and the command, the run
    /// and archive commands, the ports.
    private var currentSetup: TaskSetup {
        TaskSetup(
            copy: TaskSetup.paths(copyField), command: setupCommand.trimmingCharacters(in: .whitespaces),
            run: runCommand.trimmingCharacters(in: .whitespaces), archive: archiveCommand.trimmingCharacters(in: .whitespaces),
            ports: TaskPorts(enabled: portsOn, size: portSize, variables: TaskPorts.variables(portVariables)))
    }

    /// Where the worktree goes — Try with…'s first sibling's, "+ N more".
    private var previewPath: String {
        let siblings = trying ? AgentComparison.branches(branch, agents: tried).map(\.branch) : [branch]
        guard let first = siblings.first else { return " " }
        let path = TaskCreator.worktreePath(repo: repo, branch: first, location: location).path
        return siblings.count > 1 ? "\(path) + \(siblings.count - 1) more" : path
    }

    /// Under Try with…'s boxes: what is missing, else the branches made.
    private var tryNote: (text: String, isProblem: Bool) {
        if let problem = AgentComparison.problem(tried) { return (problem, true) }
        if branchExists { return ("Try with… makes new branches: pick a name no branch has.", true) }
        let names = AgentComparison.branches(branch.isEmpty ? "<branch>" : branch, agents: tried).map(\.branch)
        return ("Branches \(names.joined(separator: ", ")) from the same base, one worktree each, in one group.", false)
    }

    private func tryBinding(_ candidate: Agent) -> Binding<Bool> {
        Binding(
            get: { tried.contains(candidate) },
            set: { on in
                tried.removeAll { $0 == candidate }
                if on { tried.append(candidate) }
                tried.sort { a, b in Agent.allCases.firstIndex(of: a)! < Agent.allCases.firstIndex(of: b)! }
            })
    }

    /// The picker's row: the agent's name, "(not found)" when it is missing,
    /// a quiet "(not on PATH)" when found only off it. Pure.
    package nonisolated static func pickerTitle(_ agent: Agent, _ found: AgentFinder.Result?) -> String {
        guard let note = found?.pickerNote else { return agent.name }
        return "\(agent.name) (\(note))"
    }

    /// What the picker starts with: Settings ▸ Agents' agent, or Shell only
    /// when it is missing — found off the PATH (an alias's) starts as set. Pure.
    package nonisolated static func startingAgent(_ preferred: Agent?, _ agents: [Agent: AgentFinder.Result]) -> Agent? {
        guard let preferred, agents[preferred]?.isNotFound != true else { return nil }
        return preferred
    }

    /// What the launch's line would carry besides the sandbox: the mode's
    /// flags, Settings ▸ Agents' and this task's arguments.
    private func sandboxArguments(_ agent: Agent) -> String {
        [Settings.shared.launchArguments(for: agent, mode: permissionMode), TaskPreset.argumentsLine(arguments)].filter { !$0.isEmpty }
            .joined(separator: " ")
    }

    /// Whether the container is offered for `agent`'s task here, and why not.
    private func containerOffer(_ agent: Agent) -> AgentContainerOffer {
        guard container != nil else { return .unavailable("Docker is off in Settings ▸ Docker") }
        return AgentContainerOffer.offer(agent: agent, macOSProject: macOSProject, docker: docker)
    }

    private func fieldNote(_ note: (text: String, isProblem: Bool)) -> some View {
        Text(verbatim: note.text)
            .font(.caption)
            .foregroundStyle(note.isProblem ? Color.red : Color.secondary)
            .fixedSize(horizontal: false, vertical: true)
    }

    /// The upstream's remote fetched, as asked, then From read again.
    private func fetch(_ behind: TaskFields.Behind) {
        fetching = true
        Task { @MainActor in
            do {
                _ = try await Git.run(TaskFields.fetchArguments(behind), in: repo)
                self.behind = await TaskFields.behind(base, in: repo)
            } catch {
                self.error = "Couldn’t fetch \(behind.remote): \(error.localizedDescription)"
            }
            fetching = false
        }
    }

    /// Save as Preset…: the name, and the fields as they are.
    @ViewBuilder private var presetSaving: some View {
        if savingPreset {
            HStack(spacing: 8) {
                TextField("Preset name", text: $presetName, prompt: Text("Bug fix with Claude"))
                    .accessibilityIdentifier("newTask.presetName")
                    .onSubmit(savePreset)
                Button("Save") { savePreset() }.disabled(TaskPreset.nameProblem(presetName) != nil)
                Button("Cancel") {
                    savingPreset = false
                    presetError = nil
                }
            }
            Text(
                verbatim: presetError
                    ?? (presetList.contains { $0.name == presetName.trimmingCharacters(in: .whitespaces) }
                        ? "Replaces the preset of that name." : "Kept by Overterm for \(repo.lastPathComponent), not in it. Branch isn’t kept.")
            )
            .font(.caption)
            .foregroundStyle(presetError == nil ? Color.secondary : Color.red)
        } else {
            HStack(spacing: 8) {
                Button("Save as Preset…") {
                    presetName = preset ?? ""
                    presetError = nil
                    savingPreset = true
                }
                .help("Keeps these fields — all but Branch — under a name, for this repository; the command palette offers New Task: <name>")
                if let preset {
                    Button("Delete “\(preset)”" as String) { deletePreset(preset) }
                        .help("Forgets this preset")
                }
            }
            .controlSize(.small)
        }
    }

    /// The preset as the fields say now.
    private func currentPreset(named name: String) -> TaskPreset {
        TaskPreset(
            name: name, base: base.trimmingCharacters(in: .whitespaces), agent: agent, arguments: TaskPreset.argumentsLine(arguments),
            copy: TaskSetup.paths(copyField), setupCommand: setupCommand.trimmingCharacters(in: .whitespaces),
            startStack: composeFile != nil && startStack, kubeContext: pin, task: agent == nil ? "" : task, layout: layout)
    }

    private func savePreset() {
        let name = presetName.trimmingCharacters(in: .whitespaces)
        if let problem = TaskPreset.nameProblem(name) {
            presetError = problem
            return
        }
        if let problem = TaskSetup.commandProblem(setupCommand) {
            presetError = problem
            return
        }
        switch onSavePreset(currentPreset(named: name)) {
        case .success(let list):
            presetList = list
            preset = name
            presetNotes = []
            savingPreset = false
            presetError = nil
        case .failure(let problem):
            presetError = problem.message
        }
    }

    private func deletePreset(_ name: String) {
        presetList = onDeletePreset(name)
        preset = nil
        presetNotes = []
    }

    /// A preset picked: its fields filled in; None leaves them as they are.
    private func pick(_ name: String?) {
        preset = name
        presetNotes = []
        guard let picked = presetList.first(where: { $0.name == name }) else { return }
        let applied = apply(picked)
        base = applied.base
        agent = applied.agent
        arguments = applied.arguments
        copyField = applied.copyField
        setupCommand = applied.setupCommand
        startStack = applied.startStack
        if offer != nil { pin = applied.kubeContext }
        task = applied.task
        layout = applied.layout
        if !applied.copyField.isEmpty || !applied.setupCommand.isEmpty { showsSetup = true }
    }

    private func apply(_ picked: TaskPreset) -> TaskPreset.Applied {
        let applied = picked.applied(
            defaultBase: defaultBase, hasCompose: composeFile != nil, contexts: offer.map { $0.choices.map(\.context) },
            layouts: layouts.map(\.name))
        presetNotes = applied.notes
        return applied
    }

    /// The Isolation Create asks for: only one the picker offers now.
    private var requestedIsolation: AgentIsolation {
        if trying { return tried.contains(where: AgentSandbox.offered) && isolation == .sandbox ? .sandbox : .none }
        guard let agent else { return .none }
        return AgentContainerOffer.choices(sandbox: AgentSandbox.offered(agent), container: containerOffer(agent)).contains(isolation) ? isolation : .none
    }

    private func create() {
        working = true
        error = nil
        let branch = branch.trimmingCharacters(in: .whitespaces)
        let base = base.trimmingCharacters(in: .whitespaces)
        Task { @MainActor in
            let setup = currentSetup
            let picked = layouts.first { $0.name == layout }
            let from = base.isEmpty ? "HEAD" : base
            // A preset's {{branch}} and {{base}}, filled as typed text's are.
            // An agent's own words go as they were read: nothing filled in after.
            let filled = proposal != nil && preset == nil ? task : TaskPreset.fill(task, branch: branch, base: from)
            let text = taskAgent == nil ? "" : filled
            error = await onCreate(
                NewTaskRequest(
                    branch: branch, base: from, agent: taskAgent, arguments: trying || agent == nil ? "" : TaskPreset.argumentsLine(arguments),
                    permissionMode: trying || agent == nil ? nil : permissionMode,
                    isolation: requestedIsolation, containerNetwork: containerNetwork,
                    startStack: !trying && startStack, kubeContext: pin, kubeOrigin: offer?.choices.first { $0.context == pin }?.origin, task: text,
                    setup: setup, layout: trying ? nil : picked, preset: preset, agents: trying ? tried : [], cloneDependencies: !trying && cloneDependencies))
            working = false
        }
    }
}
