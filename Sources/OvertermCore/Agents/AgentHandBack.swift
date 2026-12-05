import Foundation

/// Work an agent hands back to the person (`request_action`, MCP-N3): one
/// of a closed list of things only the person may do — a Terraform root's
/// init, a Terraform plan (production's above all), freeing a port,
/// stopping what agents left running. Pure.
///
/// The card is the app's, never the agent's: its words are made from the
/// kind and the arguments as checked here (a root Overterm found, a port
/// number), and pressing it opens that page's own flow — the init's fetch
/// list, the plan's questions, the Free sheet, Left Behind — where the
/// person presses the real button with every check it has.
package struct AgentHandBack: Equatable, Sendable {
    package enum Kind: String, CaseIterable, Sendable {
        case terraformInit = "terraform_init"
        case terraformPlan = "terraform_plan"
        case freePort = "free_port"
        case stopLeftBehind = "stop_left_behind"
    }

    package let kind: Kind
    /// A Terraform root's path in the checkout ("" its top), as Overterm's
    /// panel lists it; nil for the other kinds.
    package var root: String?
    /// The root's name and class as the panel says them ("infra/prod ·
    /// PRODUCTION"); nil for the other kinds.
    package var rootLabel: String?
    package var production = false
    package var port: Int?
    /// The checkout's folder name, where it says more.
    package var checkout: String?
    /// The checkout the card names, whole: a Terraform root is opened in
    /// it alone, never in another the pane moved to while the card waited.
    package var checkoutPath: String?

    package init(kind: Kind, root: String? = nil, rootLabel: String? = nil, production: Bool = false, port: Int? = nil, checkout: String? = nil, checkoutPath: String? = nil) {
        self.kind = kind
        self.root = root
        self.rootLabel = rootLabel
        self.production = production
        self.port = port
        self.checkout = checkout
        self.checkoutPath = checkoutPath
    }

    /// Hand-backs waiting at most at once from one pane.
    package static let perPane = 2

    /// The kind and its arguments from a call, checked: a known kind, a
    /// root path for Terraform's (resolved later against the pane's
    /// checkout), a port from 1 to 65535 for `free_port`. Nothing else is
    /// taken — no text of the agent's reaches the card.
    package static func parse(_ arguments: [String: Any]) -> Result<(kind: Kind, root: String?, port: Int?), ParseError> {
        guard let raw = arguments["kind"] as? String, let kind = Kind(rawValue: raw) else {
            return .failure(ParseError("request_action's kind is one of: " + Kind.allCases.map(\.rawValue).joined(separator: ", ") + "."))
        }
        let known: Set<String> = ["kind", "root", "port"]
        if let extra = arguments.keys.first(where: { !known.contains($0) }) {
            return .failure(ParseError("request_action takes kind, root and port only — not “\(extra)”: the card's words are Overterm's."))
        }
        switch kind {
        case .terraformInit, .terraformPlan:
            // Without a root, the checkout's only one (`TerraformMCP.card` says when there are more).
            let root = arguments["root"] as? String
            guard arguments["root"] == nil || root != nil else {
                return .failure(ParseError("\(kind.rawValue)'s root is the root's path in your checkout, as tf_roots lists it."))
            }
            guard arguments["port"] == nil else { return .failure(ParseError("\(kind.rawValue) takes no port.")) }
            return .success((kind, root, nil))
        case .freePort:
            let port = (arguments["port"] as? Int) ?? (arguments["port"] as? Double).flatMap { Int(exactly: $0) }
            guard let port, (1...65535).contains(port) else { return .failure(ParseError("free_port needs “port”: a number from 1 to 65535.")) }
            guard arguments["root"] == nil else { return .failure(ParseError("free_port takes no root.")) }
            return .success((kind, nil, port))
        case .stopLeftBehind:
            guard arguments["root"] == nil, arguments["port"] == nil else { return .failure(ParseError("stop_left_behind takes no root or port.")) }
            return .success((kind, nil, nil))
        }
    }

    package struct ParseError: Error, Equatable {
        package let message: String
        package init(_ message: String) { self.message = message }
    }

    /// The card's title.
    package var title: String {
        switch kind {
        case .terraformInit: "An agent asks you to init a Terraform root"
        case .terraformPlan: production ? "An agent asks you to plan a production Terraform root" : "An agent asks you to plan a Terraform root"
        case .freePort: "An agent asks you to free port \(port ?? 0)"
        case .stopLeftBehind: "An agent asks you to stop what was left running"
        }
    }

    /// What the card names it is about: the root, or the checkout.
    package var scope: String? {
        switch kind {
        case .terraformInit, .terraformPlan: rootLabel.map { (production ? "PRODUCTION · " : "") + $0 + (checkout.map { " — \($0)" } ?? "") }
        case .freePort: nil
        case .stopLeftBehind: checkout
        }
    }

    /// What pressing it does — always the page's own flow, never the act.
    package var detail: String {
        switch kind {
        case .terraformInit:
            "Opens Init… for this root: Overterm shows what init will fetch, and you press Init yourself. Nothing runs from this card."
        case .terraformPlan:
            "Opens this root in the Terraform panel, where you press Plan yourself"
                + (production ? " — production's first plan is asked, as always" : "") + ". Nothing runs from this card."
        case .freePort:
            "Opens Activity's Free :\(port ?? 0): who holds it is read again, the sheet says what letting it go stops, and you press it. Nothing is stopped from this card."
        case .stopLeftBehind:
            "Opens Activity's Left Behind for this tab: you see what agents' runs left running and choose what to stop. Nothing is stopped from this card."
        }
    }

    /// The card's button.
    package var button: String {
        switch kind {
        case .terraformInit: "Open Init…"
        case .terraformPlan: "Open Root"
        case .freePort: "Open Free :\(port ?? 0)…"
        case .stopLeftBehind: "Open Left Behind"
        }
    }

    /// What the agent reads back.
    package var opened: String {
        switch kind {
        case .terraformInit: "The person opened Init for \(rootLabel ?? "the root"). Whether they run it is theirs; tf_roots will say once it's initialized."
        case .terraformPlan:
            "The person opened \(rootLabel ?? "the root") in the Terraform panel. Whether they plan it is theirs; if they do, tf_run_status lists the run."
        case .freePort: "The person opened Free :\(port ?? 0). Whether they free it is theirs; port_holder says who holds it now."
        case .stopLeftBehind: "The person opened Left Behind. What they stop is theirs; proc_left_behind says what still runs."
        }
    }
    /// The card's other button.
    package static let notNowButton = "Not Now"
    package static let notNow = "The person chose Not Now: nothing was opened. Don't ask again for the same thing in this turn."
    package static let tooMany = "This pane already has \(perPane) requests waiting for the person: wait for an answer before handing back more."
}
