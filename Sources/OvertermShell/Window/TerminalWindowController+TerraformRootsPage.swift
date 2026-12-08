import AppKit
import Combine
import SwiftUI

// MARK: The Terraform page: every open checkout's roots (TF-N9; analysis 6.1, stage 3)

extension TerminalWindowController {
    /// The page, as the window wires it: a page over the body like
    /// Docker's, read only while it is the page on screen in a window that shows.
    package func terraformWorkspacePage() -> WorkspacePage {
        var page = WorkspacePage(.terraform)
        page.makeView = { [weak self] in
            guard let self, let theme = self.theme else { return nil }
            return NSHostingView(
                rootView: TerraformRootsPageView(page: self.terraformPage, theme: theme, focusList: { [weak self] in self?.focusPageList(.terraform) }))
        }
        // The emitted value: `showingOverlay` isn't set yet.
        page.visibilityChanged = { [weak self] visible in self?.updateTerraformPageVisibility(showing: visible) }
        page.closed = { [weak self] in self?.terraformPage.close() }
        page.hasList = true
        page.press = { [weak self] characters in self?.terraformPage.press(characters) ?? false }
        page.occlusionChanged = { [weak self] in self?.updateTerraformPageVisibility() }
        page.windowClosing = { [weak self] in self?.terraformPage.close() }
        return page
    }

    package func wireTerraformPage() {
        declarePage(terraformWorkspacePage())
        terraformPage.openCheckouts = { [weak self] in self?.terraformOpenCheckouts() ?? [] }
        var actions = TerraformRootsPageActions()
        // What shows in the right slot needs the body: the page steps aside.
        actions.plan = { [weak self] card, checkout in
            self?.hideOverlay(focus: false)
            self?.planTerraformRoot(card, checkout: checkout)
        }
        actions.checkDrift = { [weak self] card, checkout in
            self?.hideOverlay(focus: false)
            self?.checkTerraformDrift(card, checkout: checkout)
        }
        actions.initialize = { [weak self] card, checkout in
            self?.hideOverlay(focus: false)
            self?.initTerraformRoot(card, checkout: checkout)
        }
        actions.showState = { [weak self] card, checkout in
            self?.hideOverlay(focus: false)
            self?.showTerraformState(card, checkout: checkout)
        }
        actions.openTerminal = { [weak self] card in self?.openTerraformTerminal(card) }
        actions.showInPanel = { [weak self] card, checkout in self?.showTerraformRootInPanel(card, checkout: checkout) }
        actions.showPlan = { [weak self] run in
            self?.hideOverlay(focus: false)
            self?.showTerraformPlan(run)
        }
        actions.showApply = { [weak self] apply in
            self?.hideOverlay(focus: false)
            self?.showTerraformApply(apply)
        }
        actions.copy = { text in
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(text, forType: .string)
        }
        terraformPage.actions = actions
        // A tab opened, closed or moved to another checkout: the set is
        // compared, read again only when it changed, and only while shown.
        store.$tabs.combineLatest(store.$selectedID)
            .sink { [weak self] _, _ in DispatchQueue.main.async { self?.terraformPage.checkoutsChanged() } }
            .store(in: &cancellables)
    }

    /// The checkouts the open windows' tabs are in — this window's first,
    /// its selected tab's at the top — never a walk of the disk.
    package func terraformOpenCheckouts() -> [URL] {
        var controllers: [TerminalWindowController] = [self]
        for window in (NSApp as NSApplication?)?.windows ?? [] {
            if let controller = window.windowController as? TerminalWindowController, controller !== self { controllers.append(controller) }
        }
        var urls: [URL] = []
        var seen: Set<String> = []
        for controller in controllers {
            let tabs = (controller.store.selected.map { [$0] } ?? []) + controller.store.tabs
            for tab in tabs {
                guard let root = tab.checkoutSource?.root, seen.insert(root.standardizedFileURL.path).inserted else { continue }
                urls.append(root)
            }
        }
        return urls
    }

    /// On screen: the page showing, Terraform on, the window visible.
    package func updateTerraformPageVisibility(showing: Bool? = nil) {
        let shown =
            (showing ?? (store.showingOverlay == .terraform)) && Settings.shared.terraformEnabled && kubernetesPage.windowVisible && window != nil
        if terraformPage.visible != shown { terraformPage.visible = shown }
    }

    /// View ▸ Terraform ▸ Every Checkout's Roots: the page, or back to the
    /// terminal from it. With Terraform off, its settings.
    @objc package func toggleTerraformPage(_ sender: Any?) {
        guard Settings.shared.terraformEnabled else { return openSettings(.terraform, focus: "terraform.enabled") }
        togglePage(.terraform)
    }

    /// The page, shown (the panel's link, a scenario).
    package func showTerraformPage() {
        guard Settings.shared.terraformEnabled else { return openSettings(.terraform, focus: "terraform.enabled") }
        if store.showingOverlay != .terraform { togglePage(.terraform) }
    }

    /// A row's Show in Panel: its checkout's tab selected — in whichever
    /// window holds it —, the rail on Terraform at the root.
    package func showTerraformRootInPanel(_ card: TerraformRootCard, checkout: URL) {
        let path = checkout.standardizedFileURL.path
        var owner: (TerminalWindowController, Tab)?
        for window in [self.window].compactMap({ $0 }) + ((NSApp as NSApplication?)?.windows ?? []) {
            guard let controller = window.windowController as? TerminalWindowController else { continue }
            if let tab = controller.store.tabs.first(where: { $0.checkoutSource?.root.standardizedFileURL.path == path }) {
                owner = (controller, tab)
                break
            }
        }
        guard let (controller, tab) = owner else { return NSSound.beep() }
        hideOverlay(focus: false)
        if controller !== self { controller.window?.makeKeyAndOrderFront(nil) }
        controller.store.reveal(tab)
        controller.updateTerraformCheckout()
        controller.showTerraformPanel(nil)
        controller.terraformPanel.keyPath = card.path
        controller.terraformPanel.selectedPath = card.path
    }

    /// Terraform turned off: the page closes.
    package func terraformPageSettingsChanged() {
        if !Settings.shared.terraformEnabled { closeOverlay(.terraform) }
        updateTerraformPageVisibility()
        terraformPage.markStale()
    }
}
