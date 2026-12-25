import AppKit

// MARK: Quit When Agents Finish (QuitWait, QuitWhenDone)

extension TerminalWindowController {
    /// Every window's agents as a quit sees them. A tab closed with its
    /// programs still in their grace isn't among them: a quit ends it.
    package static func quitFacts(_ controllers: [TerminalWindowController] = WindowList.controllers) -> QuitWhenDone.Facts {
        var facts = QuitWhenDone.Facts()
        for controller in controllers {
            for tab in controller.store.tabs {
                guard let kind = controller.quitKind(of: tab) else { continue }
                let name = (tab.askableAgent?.agent ?? tab.agent)?.name ?? "An agent"
                let agent = QuitWhenDone.Agent(id: tab.id, name: name, tab: tab.title)
                switch kind {
                case .turn: facts.turns.append(agent)
                case .asking: facts.asking.append(agent)
                case .silent: facts.silent.append(agent)
                }
            }
        }
        return facts
    }

    package enum QuitKind { case turn, asking, silent }

    /// What `tab`'s agent does, for the wait; nil when none does anything a
    /// quit would cut off. A turn is `AgentTurnAwake`'s, or its hooks' where
    /// the pane never sent progress (an interrupted turn ends its progress,
    /// but no hook says so). A waiting mark alone is no question — an agent
    /// whose turn ended waits for you too: hooks say which, else the screen.
    package func quitKind(of tab: Tab) -> QuitKind? {
        if tab.terraformAsk != nil || tab.activity.fromMCP { return .asking }
        let panes = tab.terminals
        let hooks = panes.map { (pane: $0, hook: agentHook(ofPane: $0)) }
        if hooks.contains(where: { $0.hook?.phase == .asking }) || tab.screenAsk != nil { return .asking }
        let hasAgent = tab.askableAgent != nil
        if AgentTurnAwake.isTurn(isWorking: tab.activity.isWorking, mark: tab.activity.mark, hasAgent: hasAgent) { return .turn }
        let progressed = panes.contains { agentScreenPanes[$0.processTag]?.progressed == true }
        if !progressed, hooks.contains(where: { $0.hook?.phase == .working }) { return .turn }
        guard let agent = tab.askableAgent else { return nil }
        let hooked = agentHook(ofPane: agent.pane) != nil
        if tab.activity.mark == .waiting, !hooked, AgentScreenCheck.question(in: agent.pane.visibleText ?? "") != nil { return .asking }
        // Claude Code reports each turn's progress itself; another that
        // hasn't said a word can't be waited for.
        if agent.agent != .claude, !hooked, !progressed, agent.pane.needsConfirmClose { return .silent }
        return nil
    }

    /// Prompts waiting in the panes' queues, over every window.
    package static func queuedPrompts() -> Int {
        WindowList.controllers.reduce(0) { sum, controller in
            sum + controller.store.tabs.flatMap(\.terminals).reduce(0) { $0 + controller.blocks(of: $1).promptQueue.count }
        }
    }

    /// Each name in `unsavedNames` with how far its edits went: what the
    /// end of the wait compares.
    package func unsavedMarks(everyWindow: Bool) -> [String: Int] {
        var marks: [String: Int] = [:]
        for name in unsavedNames(everyWindow: everyWindow) { marks[name] = settingsPage.draft?.hashValue ?? 0 }
        for buffer in editor?.buffers ?? [] where marks[buffer.name] != nil { marks[buffer.name] = buffer.version }
        for resource in KubernetesModel.shared.resourceBuffers.edited where marks[resource.buffer.name] != nil {
            marks[resource.buffer.name] = resource.buffer.version
        }
        return marks
    }
}
