#if E2E
import AppKit

/// A gRPC request against the scenario's own server: its methods read by
/// reflection, one of each kind called, a failure's status shown — and the
/// methods read from the collection's .proto by protoc, where there is one.
extension E2ERunner {
    package func apiGRPCScenario() async {
        let server = E2EGRPCServer()
        do { try await server.start() } catch { return check("the gRPC server starts", false, "\(error)") }
        defer { server.stop() }
        let checkout = out("grpc-shop")
        let root = checkout.appendingPathComponent("bruno", isDirectory: true)
        try? FileManager.default.createDirectory(at: root.appendingPathComponent("environments"), withIntermediateDirectories: true)
        try? #"{"version":"1","name":"gRPC API","type":"collection"}"#.write(to: root.appendingPathComponent("bruno.json"), atomically: true, encoding: .utf8)
        try? "vars {\n  grpcHost: \(server.address)\n}\n".write(to: root.appendingPathComponent("environments/Local.bru"), atomically: true, encoding: .utf8)
        let api = app.apiWorkspace
        api.setRoot(checkout)
        app.showAPIClient(nil)
        check("the collection is read", await eventually(3) { api.collection?.name == "gRPC API" })
        api.environmentName = "Local"

        guard let draft = try? api.newDraft(in: root, kind: .grpc) else { return check("a gRPC draft", false) }
        app.openInEditor(draft)
        guard let editor = app.editor else { return check("the editor", false) }
        check("New gRPC Request opens as a request", await eventually(3) { editor.active?.url == draft && editor.active?.request?.file.isGRPC == true })
        guard let model = editor.active?.request else { return }
        model.update { $0.grpcURL = "{{grpcHost}}" }
        api.loadGRPCSchema(model.file, at: model.url)
        let reflected = await eventually(5) {
            if case .loaded(let registry)? = api.grpcSchema(model.file, at: model.url) { return registry.paths.count == 4 }
            return false
        }
        check("its methods are read by the server's reflection", reflected, "\(String(describing: api.grpcSchema(model.file, at: model.url)))")
        guard case .loaded(let registry)? = api.grpcSchema(model.file, at: model.url) else { return }

        // Unary.
        model.update { file in
            file.grpcMethod = "/shop.v1.Orders/GetOrder"
            file.grpcMethodType = "unary"
            file.grpcMessages = [.init(name: "message 1", content: #"{"id": "o42"}"#)]
        }
        model.send()
        check("a unary call is answered", await eventually(5) { api.grpcResult(for: model.url)?.status == 0 }, api.grpcResult(for: model.url)?.error ?? "")
        check("its reply read as JSON", api.grpcResult(for: model.url)?.received.first?["id"] == "o42" && api.grpcResult(for: model.url)?.received.first?["status"] == "PAID")
        await pause(0.5)
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"], !png.isEmpty {
            app.captureWindow(to: (png as NSString).appendingPathComponent("grpc.png"))
        }
        // A failure's status, as gRPC names it.
        model.update { $0.grpcMessages = [.init(name: "message 1", content: #"{"id": "missing"}"#)] }
        model.send()
        check("a refused call shows its status", await eventually(5) { api.grpcResult(for: model.url)?.statusName == "NOT_FOUND" }, "\(String(describing: api.grpcResult(for: model.url)))")
        // A server stream: held open, its replies listed as they come (API-G13).
        model.update { file in
            file.grpcMethod = "/shop.v1.Orders/ListOrders"
            file.grpcMethodType = "server-streaming"
            file.grpcMessages = [.init(name: "message 1", content: #"{"limit": 3}"#)]
        }
        model.send()
        let stream = api.grpcStream(for: model.url)
        check(
            "a server stream's every message, as it came", await eventually(5) { stream.state == .ended("OK") && stream.receivedCount == 3 },
            "\(stream.state) \(stream.receivedCount)")
        // A client stream: open, each message sent by the person, then Finish Sending.
        model.update { file in
            file.grpcMethod = "/shop.v1.Orders/UploadOrders"
            file.grpcMethodType = "client-streaming"
            file.grpcMessages = [.init(name: "message 1", content: #"{"totalCents": "100"}"#), .init(name: "message 2", content: #"{"totalCents": "50"}"#)]
        }
        model.send()
        check("a client stream opens and waits for its messages", await eventually(5) { stream.canSend && stream.sentCount == 0 }, "\(stream.state)")
        api.sendGRPCStreamMessage(model.file, index: 0, at: model.url)
        api.sendGRPCStreamMessage(model.file, index: 1, at: model.url)
        check("…nothing answered before Finish Sending", stream.receivedCount == 0 && stream.sentCount == 2)
        api.finishGRPCStream(model.url)
        check(
            "…then the server's one answer",
            await eventually(5) { stream.state == .ended("OK") && stream.transcript.contains { $0.kind == .received && $0.text.contains("150") } },
            "\(stream.transcript.map(\.text))")
        // A bidi stream: each message answered while the call stays open.
        model.update { file in
            file.grpcMethod = "/shop.v1.Orders/Chat"
            file.grpcMethodType = "bidi-streaming"
            file.grpcMessages = [.init(name: "message 1", content: #"{"text": "hello"}"#), .init(name: "message 2", content: #"{"text": "again"}"#)]
        }
        model.send()
        check("a bidi stream opens", await eventually(5) { stream.canSend }, "\(stream.state)")
        api.sendGRPCStreamMessage(model.file, index: 0, at: model.url)
        check(
            "…its first message answered while it stays open",
            await eventually(5) { stream.receivedCount == 1 && stream.canSend && stream.transcript.contains { $0.text.contains("echo: hello") } })
        await pause(0.3)
        if let png = ProcessInfo.processInfo.environment["OVERTERM_DUMP_PNG"], !png.isEmpty {
            app.captureWindow(to: (png as NSString).appendingPathComponent("grpc-stream.png"))
        }
        api.sendGRPCStreamMessage(model.file, index: 1, at: model.url)
        check("…and the next", await eventually(5) { stream.receivedCount == 2 })
        model.send()
        check("⌘↩ on an open stream cancels it", await eventually(3) { stream.state == .ended("Cancelled") }, "\(stream.state)")
        model.send()
        check("calling again opens a new one", await eventually(5) { stream.canSend && stream.receivedCount == 0 })
        api.closeGRPCStream(model.url)
        check("its tab closed, the stream is closed", !stream.isActive && api.grpcStreams[APIWorkspace.key(model.url)] == nil)
        check("the file is Bruno's", model.file.text.contains("body:grpc {\n  name: message 2"), model.file.text)
        check("the schema came by reflection, not protoc", registry.messages[".shop.v1.Order"] != nil)

        // The collection's .proto, compiled by protoc — where there is one.
        guard GRPCProtoc.locate() != nil else { return print("E2E SKIP the .proto part: no protoc on this Mac") }
        try? FileManager.default.createDirectory(at: root.appendingPathComponent("protos"), withIntermediateDirectories: true)
        let fixture = Bundle.main.bundleURL.deletingLastPathComponent().appendingPathComponent("Tests/OvertermTests/Fixtures/grpc/shop.proto")
        let proto = root.appendingPathComponent("protos/shop.proto")
        if (try? FileManager.default.copyItem(at: fixture, to: proto)) == nil {
            return print("E2E SKIP the .proto part: the fixture isn't beside the app")
        }
        model.update { $0.protoPath = "protos/shop.proto" }
        api.loadGRPCSchema(model.file, at: model.url)
        let compiled = await eventually(10) {
            if case .loaded(let registry)? = api.grpcSchema(model.file, at: model.url) { return registry.paths.count == 4 }
            return false
        }
        check("with a .proto, its methods come from protoc", compiled, "\(String(describing: api.grpcSchema(model.file, at: model.url)))")
        check("and the protoPath is Bruno's", model.file.text.contains("protoPath: protos/shop.proto"))
    }
}
#endif
