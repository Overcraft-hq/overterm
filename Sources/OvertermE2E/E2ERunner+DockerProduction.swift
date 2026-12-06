#if E2E
import AppKit
import Foundation

extension E2ERunner {
    /// DOCK-G1: the fake engine reached through a context named like
    /// production — nothing set by the person — is labelled Production on
    /// its card, and a remove there asks for the engine's name typed in the
    /// window's own sheet: a wrong name removes nothing, the right one
    /// does. `docker.engines` setting it read-only labels it so and
    /// refuses the remove unasked. The local engine is given back after.
    func dockerProductionChecks(_ fake: FakeDockerEngine, socket: String) async {
        let docker = DockerModel.shared
        let page = app.dockerPage
        let saved = page.actions
        defer {
            Settings.shared.set("docker.engines", nil)
            page.actions = saved
            docker.use(DockerEndpoint(address: .unix(socket), context: nil, source: "OVERTERM_DOCKER_HOST"))
        }
        // The window's own questions, not a scenario's stand-ins.
        page.actions = app.dockerActions
        docker.use(DockerEndpoint(address: .unix(socket), context: "acme-prod", source: "context acme-prod"))
        check("the production-named engine answers", await eventually(10) { docker.connection.isRunning && docker.endpoint?.context == "acme-prod" })
        check("classed production by its name alone", docker.engineGuard?.engineClass == .production, "\(String(describing: docker.engineGuard))")
        if app.store.showingOverlay != .docker { app.toggleDockerPage(nil) }
        let shown = await eventually(3) { self.app.store.showingOverlay == .docker && self.app.pages.view(.docker) != nil }
        check("the page shows for the engine card's label", shown)
        if shown, let view = app.pages.view(.docker) {
            Self.accessibilityTree(true)
            let labelled = await eventually(5) { Self.accessibilityElement("docker.engine.class", in: view)?.text.hasPrefix("Production") == true }
            Self.accessibilityTree(false)
            check("the engine card says Production", labelled)
        }

        let victim = fake.add(name: "ot-prod-victim", image: "nginx:1.27", state: .exited)
        guard await eventually(5, { docker.container(victim) != nil }), let container = docker.container(victim) else {
            return check("a container to remove on the production engine", false)
        }
        page.confirmRemove([container])
        let asked = await eventually(10) { self.window.attachedSheet != nil && self.typedNameField() != nil }
        check("a remove on production asks for the engine's name typed", asked)
        check(
            "the question names the engine, in production's red",
            typedNameField()?.placeholderString == "acme-prod"
                && Self.find(NSTextField.self, in: window.attachedSheet?.contentView) { $0.accessibilityIdentifier() == "write.scope" }.map {
                    $0.stringValue.hasPrefix(WriteConfirmation.productionMark) && $0.textColor == WriteConfirmation.productionRed
                } == true,
            typedNameField()?.placeholderString ?? "no field")
        typedNameField()?.stringValue = "acme"
        if let sheet = window.attachedSheet { window.endSheet(sheet, returnCode: .alertFirstButtonReturn) }
        // The wrong name's alert, dismissed.
        if await eventually(5, { self.window.attachedSheet != nil }), let sheet = window.attachedSheet {
            check("a wrong name says nothing was done", sheetTexts().contains { $0.contains("wasn't acme-prod") }, "\(sheetTexts())")
            window.endSheet(sheet, returnCode: .alertFirstButtonReturn)
        }
        await pause(0.5)
        check("a wrong name removes nothing", fake.requests.allSatisfy { !$0.hasPrefix("DELETE /containers/\(victim)") } && docker.container(victim) != nil)
        _ = await eventually(3) { self.window.attachedSheet == nil }
        page.confirmRemove([container])
        if await eventually(10, { self.typedNameField() != nil }) {
            typedNameField()?.stringValue = "acme-prod"
            if let sheet = window.attachedSheet { window.endSheet(sheet, returnCode: .alertFirstButtonReturn) }
        }
        check("the engine's name typed removes it", await eventually(5) { docker.container(victim) == nil })

        // Read-only by its entry: labelled so, the remove refused unasked.
        Settings.shared.set("docker.engines", .entries(["acme-prod": ["writable": .bool(false)]]))
        check("its entry read", await eventually(5) { docker.engineGuard?.writable == false })
        let kept = fake.add(name: "ot-prod-kept", image: "nginx:1.27", state: .exited)
        if await eventually(5, { docker.container(kept) != nil }), let other = docker.container(kept) {
            page.confirmRemove([other])
            await pause(0.3)
            check(
                "a read-only engine refuses the remove, asking nothing", window.attachedSheet == nil && page.error?.contains("writable: false") == true,
                page.error ?? "no banner")
            page.error = nil
            try? await docker.remove(kept, force: true)
        }
        if let view = app.pages.view(.docker) {
            Self.accessibilityTree(true)
            let readOnly = await eventually(5) { Self.accessibilityElement("docker.engine.class", in: view)?.text.contains("Read-only") == true }
            Self.accessibilityTree(false)
            check("and its card says Read-only", readOnly)
        }
    }
}
#endif
