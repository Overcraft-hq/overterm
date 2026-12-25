#if E2E
import AppKit
import Foundation

extension E2ERunner {
    /// DOCK-G1: the fake engine reached through a context named like
    /// production is no such thing until its `docker.engines` entry says
    /// so; then it is labelled Production on its card, and a remove there asks for the engine's name typed in the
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
        check("its name doesn't make it production", docker.engineGuard?.engineClass == .local, "\(String(describing: docker.engineGuard))")
        Settings.shared.set("docker.engines", .entries(["acme-prod": ["class": .string("production")]]))
        check("set production in docker.engines, it is", await eventually(5) { docker.engineGuard?.engineClass == .production }, "\(String(describing: docker.engineGuard))")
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
        check(
            "its button stays greyed until the name is typed",
            Self.find(NSButton.self, in: window.attachedSheet?.contentView) { $0.title == "Remove" }?.isEnabled == false)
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
        Settings.shared.set("docker.engines", .entries(["acme-prod": ["class": .string("production"), "writable": .bool(false)]]))
        check("its entry read", await eventually(5) { docker.engineGuard?.writable == false })
        let kept = fake.add(name: "ot-prod-kept", image: "nginx:1.27", state: .exited)
        if await eventually(5, { docker.container(kept) != nil }), let other = docker.container(kept) {
            page.confirmRemove([other])
            await pause(0.3)
            check(
                "a read-only engine refuses the remove, asking nothing", window.attachedSheet == nil && page.error?.contains("writable: false") == true,
                page.error ?? "no banner")
            page.error = nil
            await dockerReadOnlyChecks(fake, container: other)
        }
        if let view = app.pages.view(.docker) {
            Self.accessibilityTree(true)
            let readOnly = await eventually(5) { Self.accessibilityElement("docker.engine.class", in: view)?.text.contains("Read-only") == true }
            Self.accessibilityTree(false)
            check("and its card says Read-only", readOnly)
        }
        Settings.shared.set("docker.engines", nil)
        if await eventually(5, { docker.engineGuard?.writable == true && docker.engine?.writeRefusal == nil }) {
            try? await docker.remove(kept, force: true)
        }
    }

    /// `writable: false` means the engine takes no write from Overterm:
    /// the verbs that write greyed with why, those that read offered; a
    /// rename, Run and a pull refused on the page with no tab typed and
    /// nothing sent; the engine's own write refused unsent, its reads
    /// answered.
    private func dockerReadOnlyChecks(_ fake: FakeDockerEngine, container: ContainerSummary) async {
        let docker = DockerModel.shared
        let page = app.dockerPage
        let said = "read-only in Settings ▸ Docker ▸ Engines"
        let verbs = page.verbs(for: container)
        func greyed(_ title: String) -> Bool { verbs.first { $0.title == title }?.unavailable?.contains(said) == true }
        check(
            "a read-only engine's writing verbs are greyed with why",
            ["Start", "Rename…", "Settings…", "Run Another Like It…", "Remove…"].allSatisfy(greyed),
            verbs.map { "\($0.title): \($0.unavailable ?? "-")" }.joined(separator: "; "))
        check(
            "its reading verbs stay",
            ["Copy Name", "Copy as docker run", "Export Filesystem…"].allSatisfy { title in !greyed(title) && verbs.contains { $0.title == title } })
        let writes = fake.requests.filter { !$0.hasPrefix("GET ") }.count
        let tabs = app.store.tabs.count
        page.rename(container, to: "ot-prod-renamed")
        check("a rename is refused, saying why", page.error?.contains(said) == true, page.error ?? "no banner")
        page.error = nil
        page.run(DockerRunSpec(image: "alpine:3"))
        check("Run is refused, no tab typed", page.error?.contains(said) == true && app.store.tabs.count == tabs, page.error ?? "no banner")
        page.error = nil
        page.pull("ot-ro-never:1")
        check("a pull is refused", page.error?.contains(said) == true && page.pulls["ot-ro-never:1"] == nil, page.error ?? "no banner")
        page.error = nil
        var engineSaid = ""
        do {
            try await docker.engine?.rename(container: container.Id, to: "ot-prod-renamed")
        } catch {
            engineSaid = error.localizedDescription
        }
        check("the engine itself refuses a write", engineSaid.contains(said), engineSaid)
        let inspected = (try? await docker.engine?.container(container.Id)) != nil
        check("and still answers reads", inspected)
        await pause(0.3)
        check("nothing that writes reached the engine", fake.requests.filter { !$0.hasPrefix("GET ") }.count == writes, "\(fake.requests.suffix(4))")
    }
}
#endif
