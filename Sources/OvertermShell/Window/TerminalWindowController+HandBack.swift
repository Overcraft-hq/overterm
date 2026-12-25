import AppKit

/// Work an agent hands back to the person (MCP-N3, `request_action`):
/// one tool with a closed list of kinds — a Terraform root's init, its
/// plan, freeing a port, stopping what agents left running. It asks as an
/// MCP write is asked (`MCPApprovals`: the Inbox's card, the tab marked,
/// the asker named, the pane's sheet when its window is in front), with
/// words Overterm makes from the kind and the checked arguments
/// (`AgentHandBack`) — never the agent's. Its button opens that page's own
/// flow (Init…, Plan, Free :N, Left Behind), where the person presses the
/// real button with every check it has; nothing runs from the card.
@MainActor
package enum AgentHandBackMCP {
    package static let names = ["request_action"]

    package static func handles(_ name: String) -> Bool { names.contains(name) }

    package static let instructions =
        "Handing work back (Overterm): when a tool refuses something only the person may do — a production Terraform plan, a root's init, freeing a port someone else's process holds, stopping what agents left running — request_action puts a card in their Inbox that opens that page's own button for them. The card's words are Overterm's: pass only the kind and its root or port. It returns once they open it or say Not Now."

    package static let tools: [[String: Any]] = [
        [
            "name": "request_action",
            "description":
                "Hands an action only the person may take back to them as an Inbox card that opens Overterm's own page for it: terraform_init (root), terraform_plan (root — production roots are the person's), free_port (port), stop_left_behind (what agents' runs left running in your tab). Waits until they open it or say Not Now (up to 10 minutes); at most two waiting per pane.",
            "inputSchema": [
                "type": "object",
                "properties": [
                    "kind": ["type": "string", "enum": AgentHandBack.Kind.allCases.map(\.rawValue)] as [String: Any],
                    "root": ["type": "string", "description": "terraform_init and terraform_plan: the root's path in your checkout, as tf_roots lists it."],
                    "port": ["type": "integer", "minimum": 1, "maximum": 65535, "description": "free_port: the TCP port."] as [String: Any],
                ] as [String: Any],
                "required": ["kind"],
            ] as [String: Any],
        ]
    ]

    /// Sets the provider, after the coordination tools' (`OvertermFeatures.install`).
    package nonisolated static func install() {
        BrowserMCP.featuresStorage.append(
            BrowserMCP.Provider(
                handles: { handles($0) }, enabled: { $0.agentCoordination },
                unavailable: "Handing work back to the person is off — Settings ▸ Agents.",
                tools: { tools }, instructions: { _ in instructions },
                call: { name, arguments, context in try await call(name, arguments, pane: context.pane) },
                said: { AgentText.scrub($0.localizedDescription) }))
    }

    package static func call(_ name: String, _ arguments: [String: Any], pane: String?) async throws -> [String: Any] {
        guard names.contains(name) else { throw BrowserMCP.ToolError(message: "Unknown tool: \(name).") }
        let parsed: (kind: AgentHandBack.Kind, root: String?, port: Int?)
        switch AgentHandBack.parse(arguments) {
        case .success(let value): parsed = value
        case .failure(let error): throw BrowserMCP.ToolError(message: error.message)
        }
        guard let pane, let tab = tabOfPane(pane) else {
            return BrowserMCP.errorResult("request_action answers for the Overterm pane you run in, and this call came from a pane no window has.")
        }
        // Each call holds its place from here to its answer (`reserved`): two at once can't pass the cap together.
        guard reserved[pane, default: 0] < AgentHandBack.perPane else {
            return BrowserMCP.errorResult(AgentHandBack.tooMany)
        }
        reserved[pane, default: 0] += 1
        defer { reserved[pane, default: 1] -= 1 }
        let handBack: AgentHandBack
        switch try await made(parsed, pane: pane, tab: tab) {
        case .success(let made): handBack = made
        case .failure(let refusal): return BrowserMCP.errorResult(refusal.message)
        }
        let confirmation = WriteConfirmation(
            title: handBack.title, scope: handBack.scope, production: handBack.production, detail: handBack.detail, button: handBack.button,
            cancel: AgentHandBack.notNowButton, critical: handBack.production)
        switch await ask(confirmation, pane, handBack) {
        case .allowed:
            // Read again at the press: the pane may have moved windows, the root changed.
            if let refusal = await opener(handBack, pane) { return BrowserMCP.errorResult(refusal) }
            return BrowserMCP.textResult(handBack.opened)
        case .declined: return BrowserMCP.textResult(AgentHandBack.notNow)
        case .timedOut: return BrowserMCP.errorResult(MCPApprovals.timedOutMessage)
        case .closed: return BrowserMCP.errorResult(MCPApprovals.closedMessage)
        }
    }

    /// The tab a pane is in — the windows answer; a test's stand-in.
    package static var tabOfPane: (String) -> Tab? = { TerminalWindowController.locate(pane: $0)?.1 }
    /// How a hand-back is asked: `MCPApprovals`, a test's stand-in.
    package static var ask: (WriteConfirmation, String, AgentHandBack) async -> MCPApprovals.Outcome = { confirmation, pane, handBack in
        await MCPApprovals.shared.request(confirmation, pane: pane, handBack: handBack)
    }
    /// What the card's button opens (`open`), a test's stand-in.
    package static var opener: (AgentHandBack, String) async -> String? = { await open($0, pane: $1) }

    /// Hand-backs asked and not answered yet, by pane: from the check to the answer.
    private static var reserved: [String: Int] = [:]

    struct Refusal: Error { let message: String }

    /// The card's facts, checked: a Terraform root Overterm finds in the
    /// pane's checkout (its name and class as the panel says them), a port,
    /// the tab's checkout.
    private static func made(
        _ parsed: (kind: AgentHandBack.Kind, root: String?, port: Int?), pane: String, tab: Tab
    ) async throws -> Result<AgentHandBack, Refusal> {
        let checkout = await TerminalWindowController.paneCheckout(pane) ?? tab.checkoutSource?.root
        switch parsed.kind {
        case .terraformInit, .terraformPlan:
            guard Settings.shared.terraformEnabled else { return .failure(Refusal(message: "Terraform is off in Overterm (Settings ▸ Terraform).")) }
            guard let checkout else { return .failure(Refusal(message: "Your pane works in no checkout Overterm knows.")) }
            let card = try await TerraformMCP.card(parsed.root.map { ["root": $0] } ?? [:], in: checkout, tool: parsed.kind.rawValue)
            return .success(
                AgentHandBack(
                    kind: parsed.kind, root: card.path, rootLabel: "\(card.name) · \(card.rootClass.title)", production: card.isProduction,
                    checkout: checkout.lastPathComponent, checkoutPath: checkout.standardizedFileURL.path))
        case .freePort:
            guard Settings.shared.activityEnabled else { return .failure(Refusal(message: "Activity is off in Overterm (Settings ▸ Activity).")) }
            return .success(AgentHandBack(kind: .freePort, port: parsed.port))
        case .stopLeftBehind:
            guard Settings.shared.activityEnabled else { return .failure(Refusal(message: "Activity is off in Overterm (Settings ▸ Activity).")) }
            return .success(AgentHandBack(kind: .stopLeftBehind, checkout: checkout?.lastPathComponent))
        }
    }

    /// The page's own flow, in the pane's window: what the person presses
    /// next is that page's button. Nil when it opened, else why not.
    package static func open(_ handBack: AgentHandBack, pane: String) async -> String? {
        guard let (controller, tab) = TerminalWindowController.locate(pane: pane) else { return "Your pane closed before the person opened it." }
        controller.window?.makeKeyAndOrderFront(nil)
        switch handBack.kind {
        case .terraformInit, .terraformPlan:
            guard Settings.shared.terraformEnabled else { return "Terraform was turned off in Overterm before the person opened it." }
            guard let checkout = await TerminalWindowController.paneCheckout(pane) ?? tab.checkoutSource?.root else {
                return "Your pane works in no checkout Overterm knows."
            }
            // The card named one checkout: never its root's namesake in another.
            guard handBack.checkoutPath == nil || handBack.checkoutPath == checkout.standardizedFileURL.path else {
                return "Your pane moved to another checkout while the card waited: nothing was opened. Ask again from there."
            }
            let card: TerraformRootCard
            do {
                card = try await TerraformMCP.card(["root": handBack.root ?? ""], in: checkout, tool: handBack.kind.rawValue)
            } catch let error as BrowserMCP.ToolError {
                return error.message
            } catch {
                return error.localizedDescription
            }
            controller.showTerraformHandBack(card, tab: tab, checkout: checkout, plan: handBack.kind == .terraformPlan)
        case .freePort:
            guard Settings.shared.activityEnabled else { return "Activity was turned off in Overterm before the person opened it." }
            controller.showActivityPage(.listening)
            controller.activityPage.free(port: handBack.port ?? 0)
        case .stopLeftBehind:
            guard Settings.shared.activityEnabled else { return "Activity was turned off in Overterm before the person opened it." }
            controller.showLeftBehind(of: tab.id)
        }
        return nil
    }
}

extension TerminalWindowController {
    /// A Terraform hand-back opened. A plan: the pane's tab selected and
    /// the panel open on the root's card, where the person presses Plan —
    /// the card's press never starts one, even where Plan asks nothing.
    /// An init: Init…'s fetch list, which always asks before it runs.
    package func showTerraformHandBack(_ card: TerraformRootCard, tab: Tab, checkout: URL, plan: Bool) {
        guard plan else { return initTerraformRoot(card, checkout: checkout) }
        store.select(tab)
        showTerraformPanel(nil)
        terraformPanel.selectedPath = card.path
        terraformPanel.keyPath = card.path
    }
}
