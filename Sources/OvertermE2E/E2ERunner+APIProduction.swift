#if E2E
import AppKit
import Foundation

/// API-G1 (#20): an environment's name makes nothing production; marked by
/// hand, kept out of the collection's files, it is labelled in the address
/// bar; a person's POST there is asked with the name typed, nothing sent
/// until it is; an agent's is refused, and it reads why. Puts the collection back as it found it.
extension E2ERunner {
    package func apiProductionChecks(_ model: APIRequestModel, editor: EditorViewController, root: URL, server: E2EEchoServer) async {
        guard let workspace = model.workspace, let first = model.collection else { return check("the request knows its collection", false) }
        let picked = workspace.pickedEnvironment(for: first)
        let production = root.appendingPathComponent("environments/Production.bru")
        try? Data(contentsOf: root.appendingPathComponent("environments/Local.bru")).write(to: production)
        defer {
            try? FileManager.default.removeItem(at: production)
            workspace.loadNow()
        }
        workspace.loadNow()
        guard await eventually(3, { model.collection?.environments.contains { $0.name == "Production" } == true }), let collection = model.collection
        else { return check("a new environment is read", false, "\(model.collection?.environments.map(\.name) ?? [])") }
        workspace.pickEnvironment("Production", for: collection)
        let unlabelled = await eventually(3) {
            let texts = Self.accessibilityElementTexts(editor.requestHost ?? NSView())
            return texts.contains { $0.contains("Production") } && !texts.contains { $0.contains("PRODUCTION") }
        }
        check(
            "an environment named like production isn't, nothing marked", unlabelled && !workspace.isProduction("Production", in: collection),
            "\(Self.accessibilityElementTexts(editor.requestHost ?? NSView()).prefix(20))")

        // Marked: the label beside the chip.
        workspace.setProduction(true, environment: "Production", in: collection)
        defer { workspace.setProduction(false, environment: "Production", in: collection) }
        let labelled = await eventually(3) {
            Self.accessibilityElementTexts(editor.requestHost ?? NSView()).contains { $0.contains("PRODUCTION") }
        }
        check("marked, the address bar says production", labelled, Self.accessibilityElementTexts(editor.requestHost ?? NSView()).joined(separator: " | "))

        // Another marked; the collection's files stay as they are.
        func files() -> [String: Data] {
            let paths = (try? FileManager.default.subpathsOfDirectory(atPath: root.path)) ?? []
            return Dictionary(
                uniqueKeysWithValues: paths.compactMap { path in
                    (try? Data(contentsOf: root.appendingPathComponent(path))).map { (path, $0) }
                })
        }
        let before = files()
        let staging = "A very long staging environment name"
        workspace.setProduction(true, environment: staging, in: collection)
        check("a mark makes another production", workspace.isProduction(staging, in: collection))
        check("…kept out of the collection's files, byte for byte", files() == before)
        workspace.setProduction(false, environment: staging, in: collection)
        check("…and taken off again", !workspace.isProduction(staging, in: collection))

        // A person's POST to production: asked, its name typed.
        let reached = server.connections
        let earlier = model.result
        model.send()
        check("a POST to production is asked first", await eventually(3) { self.window.attachedSheet != nil })
        func typedField() -> NSTextField? {
            Self.find(NSTextField.self, in: window.attachedSheet?.contentView) { $0.identifier?.rawValue == WriteConfirmation.typedNameField }
        }
        check("…with the environment's name to type", typedField()?.placeholderString == "Production", typedField()?.placeholderString ?? "no field")
        check("…and nothing sent meanwhile", !model.isSending && server.connections == reached)
        if let sheet = window.attachedSheet { window.endSheet(sheet, returnCode: .alertSecondButtonReturn) }
        _ = await eventually(2) { self.window.attachedSheet == nil }
        await pause(0.3)
        check("Cancel sends nothing", server.connections == reached && model.result == earlier)
        model.send()
        _ = await eventually(3) { self.window.attachedSheet != nil }
        typedField()?.stringValue = "Production"
        if let sheet = window.attachedSheet { window.endSheet(sheet, returnCode: .alertFirstButtonReturn) }
        check(
            "the name typed, it goes — to production", await eventually(5) { model.result != earlier && model.result?.environmentName == "Production" },
            model.result?.environmentName ?? "none")

        // An agent's POST there doesn't go, and it reads why.
        let agentReached = server.connections
        do {
            _ = try await APIMCP.call("api_send", ["request": "Echo", "environment": "Production"], api: workspace)
            check("an agent's POST to production is refused", false)
        } catch let error as BrowserMCP.ToolError {
            check("an agent's POST to production is refused, and it reads why", error.message.contains("“Production” is a production environment"), error.message)
        } catch {
            check("an agent's POST to production is refused", false, "\(error)")
        }
        check("…nothing reached the server", server.connections == agentReached)
        workspace.pickEnvironment(picked, for: collection)
        check("…and no question is left open", window.attachedSheet == nil, "\(window.attachedSheet.map { "\($0)" } ?? "")")
    }
}
#endif
