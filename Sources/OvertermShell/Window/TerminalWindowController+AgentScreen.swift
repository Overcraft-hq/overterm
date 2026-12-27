import AppKit

/// A pane as the screen check last saw it (`AgentScreenCheck`).
package struct AgentScreenPane {
    /// The agent in its foreground, as last read, and when.
    package var agent: Agent?
    package var readAt: Date = .distantPast
    /// It sent a notification or progress since its last command began.
    package var signalled = false
    /// It sent a turn's progress: its turns' ends will be seen too.
    package var progressed = false
    /// What its screen asked at the last read.
    package var question: String?
    /// Its screen's letters at the last read (`AgentQuiet.digest`), when
    /// they last changed, and whether its agent said it works there.
    package var digest: Int?
    package var screenChangedAt: Date?
    package var workingOnScreen = false
}

// MARK: Waiting for you, read off the screen (AgentScreenCheck)

extension TerminalWindowController {
    package func startAgentScreenCheck() {
        guard agentScreenLoop == nil else { return }
        agentScreenLoop = Task { @MainActor [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: AgentScreenCheck.interval)
                await self?.agentScreenRound()
            }
        }
    }

    /// A pane's own signal: it says when it wants you, so its screen
    /// isn't read. A command finishing starts it over (another program
    /// may run there next).
    package func noteAttentionSignal(_ event: TerminalEvent, from pane: TerminalView?) {
        guard let pane else { return }
        switch event {
        case .notification, .progress(true, _, _):
            agentScreenPanes[pane.processTag, default: AgentScreenPane()].signalled = true
            // Its screen isn't read any more: what it said there is stale.
            agentScreenPanes[pane.processTag]?.workingOnScreen = false
            if case .progress = event { agentScreenPanes[pane.processTag]?.progressed = true }
        case .commandFinished:
            agentScreenPanes[pane.processTag] = nil
            forgetAgentHook(pane.processTag)
        default:
            break
        }
    }

    /// One round: which panes to look at, their agents read off the main
    /// thread where not known lately, the screens of those with one read
    /// here and parsed off it; the tabs marked, or their marks taken back.
    package func agentScreenRound(now: Date = Date()) async {
        guard !agentScreenInFlight else { return }
        agentScreenInFlight = true
        defer { agentScreenInFlight = false }

        struct Look: Sendable {
            var tag: String
            var login: pid_t
            var recheck: Bool
            var screen: String?
            /// A contained pane's agent: in the container, out of this Mac's tree.
            var contained: AgentContainerPane?
        }
        var looks: [Look] = []
        var tabOf: [String: Tab] = [:]
        var live: Set<String> = []
        for tab in store.tabs {
            let visible = isVisible(tab)
            for pane in tab.terminals {
                let tag = pane.processTag
                live.insert(tag)
                let state = agentScreenPanes[tag] ?? AgentScreenPane()
                let running = tab.agent != nil || blocks(of: pane).ledger.running != nil
                guard tab.terraformAsk == nil,
                    AgentScreenCheck.looks(running: running, signalled: state.signalled, visible: visible, standing: tab.screenAsk != nil),
                    let login = SurfaceProcesses.shared.loginPID(of: pane)
                else { continue }
                tabOf[tag] = tab
                let recheck = now.timeIntervalSince(state.readAt) >= AgentScreenCheck.agentRecheck
                // The screen only where an agent was found: a long build's isn't read.
                let screen = !recheck && state.agent != nil ? pane.visibleText : nil
                var contained: AgentContainerPane?
                if case .contained(let box) = pane.sandbox { contained = box }
                looks.append(Look(tag: tag, login: login, recheck: recheck, screen: screen, contained: contained))
            }
        }
        agentScreenPanes = agentScreenPanes.filter { live.contains($0.key) }
        agentHookPanes = agentHookPanes.filter { live.contains($0.key) }
        let asked = looks
        let found: [(tag: String, agent: Agent??, question: String?, digest: Int?, working: Bool)] = await withCheckedContinuation {
            continuation in
            DispatchQueue.global(qos: .utility).async {
                let inspector = ProcessInspector()
                continuation.resume(
                    returning: asked.map { look in
                        let agent: Agent?? =
                            look.recheck
                            ? .some(
                                Self.foregroundAgent(login: look.login, tag: look.tag, inspector: inspector)
                                    ?? look.contained.flatMap { $0.foregroundAgent(names: Self.foregroundNames(login: look.login, tag: look.tag, inspector: inspector)) })
                            : .none
                        return (
                            look.tag, agent, look.screen.flatMap(AgentScreenCheck.question(in:)), look.screen.map(AgentQuiet.digest),
                            look.screen.map(AgentQuiet.workingOnScreen) ?? false
                        )
                    })
            }
        }
        var touched: Set<Tab.ID> = []
        for item in found {
            guard let tab = tabOf[item.tag] else { continue }
            var state = agentScreenPanes[item.tag] ?? AgentScreenPane()
            if let agent = item.agent {
                state.agent = agent
                state.readAt = now
                // No agent there any more: nothing it asked stands.
                if agent == nil { state.workingOnScreen = false }
                if agent == nil, state.question != nil {
                    state.question = nil
                    touched.insert(tab.id)
                }
            } else {
                state.question = item.question
                touched.insert(tab.id)
                // The same read, for a quiet agent (AGT-N8): no read of its own.
                if let digest = item.digest {
                    if state.digest != digest { state.screenChangedAt = now }
                    state.digest = digest
                    state.workingOnScreen = item.working
                }
            }
            agentScreenPanes[item.tag] = state
        }
        for tab in store.tabs where touched.contains(tab.id) {
            // Its panes in order: the first one's question that stands.
            var question: String?
            for pane in tab.terminals where question == nil {
                question = agentScreenPanes[pane.processTag]?.question
                // The Inbox reads and answers the pane that asks.
                if question != nil { tab.askingPane = pane }
            }
            markScreenAsk(question, on: tab)
        }
        checkQuietAgents(now: now)
        // A turn's end settled since the last hook: the queues looked at again.
        drainPromptQueues(now: now)
    }

    /// The agent in a pane's foreground process group, if any: a lookup in
    /// the census (`ProcessInspector.slice`, one tick at most), never a
    /// walk of its own. Blocking: call off the main thread.
    package nonisolated static func foregroundAgent(login: pid_t, tag: String? = nil, inspector: ProcessInspector) -> Agent? {
        guard let (slice, snapshot) = inspector.slice(root: login, tag: tag) else { return nil }
        return foregroundAgent(in: slice, snapshot: snapshot)
    }

    /// The names of the processes in a pane's foreground group: a contained
    /// pane's is the `docker` that execs into its container. Blocking.
    package nonisolated static func foregroundNames(login: pid_t, tag: String? = nil, inspector: ProcessInspector) -> [String] {
        guard let (slice, snapshot) = inspector.slice(root: login, tag: tag) else { return [] }
        return foregroundNames(in: slice, snapshot: snapshot)
    }

    /// The same over a slice. Pure.
    package nonisolated static func foregroundNames(in slice: ActivityPaneSlice, snapshot: ActivitySnapshot) -> [String] {
        let members = ProcessInspector.running(slice.tree, in: snapshot)
        var foreground: pid_t?
        for identity in [slice.login].compactMap({ $0 }) + members where foreground == nil {
            if let group = snapshot.table.process(identity)?.terminalGroup, group > 0 { foreground = group }
        }
        guard let foreground else { return [] }
        var names: [String] = []
        for identity in members {
            guard let process = snapshot.table.process(identity), process.group == foreground else { continue }
            names.append(snapshot.name(of: identity) ?? process.shortName)
        }
        return names
    }

    /// The same over a pane's slice of a snapshot: the terminal's
    /// foreground group as the census read it (the `login`'s, else its
    /// tree's), and of its running members the first that is an agent
    /// (`Agent.of`). Pure.
    package nonisolated static func foregroundAgent(in slice: ActivityPaneSlice, snapshot: ActivitySnapshot) -> Agent? {
        let members = ProcessInspector.running(slice.tree, in: snapshot)
        var foreground: pid_t?
        for identity in [slice.login].compactMap({ $0 }) + members where foreground == nil {
            if let group = snapshot.table.process(identity)?.terminalGroup, group > 0 { foreground = group }
        }
        guard let foreground else { return nil }
        for identity in members {
            guard let process = snapshot.table.process(identity), process.group == foreground else { continue }
            let facts = snapshot.facts[identity]
            let name = snapshot.name(of: identity) ?? process.shortName
            if let agent = Agent.of(name: name, argv: facts?.argvAgent, command: facts?.command ?? "") { return agent }
        }
        return nil
    }

    /// `tab`'s question, or none now: marked waiting while you are
    /// elsewhere (and told), the mark taken back when it goes.
    package func markScreenAsk(_ question: String?, on tab: Tab) {
        guard tab.screenAsk != question else { return }
        tab.screenAsk = question
        if let question {
            if tab.activity.agentAsked(AgentPrompt.masked(question), visible: isVisible(tab)) {
                notifyUnlessHeld(tab)  // T1 too
            }
        } else if tab.activity.agentAnswered() {
            AttentionNotifier.withdraw(tab: tab)
        }
        updateAttentionBadge()
    }
}
