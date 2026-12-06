#if E2E
import AppKit

/// API-U10, in the `api` scenario: an environment opens as its table, a
/// variable marked secret leaves the file for the store; a folder's and the
/// collection's settings open as the request's tabs; the eye shows the text.
extension E2ERunner {
    func apiSettingsFormChecks(root: URL, editor: EditorViewController) async {
        let api = app.apiWorkspace
        let name = "A very long staging environment name"
        let environment = root.appendingPathComponent("environments/\(name).bru")
        app.openInEditor(environment)
        check(
            "an environment opens as its table",
            await eventually(3) { editor.active?.url == environment && editor.active?.requestPart is APIEnvironmentModel })
        check("…shown over its text", editor.requestHost?.isHidden == false && editor.scrollView.isHidden)
        if let model = editor.active?.requestPart as? APIEnvironmentModel {
            check("…its variables its rows", model.rows.map(\.name) == ["baseUrl"], "\(model.rows.map(\.name))")
            model.add()
            model.setName(at: 1, "apiKey")
            model.setValue(at: 1, "e2e-not-a-real-key")
            check("a new variable is in the buffer's text", editor.active?.storage.string.contains("apiKey: e2e-not-a-real-key") == true)
            model.setSecret(at: 1, true)
            let text = editor.active?.storage.string ?? ""
            check("marked secret, the file names it under vars:secret", text.contains("vars:secret [\n  apiKey\n]"), text)
            check("…and holds its value no more", !text.contains("e2e-not-a-real-key"), text)
            check(
                "…which is in the secrets store",
                api.secrets.value(collection: model.collectionRoot, environment: name, name: "apiKey") == "e2e-not-a-real-key")
            editor.saveDocument(nil)
            let saved = (try? String(contentsOf: environment, encoding: .utf8)) ?? ""
            check("⌘S writes it so", saved.contains("vars:secret") && !saved.contains("e2e-not-a-real-key"), saved)
            if let collection = BrunoCollection.load(root) {
                check(
                    "a send there fills the secret in from the store",
                    api.environmentValues(collection, name: name)["apiKey"] == "e2e-not-a-real-key")
            }
            editor.toggleMarkdownPreview()
            check("the eye shows the environment's text", editor.requestHost?.isHidden == true && !editor.scrollView.isHidden)
            editor.toggleMarkdownPreview()
        }

        let folderFile = root.appendingPathComponent("Users/folder.bru")
        app.openInEditor(folderFile)
        check(
            "folder.bru opens as Folder Settings",
            await eventually(3) { editor.active?.url == folderFile && editor.active?.request?.kind == .folder })
        if let model = editor.active?.request {
            check("…with the request's tabs that apply", model.tabs == [.headers, .auth, .vars, .script, .tests, .docs], "\(model.tabs)")
            model.update { $0.headers = [BruPair(key: "X-Team", value: "users")] }
            editor.saveDocument(nil)
            let saved = (try? String(contentsOf: folderFile, encoding: .utf8)) ?? ""
            check("a header added is written in its block", saved.contains("headers {\n  X-Team: users\n}"), saved)
            check("…leaving the docs as they were", saved.contains("docs {\n  # Users\n  \n  Who can sign in, and **how**.\n}"), saved)
        }

        let collectionFile = root.appendingPathComponent("collection.bru")
        app.openInEditor(collectionFile)
        check(
            "collection.bru opens as Collection Settings",
            await eventually(3) { editor.active?.url == collectionFile && editor.active?.request?.kind == .collection })
        if let model = editor.active?.request {
            check("…its headers in the Headers tab", model.file.headers == [BruPair(key: "X-App", value: "overterm")])
            check("…and no inherited auth offered", !model.authModes.contains(.inherit))
        }
    }
}
#endif
