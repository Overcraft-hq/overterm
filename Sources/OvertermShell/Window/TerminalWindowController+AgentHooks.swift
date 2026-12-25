import AppKit

// MARK: An agent's own hooks, as data (ERA-G2, AgentHooks)

extension TerminalWindowController {
    /// This window hears the hooks of the panes it holds.
    package func listenToAgentHooks() {
        BrowserBridge.shared.hookReceivers[ObjectIdentifier(self)] = { [weak self] tag, event in
            self?.receiveAgentHook(tag: tag, event: event) ?? false
        }
    }

    /// A pane's agent's hook: its state moved on, the tab marked waiting
    /// with what it asks while you are elsewhere, the mark taken back once
    /// it moves on. False when no pane of this window has `tag`.
    @discardableResult
    package func receiveAgentHook(tag: String, event: AgentHooks.Event, now: Date = Date()) -> Bool {
        guard let tab = store.liveTabs.first(where: { $0.terminals.contains { $0.processTag == tag } }),
            let pane = tab.terminals.first(where: { $0.processTag == tag })
        else { return false }
        // What its sandbox refused (stage 2): said on the pane, nothing else moves.
        if case .refused(let tool, let line) = event {
            if case .sandboxed = pane.sandbox {
                blocks(of: pane).noteSandboxRefusal(AgentSandbox.Refusal(command: tool.detail ?? tool.name, line: line, at: now))
            }
            return true
        }
        let state = AgentHookPane.after(agentHookPanes[tag], event, now: now)
        agentHookPanes[tag] = state
        // It speaks for itself: its screen isn't read for a question.
        agentScreenPanes[tag, default: AgentScreenPane()].signalled = true
        let agent = tab.resume(of: pane)?.agent ?? tab.agent ?? .claude
        switch state.phase {
        case .asking:
            tab.askingPane = pane
            if tab.activity.hookAsked(state.askText(agent: agent.name), visible: isVisible(tab)) {
                tab.marked(by: pane)
                notifyUnlessHeld(tab)
            }
        case .working, .idle:
            if tab.activity.hookAnswered() { AttentionNotifier.withdraw(tab: tab) }
        }
        updateAttentionBadge()
        agentHookChanged?(tab, pane, state)
        promptQueuesAfterHook()
        return true
    }

    /// What the hooks of the pane that asks in `tab` last said.
    package func agentHook(of tab: Tab) -> AgentHookPane? { agentHookPanes[tab.askingTerminal.processTag] }

    /// What `pane`'s agent's hooks last said; nil when they never said
    /// anything (another agent, hooks off, an agent started by hand) —
    /// then nothing is known for certain, and the screen is the fallback.
    package func agentHook(ofPane pane: TerminalView) -> AgentHookPane? { agentHookPanes[pane.processTag] }

    /// A pane's command ended (its agent exited) or the pane went: what its
    /// hooks said no longer stands.
    package func forgetAgentHook(_ tag: String) {
        agentHookPanes[tag] = nil
        // Its queue was for that agent: kept, but paused — never sent to
        // whatever is started there next unless resumed by hand.
        for tab in store.liveTabs {
            for pane in tab.terminals where pane.processTag == tag {
                let blocks = blocks(of: pane)
                blocks.clearSandboxRefusal()
                guard !blocks.promptQueue.isEmpty else { continue }
                blocks.promptQueue.paused = true
                blocks.promptQueueHold = .paused
            }
        }
    }
}
