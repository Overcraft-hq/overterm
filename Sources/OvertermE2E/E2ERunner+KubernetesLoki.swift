#if E2E
import AppKit

/// Older in Loki and a line's trace in Tempo (K8S-N7), in the `kubernetes`
/// scenario's Ask Why part, against `E2EObservabilityServer` on 127.0.0.1:
/// with no Loki connection chosen for fake-dev, nothing is offered; chosen
/// in its `kubernetes.contexts` entry, the crashing pod's Logs tab offers
/// Older in Loki, whose LogQL — its namespace, pod and container — is
/// shown before anything is asked of Loki; run, Loki's lines are put in
/// front of the tab's, marked; a line's trace id opens the Tempo
/// connection's console, its waterfall drawn. The settings put back after.
extension E2ERunner {
    func kubernetesLokiChecks(_ model: KubernetesModel, _ page: KubernetesPageModel) async {
        let server = E2EObservabilityServer()
        do {
            try server.start()
        } catch {
            return check("the fake Loki and Tempo start", false, "\(error)")
        }
        let database = DatabaseModel.shared
        let loki = server.connection(.loki, name: "Shop Logs")
        let tempo = server.connection(.tempo, name: "Shop Traces")
        for connection in [loki, tempo] { try? database.store.save(connection, password: nil) }
        let settings = Settings.shared
        let before = settings.fileValue("kubernetes.contexts")
        let actions = page.actions
        defer {
            settings.set("kubernetes.contexts", before)
            page.actions = actions
            for connection in [loki, tempo] { try? database.delete(connection) }
            server.stop()
        }

        page.pressed("shop/billing-7f")
        _ = await eventually(10) { page.detail?.logs?.container != nil }
        check("no Loki chosen: Older in Loki isn't offered", page.lokiUnavailable?.hasPrefix("No Loki connection is chosen for fake-dev") == true, page.lokiUnavailable ?? "none")

        settings.set("kubernetes.contexts", Self.kubeContexts(["fake-dev": ["loki": .string("Shop Logs"), "tempo": .string("Shop Traces")]]))
        check("chosen in fake-dev's entry", await eventually(5) { model.contexts.context(named: "fake-dev")?.settings.loki == "Shop Logs" })
        check("then it is offered", page.lokiUnavailable == nil, page.lokiUnavailable ?? "")

        var asked: (title: String, detail: String, button: String, then: () -> Void)?
        page.actions?.confirm = { title, detail, button, then in asked = (title, detail, button, then) }
        page.olderInLoki()
        check("its LogQL is shown first", asked?.detail.contains(#"{namespace="shop", pod="billing-7f", container="app"}"#) == true, asked?.detail ?? "none")
        check("naming the connection", asked?.detail.contains("Loki connection “Shop Logs”") == true && asked?.button == "Run")
        check("nothing asked of Loki before the press", !server.seen.contains { $0.path.hasPrefix("/loki/api/v1/query_range") })

        guard let logs = page.detail?.logs else { return check("the pod's logs", false) }
        let shown = logs.feed.lines.count
        asked?.then()
        check(
            "run, Loki's lines are put in front, marked",
            await eventually(10) { logs.feed.lines.filter { $0.source == KubeLokiLogs.sourceName }.count == 3 && !page.lokiReading },
            page.lokiProblem ?? "\(logs.feed.lines.map(\.source))")
        check("in front of the tab's own", logs.feed.lines.count == shown + 3 && logs.feed.lines.prefix(3).allSatisfy { $0.source == KubeLokiLogs.sourceName })
        check("asked over the window the sheet said", server.seen.contains { $0.path.hasPrefix("/loki/api/v1/query_range") })

        // A line's trace: its waterfall in the Tempo connection's console.
        let picked = logs.feed.lines.map(\.plain).joined(separator: "\n")
        let traces = page.traceActions(picked)
        check("a line's trace id is offered", traces.first?.title.hasPrefix("Open Trace 4bf92f35") == true, "\(traces.map(\.title))")
        // The editor as it was, after: the page's later checks read its list and its drawing.
        let editorWasCollapsed = app.editorItem?.isCollapsed ?? true
        defer {
            if let editor = app.editor, let index = editor.buffers.firstIndex(where: { $0.sqlConsole?.connection?.id == tempo.id }) {
                editor.closeBuffer(at: index)
            }
            app.setEditorZoomed(false)
            if editorWasCollapsed, let item = app.editorItem, !item.isCollapsed { Motion.shared.setCollapsed(item, true) }
            if app.store.showingOverlay != .kubernetes { app.showKubernetesPage() }
            page.closeDetail()
            app.focusPageList(.kubernetes)
        }
        traces.first?.perform()
        guard let editor = app.editor,
            await eventually(5, { editor.active?.sqlConsole?.connection?.id == tempo.id }), let console = editor.active?.sqlConsole
        else {
            return check("the trace opens Tempo's console", false, page.commandProblem ?? "")
        }
        let traced = await eventually(5) {
            if case .trace(let trace)? = console.current?.result?.payload { return trace.spans.count == 3 }
            return false
        }
        check("its waterfall drawn", traced, "\(String(describing: console.current?.error))")
    }
}
#endif
