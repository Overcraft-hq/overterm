import Foundation

/// The agent tools that act on what the person watches beside the
/// terminal — the browser's page actions, a browser tab closed, the
/// simulator's taps, keys, addresses and terminations — asked before they
/// run (MCP-N10's follow-up). Before, they ran unasked, kept to
/// `browser.agentHosts` and the booted simulator; those guards stay, and
/// the question comes on top of them.
///
/// The question is every MCP write's (`MCPApprovals`: the pane's sheet,
/// else the Inbox's card, naming the tab and agent), with four answers:
/// **Allow** — this call; **Allow for This Session** — this tool from this
/// pane until Overterm quits or the pane closes (memory only); **Always
/// Allow** — this tool from any pane, kept in `agents.alwaysAllowedTools`,
/// a security setting (held when edited outside the page, in its
/// history); **Deny**. Granted per tool, so the second click asks nothing.
///
/// One question a tool a pane: a call made while that tool's question is
/// open in the same pane waits for its answer — Deny or no answer ends it
/// too, a session or always grant lets it through, Allow (that call only)
/// asks it next. Calls of other tools don't wait: each tool's question is
/// its own (one shows as the sheet, the others as Inbox cards). Unanswered
/// in `MCPApprovals.timeout`, the call ends as every asked write does —
/// nothing done, the agent told — and nothing is remembered.
///
/// Only an agent's call is asked: one that comes through the bridge, with
/// the pane it came from (`MCPAsker.pane`). There is no other way in.
@MainActor
package final class AgentToolGate {
    package static let shared = AgentToolGate()

    /// The setting Always Allow writes.
    package nonisolated static let settingKey = "agents.alwaysAllowedTools"

    /// The tools asked, in the order Settings and the docs name them.
    package nonisolated static let tools: [String] = [
        "browser_navigate", "browser_click", "browser_type", "browser_press", "browser_evaluate", "browser_back", "browser_reload", "browser_tab_new",
        "browser_scroll", "browser_hover", "browser_select", "browser_dialog", "browser_tab_close",
        "sim_terminate", "sim_open_url", "sim_tap", "sim_type",
        "disk_trash",
    ]

    package nonisolated static func asks(_ name: String) -> Bool { tools.contains(name) }

    /// The asked tools that put their question themselves, once they know
    /// what it is about (`disk_trash`: the folders and what they free, after
    /// Move to Trash's checks): the bridge doesn't ask before calling them.
    /// Each calls `check` with its `detail` before it acts.
    package nonisolated static let asksItself: Set<String> = ["disk_trash"]

    /// The buttons, as the sheet and the card say them.
    package nonisolated static let allowOnce = "Allow"
    package nonisolated static let allowSession = "Allow for This Session"
    package nonisolated static let alwaysAllow = "Always Allow"
    package nonisolated static let deny = "Deny"

    package enum Choice: Equatable, Sendable {
        case once
        case session
        case always
    }

    /// How a call got through.
    package enum Pass: Equatable, Sendable {
        /// Asked now, and answered so.
        case asked(Choice)
        /// Not asked: a grant made earlier — `.session` or `.always`.
        case granted(Choice)

        /// As the page's Agent tab says it.
        package var words: String {
            switch self {
            case .asked(.once): "allowed once"
            case .asked(.session): "allowed for this session"
            case .asked(.always): "always allowed"
            case .granted(.always): "always allowed in Settings"
            case .granted: "allowed for this session earlier"
            }
        }
    }

    /// Each pane's tools allowed until Overterm quits, by its tag. Memory only.
    package private(set) var sessionGrants: [String: Set<String>] = [:]
    /// Calls waiting on a question open for the same tool in the same pane.
    private var open: [String: [CheckedContinuation<Result<Choice?, Error>, Never>]] = [:]
    /// How many questions this gate has put (a test's count).
    package private(set) var questionsAsked = 0
    /// How a question is asked: `MCPApprovals` (nil: declined), a test's stand-in.
    package var ask: @MainActor (WriteConfirmation) async throws -> String? = { try await MCPApprovals.shared.ask($0) }

    package init() {}

    /// Forgets the session's grants (a scenario's start, a test's).
    package func reset() {
        sessionGrants = [:]
        questionsAsked = 0
    }

    /// A closed pane's grants go with it.
    package func forget(pane: String) { sessionGrants[pane] = nil }

    /// The tools Always Allow has let through, as the setting holds them
    /// now: only the asked tools' names (`SettingSpec.allowedItems` drops
    /// any other, said on the page), and while an outside edit is held,
    /// the list before it.
    package static func alwaysAllowed(in settings: Settings) -> Set<String> {
        Set(settings.agentAlwaysAllowedTools).intersection(tools)
    }

    /// What the agent reads when the person said no.
    package nonisolated static func declined(_ tool: String) -> String {
        "The person declined \(tool) in Overterm: nothing was done. Don't call it again for this unless the person asks you to — say what you wanted to do instead."
    }

    /// Asks before `tool` runs for `pane`'s agent, unless a grant covers
    /// it; how it got through, nil for a call that isn't asked (another
    /// tool, or no pane). Throws a tool result the agent reads when the
    /// person denies it, and `MCPApprovals`' when nobody answered in time.
    @discardableResult
    package func check(_ tool: String, arguments: [String: Any], pane: String?, settings: Settings, place: String? = nil, detail: String? = nil) async throws -> Pass? {
        guard Self.asks(tool), let pane else { return nil }
        let key = pane + "\u{0}" + tool
        while true {
            if Self.alwaysAllowed(in: settings).contains(tool) { return .granted(.always) }
            if sessionGrants[pane]?.contains(tool) == true { return .granted(.session) }
            if open[key] != nil {
                // One question a tool a pane: this call waits on the one open.
                switch await withCheckedContinuation({ open[key, default: []].append($0) }) {
                case .failure(let error): throw error
                case .success(nil): throw BrowserMCP.ToolError.result(message: Self.declined(tool))
                // That answer was the other call's alone (Allow), or a grant the loop now finds.
                case .success: continue
                }
            }
            open[key] = []
            questionsAsked += 1
            let result: Result<Choice?, Error>
            do {
                let typed = try await ask(Self.question(tool: tool, arguments: arguments, place: place, detail: detail))
                result = .success(typed.map(Self.choice))
            } catch {
                result = .failure(error)
            }
            if case .success(let choice?) = result { grant(choice, tool: tool, pane: pane, settings: settings) }
            for waiting in open.removeValue(forKey: key) ?? [] { waiting.resume(returning: result) }
            switch result {
            case .failure(let error): throw error
            case .success(nil): throw BrowserMCP.ToolError.result(message: Self.declined(tool))
            case .success(let choice?): return .asked(choice)
            }
        }
    }

    /// The button pressed, from what `MCPApprovals` gave back: the first
    /// button's "" (no name is typed here), else the choice's title.
    package nonisolated static func choice(_ typed: String) -> Choice {
        switch typed {
        case allowSession: .session
        case alwaysAllow: .always
        default: .once
        }
    }

    private func grant(_ choice: Choice, tool: String, pane: String, settings: Settings) {
        switch choice {
        case .once: return
        case .session: sessionGrants[pane, default: []].insert(tool)
        case .always:
            // The session's too: a file that doesn't parse can't take it, and the call still goes.
            sessionGrants[pane, default: []].insert(tool)
            var list = settings.agentAlwaysAllowedTools.filter(Self.asks)
            guard !list.contains(tool) else { return }
            list.append(tool)
            settings.set(Self.settingKey, .list(list), by: .toolQuestion)
        }
    }

    // MARK: The question

    /// The question for `tool` (pure): what the agent wants to do, where,
    /// and what each answer means.
    package static func question(tool: String, arguments: [String: Any], place: String?, detail given: String? = nil) -> WriteConfirmation {
        let what = given ?? action(tool: tool, arguments: arguments)
        let detail = [
            "\(tool): \(what)" + (place.map { "\non \($0)" } ?? ""),
            "\(allowOnce): this call only. \(allowSession): every \(tool) from this pane's agent until Overterm quits. \(alwaysAllow): every \(tool) from any agent, kept in Settings ▸ Agents (\(settingKey)) until you remove it.",
        ].joined(separator: "\n\n")
        var confirmation = WriteConfirmation(title: "Let the agent \(doing(tool))?", detail: detail, button: allowOnce, cancel: deny)
        confirmation.choices = [allowSession, alwaysAllow]
        return confirmation
    }

    /// Whether `tool` from `pane` would be asked now — no grant covers it.
    package func wouldAsk(_ tool: String, pane: String, settings: Settings) -> Bool {
        Self.asks(tool) && !Self.alwaysAllowed(in: settings).contains(tool) && sessionGrants[pane]?.contains(tool) != true
    }

    /// What the tool does, in the question's title.
    package nonisolated static func doing(_ tool: String) -> String {
        switch tool {
        case "browser_navigate": "open a page in the browser"
        case "browser_click": "click on the page"
        case "browser_type": "type into the page"
        case "browser_press": "press a key on the page"
        case "browser_evaluate": "run JavaScript in the page"
        case "browser_back": "go back on the page"
        case "browser_reload": "reload the page"
        case "browser_tab_new": "open a browser tab"
        case "browser_scroll": "scroll the page"
        case "browser_hover": "hover over the page"
        case "browser_select": "choose in the page's list"
        case "browser_dialog": "answer the page's dialog"
        case "browser_tab_close": "close a browser tab"
        case "sim_terminate": "terminate an app on the simulator"
        case "sim_open_url": "open an address on the simulator"
        case "sim_tap": "tap the simulator"
        case "sim_type": "type into the simulator"
        case "disk_trash": "move folders of its checkout to the Trash"
        default: "use \(tool)"
        }
    }

    /// The call's arguments as a person reads them, every text scrubbed
    /// and cut: the browser's as its Agent tab says them.
    package static func action(tool: String, arguments: [String: Any]) -> String {
        func string(_ key: String) -> String { arguments[key] as? String ?? "" }
        func number(_ key: String) -> String { (arguments[key] as? NSNumber).map { String(format: "%.2f", $0.doubleValue) } ?? "?" }
        switch tool {
        case "sim_terminate": return "terminate " + BrowserAgentActions.shown(string("bundle_id"))
        case "sim_open_url": return "open " + BrowserAgentActions.shown(URL(string: string("url")).map(AgentHosts.shown) ?? string("url"))
        case "sim_tap": return "tap at x \(number("x")), y \(number("y"))"
        case "sim_type": return "type " + BrowserAgentActions.typed(string("text"), into: nil)
        default: return BrowserAgentActions.describe(tool: tool, arguments: arguments, target: nil)
        }
    }
}

extension SettingsWriter {
    /// An agent tool's question, answered Always Allow.
    package static let toolQuestion = SettingsWriter("an agent tool's question (Always Allow)")
}
