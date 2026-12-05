import AppKit

/// The roots panel by keyboard (TF-U1): `TerraformPanelKey`'s keys, each
/// the card's own verb on the root the keyboard stands on.
extension TerminalWindowController {
    @discardableResult
    package func terraformPanelKey(_ key: TerraformPanelKey) -> Bool {
        let panel = terraformPanel
        switch key {
        case .up: panel.moveKey(by: -1)
        case .down: panel.moveKey(by: 1)
        case .open: panel.toggleKeyCard()
        case .help: presentTerraformPanelKeys()
        case .menu:
            // The card's menu, the right click's; greyed as the card's are.
            let entries = panel.keyCard.map {
                TerraformRootMenu.entries($0, actions: terraformPanelActions, initializing: TerraformWorktreeSetup.shared.isInitializing($0.folder))
            }
            guard let entries else { return sidebarRowMenu(nil) }
            if let recorder = sidebarMenuRecorder { return recorder(RowMenuEntry.titles(entries)) }
            let menu = RowMenuEntry.menu(entries)
            if let anchor = panel.keyAnchor.view, anchor.window != nil {
                menu.popUp(positioning: nil, at: NSPoint(x: 24, y: anchor.bounds.maxY), in: anchor)
            } else {
                return sidebarRowMenu(entries)
            }
        default:
            guard let card = panel.keyCard else {
                NSSound.beep()
                return true
            }
            // New Task's init writes this root's .terraform now: the card's buttons are greyed too.
            if key.runsInRoot, TerraformWorktreeSetup.shared.isInitializing(card.folder) {
                NSSound.beep()
                return true
            }
            panel.keyPath = card.path
            let actions = terraformPanelActions
            switch key {
            case .plan: actions.plan(card)
            case .validate: actions.validate(card)
            case .initialize:
                // Its init keeps the lock file: a root that needs one is refused, as its button is.
                guard !card.facts.needsInit else {
                    NSSound.beep()
                    return true
                }
                actions.initialize(card)
            case .terminal: actions.openTerminal(card)
            case .workspace: actions.chooseWorkspace(card)
            case .state: actions.showState(card)
            case .drift: actions.checkDrift(card)
            case .test: actions.test(card)
            case .askWhy:
                guard let run = terraformRunToAskAbout(card) else {
                    NSSound.beep()
                    return true
                }
                askWhy(run: run)
            case .up, .down, .open, .help, .menu: break
            }
        }
        return true
    }

    /// The root's last plan or init that failed or met a lock — what its
    /// plan view offers Ask Why on; nil when neither did.
    package func terraformRunToAskAbout(_ card: TerraformRootCard) -> TerraformPlanRun? {
        let checkout = terraformPanel.checkout ?? card.folder
        let runs = [TerraformPlanRun.Kind.plan, .initialize].compactMap { TerraformRunRegistry.shared.latest(checkout: checkout, root: card.path, kind: $0) }
        return runs.first { run in
            if case .failed = run.phase { return true }
            return run.lock != nil
        }
    }

    /// `?`: the roots panel's keys.
    package func presentTerraformPanelKeys() {
        let rows = TerraformPanelKey.allCases.map { KeySheetRow(key: $0.keys, title: $0.title) } + [KeySheetRow(key: "Esc", title: "Back to the terminal")]
        presentKeySheet(title: "Keys in Terraform's roots", groups: [KeySheetGroup(title: KeySheet.listGroup, rows: rows)], identifier: "keysHere.terraform")
    }
}
