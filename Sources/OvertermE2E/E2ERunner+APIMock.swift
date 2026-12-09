#if E2E
import AppKit
import Foundation

/// Mock server from a collection, in the `api` scenario: started from a
/// collection with Bruno's saved examples, on 127.0.0.1; a request sent to
/// it from the client after Use Mock gets its example; a response saved as
/// an example (asked) is a block added to the buffer, served once saved;
/// Stop gives the variable back and closes the port. Puts the collection
/// back as it found it.
extension E2ERunner {
    package func apiMockChecks(checkout: URL, root: URL, editor: EditorViewController) async {
        let api = app.apiWorkspace
        let folder = root.appendingPathComponent("Mock", isDirectory: true)
        let product = folder.appendingPathComponent("Product.bru")
        let stock = folder.appendingPathComponent("Stock.bru")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer {
            api.stopAllMocks()
            try? FileManager.default.removeItem(at: folder)
            api.loadNow()
        }
        var productFile = BruFile.newRequest(name: "Product", url: "{{baseUrl}}/products/:id", seq: 1)
        productFile.addExample(
            BruExample(
                name: "Found", url: "{{baseUrl}}/products/:id", status: 200, statusText: "OK",
                responseHeaders: [BruPair(key: "Content-Type", value: "application/json")], bodyType: "json", body: #"{"name": "Lamp"}"#))
        productFile.addExample(
            BruExample(name: "Missing", url: "{{baseUrl}}/products/:id", status: 404, statusText: "Not Found", bodyType: "json", body: #"{"error": "none"}"#))
        try? productFile.text.write(to: product, atomically: true, encoding: .utf8)
        try? BruFile.newRequest(name: "Stock", url: "{{baseUrl}}/stock", seq: 2).text.write(to: stock, atomically: true, encoding: .utf8)

        let shownRoot = api.root
        api.setRoot(checkout)
        app.showAPIClient(nil)
        api.loadNow()
        func real(_ url: URL) -> String { url.resolvingSymlinksInPath().standardizedFileURL.path }
        guard let collection = api.collections.first(where: { real($0.root) == real(root) }) else {
            return check("the mock's collection is read", false, "\(api.collections.map(\.root.path))")
        }
        api.selectedRoot = collection.root
        api.environmentName = "Local"

        // Start Mock Server: loopback only, a port of the system's.
        let session: APIMockSession
        do {
            session = try await api.startMock(collection)
        } catch {
            return check("Start Mock Server", false, "\(error)")
        }
        check(
            "the mock listens on 127.0.0.1 only, at a free port", session.server.boundAddress == "127.0.0.1" && session.port > 0,
            "\(session.server.boundAddress):\(session.port)")
        check("…answering the request with examples", session.servedRoutes == 1 && session.exampleCount == 2, "\(session.routes.map(\.title))")
        if let sidebar = app.sidebarItem?.viewController.view {
            let shown = await eventually(3) { Self.accessibilityElementTexts(sidebar).contains { $0.contains("Mock on 127.0.0.1:\(session.port)") } }
            check("the panel says where it listens", shown, Self.accessibilityElementTexts(sidebar).joined(separator: " | "))
        }

        // A request to it, named and by status; an unknown one gets the nearest.
        func fetch(_ path: String, _ headers: [String: String] = [:]) async -> (Int, String, String?) {
            var request = URLRequest(url: URL(string: session.url + path)!)
            for (name, value) in headers { request.setValue(value, forHTTPHeaderField: name) }
            guard let (data, response) = try? await URLSession(configuration: .ephemeral).data(for: request), let http = response as? HTTPURLResponse
            else { return (0, "", nil) }
            return (http.statusCode, String(decoding: data, as: UTF8.self), http.value(forHTTPHeaderField: "X-Mock-Example"))
        }
        let missing = await fetch("/products/3", ["Prefer": "code=404"])
        check("Prefer: code=404 picks that example", missing.0 == 404 && missing.2 == "Missing", "\(missing)")
        let nowhere = await fetch("/product/3")
        check("an unknown path is a 404 naming the nearest routes", nowhere.0 == 404 && nowhere.1.contains("/products/:id"), nowhere.1)

        // Use Mock: {{baseUrl}} points at it, the environment's file untouched.
        let environment = root.appendingPathComponent("environments/Local.bru")
        let environmentBefore = try? Data(contentsOf: environment)
        let variable = session.variable
        check("Use Mock offers the collection's server variable", variable == "baseUrl", variable)
        api.useMock(session, variable: variable, environment: "Local")
        check(
            "…which points at the mock this session", api.environmentValues(collection, name: "Local")["baseUrl"] == session.url,
            api.environmentValues(collection, name: "Local")["baseUrl"] ?? "none")
        check("…and nothing is written to the environment's file", (try? Data(contentsOf: environment)) == environmentBefore)

        app.openInEditor(product)
        guard await eventually(3, { editor.active?.url.map(real) == real(product) && editor.active?.request != nil }),
            let productModel = editor.active?.request
        else { return check("the mocked request opens", false, editor.active?.url?.path ?? "none") }
        productModel.send()
        check(
            "sent from the client, the mock answers with the example",
            await eventually(5) { productModel.result?.response?.status == 200 && productModel.result?.response?.text.contains("Lamp") == true },
            productModel.result?.error ?? "\(productModel.result?.response?.status ?? 0)")
        check("…from 127.0.0.1", productModel.result?.response?.url?.port == session.port, productModel.result?.response?.url?.absoluteString ?? "")
        check(
            "…and the log says which it chose", await eventually(2) { session.log.last?.example == "Found" },
            session.log.map { "\($0.target) \($0.example ?? "-") \($0.reason)" }.joined(separator: "; "))

        // A response saved as an example: asked, then the block added to the buffer.
        api.stopUsingMock(session)
        check("Stop Using gives the variable back", api.environmentValues(collection, name: "Local")["baseUrl"] != session.url)
        app.openInEditor(stock)
        guard await eventually(3, { editor.active?.url.map(real) == real(stock) && editor.active?.request != nil }),
            let stockModel = editor.active?.request
        else { return check("the request without examples opens", false) }
        stockModel.send()
        check("it is answered by the real server", await eventually(5) { stockModel.result?.response?.status == 200 }, stockModel.result?.error ?? "")
        let stockBefore = (try? String(contentsOf: stock, encoding: .utf8)) ?? ""
        stockModel.saveResponseAsExample()
        check("Save as Example asks its name", await eventually(3) { self.window.attachedSheet != nil })
        if let sheet = window.attachedSheet, let field = Self.find(NSTextField.self, in: sheet.contentView, where: { $0.isEditable }) {
            field.stringValue = "In stock"
            _ = clickSheetButton("OK")
        }
        _ = await eventually(2) { self.window.attachedSheet == nil }
        check("…then asks before writing", await eventually(3) { self.window.attachedSheet != nil })
        check("…nothing added meanwhile", !stockModel.file.text.contains("example {"))
        if let sheet = window.attachedSheet { window.endSheet(sheet, returnCode: .alertFirstButtonReturn) }
        check(
            "added, it is an edit to the buffer", await eventually(3) { editor.active?.storage.string.contains("example {\n  name: In stock\n") == true },
            editor.active?.storage.string ?? "")
        check(
            "…only that block: every byte before it kept",
            stockModel.file.text.hasPrefix(stockBefore) && stockModel.file.examples.map(\.name) == ["In stock"])
        editor.saveDocument(nil)
        check("⌘S writes it to the file", ((try? String(contentsOf: stock, encoding: .utf8)) ?? "").contains("name: In stock"))
        api.loadNow()
        check("the mock serves it once the files are read again", await eventually(5) { session.servedRoutes == 2 }, "\(session.servedRoutes)")
        let saved = await fetch("/stock")
        check("…as it was received", saved.0 == 200 && saved.2 == "In stock" && saved.1.contains("\"path\""), "\(saved)")

        // Stop: the port closed, the variable given back.
        api.useMock(session, variable: variable, environment: "Local")
        let port = session.port
        api.stopMock(collection.root)
        check("Stop Mock Server stops it", api.mock(for: collection) == nil && !session.server.isRunning)
        check("…giving {{baseUrl}} back", api.environmentValues(collection, name: "Local")["baseUrl"] != session.url)
        var refused = false
        if let url = URL(string: "http://127.0.0.1:\(port)/stock") {
            do { _ = try await URLSession(configuration: .ephemeral).data(from: url) } catch { refused = true }
        }
        check("…and its port answers no more", refused)
        api.setRoot(shownRoot)
    }
}
#endif
