#if E2E
import AppKit
import Foundation

/// Stage 2a's first writes against the fake API server, never a real
/// cluster: the scenario's kubeconfig gains `kind-fake` (local by name, so
/// writable — on 127.0.0.1 like the others, which is not why). A delete and
/// a scale there are reviewed, confirmed in the window's sheet (ended by
/// the runner, never by a click), land on the fake and come back by the
/// watch; on `fake-prod` set `writable: false` by its entry the verbs are
/// greyed with why (with kubectl installed, its real proxy refuses a POST
/// too); its entry gone, it is writable with no switch, and a delete asks
/// for the typed name — a wrong one sends nothing; on `fake-dev`
/// (read-only by its entry) they are greyed with why and nothing reaches
/// the fake.
extension E2ERunner {
    package func kubernetesWrites(_ model: KubernetesModel, _ page: KubernetesPageModel, _ fake: FakeKubeAPI, kubeconfig: URL, port: Int, kubectl: String?) async {
        // kind-fake joins the scenario's kubeconfig.
        do {
            try Self.fakeKubeconfig(port: port, kind: true).write(to: kubeconfig, atomically: true, encoding: .utf8)
        } catch {
            return check("the kubeconfig gains kind-fake", false, "\(error)")
        }
        let wasShowing = app.store.showingOverlay == .kubernetes
        if !wasShowing { app.toggleKubernetesPage(nil) }
        defer { if !wasShowing, app.store.showingOverlay == .kubernetes { app.toggleKubernetesPage(nil) } }
        model.reloadContexts()
        check(
            "kind-fake is read", await eventually(10) { model.contexts.contexts.map(\.name) == ["fake-dev", "fake-prod", "kind-fake"] },
            "\(model.contexts.contexts.map(\.name))")
        let local = model.contexts.context(named: "kind-fake")
        check("kind-fake is local by name, writable", local?.contextClass == .local && local?.isWritable == true)
        check(
            "fake-prod writable too, fake-dev not (its entry)", model.contexts.contexts.filter(\.isWritable).map(\.name) == ["fake-prod", "kind-fake"],
            "\(model.contexts.contexts.filter(\.isWritable).map(\.name))")
        fake.addPod("doomed-0", namespace: "shop")
        fake.add(
            "deployments.apps", "batch", namespace: "shop", values: ["Ready": "1/1", "Up-to-date": 1, "Available": 1],
            fields: ["spec": ["replicas": 1, "selector": ["matchLabels": ["app": "batch"]]], "status": ["replicas": 1]])

        // kind-fake: a delete by ⌫ as the window takes it.
        model.select("kind-fake")
        model.setScope(.namespace("shop"))
        page.showKind(model.discovery?.kind("po") ?? .pods)
        check(
            "kind-fake's pods are listed", await eventually(15) { model.selectedName == "kind-fake" && model.rows[KubeRowID(namespace: "shop", name: "doomed-0")] != nil },
            "\(model.rows.sorted.map(\.id.description)) \(model.listState)")
        page.selection = ["shop/doomed-0"]
        page.giveListTheKeyboard()
        check(
            "Delete… is offered once the access review says yes",
            await eventually(10) { page.verbs(for: ["shop/doomed-0"]).first { $0.title == "Delete…" }.map { $0.unavailable == nil } == true },
            page.verbs(for: ["shop/doomed-0"]).first { $0.title == "Delete…" }?.unavailable ?? "none")
        check("asked of the server as a SelfSubjectAccessReview", fake.requests.contains { $0.isAccessReview })
        check("the list has the keyboard", await eventually(3) { self.app.kubernetesListHasKeyboard() })
        if let event = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: window.windowNumber, context: nil, characters: "\u{7F}",
            charactersIgnoringModifiers: "\u{7F}", isARepeat: false, keyCode: 51)
        {
            check("⌫ is the list's", app.handlePageKey(event))
        }
        check("the delete is asked in the window", await eventually(10) { self.window.attachedSheet != nil })
        let asked = sheetTexts().joined(separator: "\n")
        check("naming the verb and the object", asked.contains("Delete pod shop/doomed-0?"), asked)
        check("the context and namespace", asked.contains("kind-fake · namespace shop"), asked)
        check("and the kubectl it equals", asked.contains("kubectl delete po doomed-0 --context kind-fake -n shop"), asked)
        check("nothing is written while it asks", !fake.writes.contains { $0.method == "DELETE" }, "\(fake.writes.map(\.description))")
        if let sheet = window.attachedSheet { window.endSheet(sheet, returnCode: .alertFirstButtonReturn) }
        check("confirmed, it lands on the fake", await eventually(10) { fake.pod("doomed-0", namespace: "shop") == nil })
        check(
            "as one DELETE", fake.writes.filter { $0.method == "DELETE" }.map(\.path) == ["/api/v1/namespaces/shop/pods/doomed-0"],
            "\(fake.writes.map(\.description))")
        check("the list follows by its watch", await eventually(10) { model.rows[KubeRowID(namespace: "shop", name: "doomed-0")] == nil })
        check("the outcome is said", await eventually(10) { page.writeStatus == .done("Deleted pod shop/doomed-0 in kind-fake.") }, "\(String(describing: page.writeStatus))")
        check("the outcome drawn", await shownText(15) { $0.contains("Deleted pod shop/doomed-0") } != nil)
        await kubernetesBulkWrites(model, page, fake)

        // A scale, by = and its sheet.
        guard let deployments = model.discovery?.kind("deploy") else { return check("kind-fake serves deployments", false) }
        page.showKind(deployments)
        check("its deployments are listed", await eventually(15) { model.rows[KubeRowID(namespace: "shop", name: "batch")] != nil })
        page.selection = ["shop/batch"]
        page.giveListTheKeyboard()
        check("the list has the keyboard for =", await eventually(3) { self.app.kubernetesListHasKeyboard() })
        if let equals = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: window.windowNumber, context: nil, characters: "=",
            charactersIgnoringModifiers: "=", isARepeat: false, keyCode: 24)
        {
            check("= is the list's", app.handlePageKey(equals))
        }
        check("= opens the scale sheet", page.scaleDraft?.ref.name == "batch")
        check("with the replicas now", await eventually(10) { page.scaleDraft?.current == 1 }, "\(String(describing: page.scaleDraft))")
        check("the scale sheet drawn", await shownText(15) { $0.contains("Scale deployment shop/batch") } != nil)
        // Typed into its field as the keyboard has it, Return to go on.
        check(
            "its replicas field has the keyboard",
            await eventually(5) {
                guard let editor = self.window.firstResponder as? NSTextView, let field = editor.delegate as? NSTextField,
                    let view = self.app.kubernetesView
                else { return false }
                return field.isDescendant(of: view) && (field.placeholderString ?? field.placeholderAttributedString?.string) == KubeScaleSheetView.placeholder
                    && !self.app.kubernetesListHasKeyboard()
            }, "\(String(describing: window.firstResponder))")
        if let editor = window.firstResponder as? NSTextView {
            editor.selectAll(nil)
            editor.insertText("3", replacementRange: editor.selectedRange())
            check("what is typed is the count", page.scaleDraft?.replicas == "3", page.scaleDraft?.replicas ?? "closed")
            editor.doCommand(by: #selector(NSResponder.insertNewline(_:)))
        }
        check("the scale is asked in the window", await eventually(10) { self.window.attachedSheet != nil })
        let scaling = sheetTexts().joined(separator: "\n")
        check("from 1 to 3", scaling.contains("Scale deployment shop/batch from 1 to 3 replicas?"), scaling)
        check("and its kubectl", scaling.contains("kubectl scale deploy/batch --replicas=3 --context kind-fake -n shop"), scaling)
        if let sheet = window.attachedSheet { window.endSheet(sheet, returnCode: .alertFirstButtonReturn) }
        check(
            "confirmed, the scale subresource is patched",
            await eventually(10) {
                fake.writes.contains { $0.method == "PATCH" && $0.path == "/apis/apps/v1/namespaces/shop/deployments/batch/scale" }
            }, "\(fake.writes.map(\.description))")
        check(
            "and its row says 3/3 by the watch",
            await eventually(10) { model.rows[KubeRowID(namespace: "shop", name: "batch")]?.cells.contains { $0.text == "3/3" } == true })

        // fake-prod: read-only only when its entry says so; else
        // writable, with no switch to turn on — each write asked, a
        // destructive one by the name typed.
        page.showKind(model.discovery?.kind("po") ?? .pods)
        Settings.shared.set("kubernetes.contexts", Self.kubeContexts(["fake-prod": ["writable": .bool(false)]]))
        check("fake-prod set read-only by its entry", await eventually(10) { model.contexts.context(named: "fake-prod")?.isWritable == false })
        model.select("fake-prod")
        model.setScope(.namespace("payments"))
        check(
            "fake-prod's pods", await eventually(15) { model.selectedName == "fake-prod" && model.rows[KubeRowID(namespace: "payments", name: "api-0")] != nil },
            "\(model.rows.sorted.map(\.id.description))")
        page.selection = ["payments/api-0"]
        let refusal = "This context is read-only: Overterm changes nothing here (its writable setting)."
        check("its Delete… is greyed with why", page.verbs(for: ["payments/api-0"]).first { $0.title == "Delete…" }?.unavailable == refusal)
        let prodWrites = fake.writes.count
        check("⌫ does nothing but say so", page.press("\u{7F}") && page.writeStatus == .failed(refusal) && window.attachedSheet == nil)
        check("the refusal drawn", await shownText(15) { $0.contains("This context is read-only") } != nil)
        check("the band says read-only", page.band?.contains("read-only") == true, page.band ?? "")
        check("nothing reached the fake", fake.writes.count == prodWrites)
        if kubectl != nil, let prod = model.selected {
            let review = KubeWrites.review(KubeAccess(verb: "delete", resource: "pods"), namespace: "payments")
            let refused = try? await model.proxies.send(
                prod, .POST, review.path, body: review.body, headers: [("Content-Type", review.contentType)])
            check("and read-only fake-prod's proxy refuses a POST", refused?.status == 403, "\(refused.map { "\($0.status)" } ?? "no answer")")
        }
        Settings.shared.set("kubernetes.contexts", Self.kubeContexts())
        check("its entry gone, fake-prod is writable", await eventually(10) { model.selected?.isWritable == true })
        check("no switch asked for", window.attachedSheet == nil)
        check("the band says each change is asked", page.band?.contains("each change asked") == true, page.band ?? "")
        check("the band drawn so", await shownText(15) { $0.contains("each change asked") } != nil)
        check(
            "the pods listed again", await eventually(15) { model.rows[KubeRowID(namespace: "payments", name: "api-0")] != nil && model.listState == .live })
        page.selection = ["payments/api-0"]
        check(
            "Delete… offered once reviewed",
            await eventually(10) { page.verbs(for: ["payments/api-0"]).first { $0.title == "Delete…" }?.unavailable == nil },
            page.verbs(for: ["payments/api-0"]).first { $0.title == "Delete…" }?.unavailable ?? "")
        check("⌫ asks", page.press("\u{7F}"))
        check("in the window", await eventually(10) { self.window.attachedSheet != nil })
        check("PRODUCTION, the context and namespace", sheetTexts().contains { $0.contains("PRODUCTION · fake-prod · namespace payments") }, "\(sheetTexts())")
        check("no name to type", !sheetTexts().contains { $0.contains("to confirm.") } && typedNameField() == nil)
        check(
            "the context and namespace in production's red",
            Self.find(NSTextField.self, in: window.attachedSheet?.contentView) { $0.accessibilityIdentifier() == "write.scope" }?.textColor
                == WriteConfirmation.productionRed)
        if let sheet = window.attachedSheet { window.endSheet(sheet, returnCode: .alertSecondButtonReturn) }
        await pause(0.3)
        check("cancelled, the pod is still there", fake.pod("api-0", namespace: "payments") != nil && !fake.writes.contains { $0.method == "DELETE" && $0.path.hasSuffix("/api-0") })
        check("⌫ again", page.press("\u{7F}"))
        check("asked again", await eventually(10) { self.window.attachedSheet != nil })
        if let sheet = window.attachedSheet { window.endSheet(sheet, returnCode: .alertFirstButtonReturn) }
        check("confirmed, it lands", await eventually(10) { fake.pod("api-0", namespace: "payments") == nil }, "\(String(describing: page.writeStatus))")
        check("by the watch", await eventually(10) { model.rows[KubeRowID(namespace: "payments", name: "api-0")] == nil })
        if kubectl == nil {
            note("no kubectl: the socket's own refusal of read-only fake-prod's writes is not checked here, only Overterm's")
        }

        // fake-dev: read-only, greyed with why; nothing reaches the fake.
        let devWrites = fake.writes.count
        model.select("fake-dev")
        model.setScope(.namespace("shop"))
        check("fake-dev's pods", await eventually(15) { model.selectedName == "fake-dev" && model.rows.count > 0 })
        guard let row = model.rows.sorted.first else { return }
        page.selection = [row.id.description]
        let readOnly = "This context is read-only: Overterm changes nothing here (its writable setting)."
        let writes = page.verbs(for: [row.id.description]).filter { KubeWriteVerb.allCases.map(\.title).contains($0.title) }
        check("every write greyed with why", !writes.isEmpty && writes.allSatisfy { $0.unavailable == readOnly }, "\(writes.map(\.unavailable))")
        check("⌫ refused at once", page.press("\u{7F}") && page.writeStatus == .failed(readOnly) && window.attachedSheet == nil)
        check("r too", page.press("r") && page.writeStatus == .failed(readOnly))
        // Past Overterm's own refusal, straight at fake-dev's socket: the
        // real proxy's method filter refuses it, and the fake hears nothing.
        if kubectl != nil, let dev = model.selected {
            let refused = try? await model.proxies.send(dev, .DELETE, "/api/v1/namespaces/\(row.id.namespace ?? "shop")/pods/\(row.id.name)")
            check("fake-dev's proxy refuses a DELETE sent past the page", refused?.status == 403, "\(refused.map { "\($0.status)" } ?? "no answer")")
        } else {
            note("no kubectl: fake-dev's socket isn't sent a write here, only Overterm's refusal is checked")
        }
        await pause(0.5)
        check("nothing reached the fake from fake-dev, not even a review", fake.writes.count == devWrites, "\(fake.writes.suffix(3))")
        check(
            "and no write went to a subresource but a scale and an eviction's",
            fake.writes.allSatisfy { !$0.isSubresource || $0.path.hasSuffix("/scale") || $0.path.hasSuffix("/eviction") })
    }

    /// K8S-G1: three pods picked, ⌫ deletes all of them, asked once; two
    /// Deployments restarted together from the row menu's verb.
    private func kubernetesBulkWrites(_ model: KubernetesModel, _ page: KubernetesPageModel, _ fake: FakeKubeAPI) async {
        for name in ["bulk-0", "bulk-1", "bulk-2"] { fake.addPod(name, namespace: "shop") }
        let ids: Set<String> = ["shop/bulk-0", "shop/bulk-1", "shop/bulk-2"]
        check(
            "three more pods listed", await eventually(15) { ids.allSatisfy { id in page.rows.contains { $0.id == id } } },
            "\(page.rows.map(\.id))")
        page.selection = ids
        page.giveListTheKeyboard()
        check(
            "Delete 3 is offered once each namespace's review says yes",
            await eventually(10) { page.verbs(for: ids).first { $0.title == "Delete 3" }.map { $0.unavailable == nil } == true },
            page.verbs(for: ids).map { "\($0.title): \($0.unavailable ?? "ok")" }.joined(separator: ", "))
        check("the list has the keyboard for ⌫", await eventually(3) { self.app.kubernetesListHasKeyboard() })
        let before = fake.writes.filter { $0.method == "DELETE" }.count
        if let event = NSEvent.keyEvent(
            with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: window.windowNumber, context: nil, characters: "\u{7F}",
            charactersIgnoringModifiers: "\u{7F}", isARepeat: false, keyCode: 51)
        {
            check("⌫ with three picked is the list's", app.handlePageKey(event))
        }
        check("all three asked at once, in the window", await eventually(10) { self.window.attachedSheet != nil })
        let asked = sheetTexts().joined(separator: "\n")
        check("one question for the three", asked.contains("Delete 3 pods?") && ["bulk-0", "bulk-1", "bulk-2"].allSatisfy(asked.contains), asked)
        check("with the kubectl naming each", asked.contains("kubectl delete po bulk-0 bulk-1 bulk-2 --context kind-fake -n shop"), asked)
        check("nothing written while it asks", fake.writes.filter { $0.method == "DELETE" }.count == before)
        if let sheet = window.attachedSheet { window.endSheet(sheet, returnCode: .alertFirstButtonReturn) }
        check(
            "confirmed, a DELETE each", await eventually(10) { fake.writes.filter { $0.method == "DELETE" }.count == before + 3 },
            "\(fake.writes.map(\.description))")
        check("the outcome is said for all", await eventually(10) { page.writeStatus == .done("Deleted 3 pods.") }, "\(String(describing: page.writeStatus))")

        guard let deployments = model.discovery?.kind("deploy") else { return check("deployments served", false) }
        fake.add(
            "deployments.apps", "batch-b", namespace: "shop", values: ["Ready": "1/1", "Up-to-date": 1, "Available": 1],
            fields: ["spec": ["replicas": 1, "selector": ["matchLabels": ["app": "batch-b"]]], "status": ["replicas": 1]])
        page.showKind(deployments)
        let two: Set<String> = ["shop/batch", "shop/batch-b"]
        check("two deployments listed", await eventually(15) { two.allSatisfy { id in page.rows.contains { $0.id == id } } }, "\(page.rows.map(\.id))")
        page.selection = two
        let restart = { page.verbs(for: two).first { $0.title == "Restart 2" } }
        check("Restart 2 is offered", await eventually(10) { restart()?.unavailable == nil && restart() != nil }, restart()?.unavailable ?? "none")
        let patches = fake.writes.filter { $0.method == "PATCH" }.count
        restart()?.perform()
        check("asked once for both", await eventually(10) { self.window.attachedSheet != nil })
        let restarting = sheetTexts().joined(separator: "\n")
        check("restarting two deployments", restarting.contains("Restart 2 deployments?"), restarting)
        if let sheet = window.attachedSheet { window.endSheet(sheet, returnCode: .alertFirstButtonReturn) }
        check(
            "a rollout restart each",
            await eventually(10) {
                let restarts = fake.writes.dropFirst(0).filter { $0.method == "PATCH" && $0.path.hasPrefix("/apis/apps/v1/namespaces/shop/deployments/batch") }
                return fake.writes.filter { $0.method == "PATCH" }.count == patches + 2 && restarts.count >= 2
            }, "\(fake.writes.map(\.description))")
        check("and said", await eventually(10) { page.writeStatus == .done("Restarted 2 deployments.") }, "\(String(describing: page.writeStatus))")
        // Any kind's rows deleted together: the two Deployments, one question.
        check("Delete 2 is offered", await eventually(10) { page.verbs(for: two).first { $0.title == "Delete 2" }.map { $0.unavailable == nil } == true })
        check("⌫ asks", page.press("\u{7F}"))
        check("for both, once", await eventually(10) { self.window.attachedSheet != nil })
        let deleting = sheetTexts().joined(separator: "\n")
        check("naming both", deleting.contains("Delete 2 deployments?") && deleting.contains("• batch\n• batch-b"), deleting)
        if let sheet = window.attachedSheet { window.endSheet(sheet, returnCode: .alertSecondButtonReturn) }
        await pause(0.3)
        check("cancelled, both kept", two.allSatisfy { id in page.rows.contains { $0.id == id } } && !fake.writes.contains { $0.method == "DELETE" && $0.path.contains("/deployments/batch") })
        // K8S-U4: one object's verbs stay, greyed with why; `+` says it over the list.
        let oneAtATime = "One object at a time, 2 selected"
        let menu = page.verbs(for: two)
        check("the menu says why first", menu.first { $0.unavailable != nil }?.title == oneAtATime, menu.map(\.title).joined(separator: ", "))
        check(
            "scale is greyed, not gone", menu.first { $0.title == KubeWriteVerb.scale.title }?.unavailable == oneAtATime,
            menu.map { "\($0.title): \($0.unavailable ?? "ok")" }.joined(separator: ", "))
        check("Restart 2 isn't greyed", menu.first { $0.title == "Restart 2" }?.unavailable == nil)
        let scales = fake.writes.count
        check("+ with two picked is said", page.press("+") && page.writeStatus == .failed(oneAtATime), "\(String(describing: page.writeStatus))")
        check("the header says it", await shownText(15) { $0.contains(oneAtATime) } != nil)
        check("and nothing is written", fake.writes.count == scales)
        page.writeStatus = nil
        page.selection = []
        await kubernetesNamespaceColumn(model, page, fake)
        page.showKind(model.discovery?.kind("po") ?? .pods)
    }

    /// A custom resource with a column of its own called Namespace — the one
    /// it acts on — beside an object of the same name there: its row, its
    /// detail and its delete are the object's where it is.
    private func kubernetesNamespaceColumn(_ model: KubernetesModel, _ page: KubernetesPageModel, _ fake: FakeKubeAPI) async {
        let name = "copies.copy.acme.example"
        fake.addCRD(
            group: "copy.acme.example", version: "v1", plural: "copies", kind: "Copy", columns: [FakeKubeAPI.Column(name: "Namespace")])
        for (namespace, target) in [("shop", "payments"), ("payments", "shop")] {
            fake.add(name, "nightly", namespace: namespace, values: ["Namespace": .text(target)], fields: ["spec": ["target": target]])
        }
        model.setScope(.all)
        defer {
            page.closeDetail()
            page.writeStatus = nil
            page.selection = []
            model.setScope(.namespace("shop"))
            fake.removeCRD(name)
        }
        guard await eventually(10, { model.discovery?.kind("copies") != nil }) else { return check("kind-fake serves copies", false) }
        let row = KubeRowID(namespace: "shop", name: "nightly")
        guard await showKubernetesKind(model, page, "copies", row: row) else { return }
        check(
            "a row with a Namespace column of its own is where its object is",
            model.rows.sorted.map(\.id.description) == ["payments/nightly", "shop/nightly"]
                && model.rows[row]?.cell("Namespace", in: model.rows.columns) == .text("payments"), "\(model.rows.sorted.map(\.id.description))")
        if let kind = model.discovery?.kind("copies") {
            page.open(KubeObjectRef(context: "kind-fake", kind: kind, namespace: row.namespace, name: row.name), from: .list)
            page.showTab(.overview)
            check("its detail is its own", await eventually(10) { page.detail?.overview?.item("target")?.value == "payments" })
            page.closeDetail()
        }
        page.selection = [row.description]
        let delete = { page.verbs(for: [row.description]).first { $0.title == KubeWriteVerb.delete.title } }
        check("its delete is offered", await eventually(10) { delete().map { $0.unavailable == nil } == true }, delete()?.unavailable ?? "none")
        delete()?.perform()
        check("asked, naming where it is", await eventually(10) { self.sheetTexts().contains { $0.contains("shop/nightly?") } }, "\(sheetTexts())")
        if let sheet = window.attachedSheet { window.endSheet(sheet, returnCode: .alertFirstButtonReturn) }
        check("that one is gone", await eventually(10) { fake.object(name, "nightly", namespace: "shop") == nil })
        check(
            "and the one its column names is still there",
            fake.object(name, "nightly", namespace: "payments") != nil
                && fake.writes.last { $0.method == "DELETE" }?.path == "/apis/copy.acme.example/v1/namespaces/shop/copies/nightly",
            "\(fake.writes.map(\.description))")
    }

    /// The typed-name field of the confirmation showing.
    package func typedNameField() -> NSTextField? { confirmationField(TerminalWindowController.kubernetesTypedNameField) }

    /// The image field of the confirmation showing (a debug container's, a node shell's).
    package func imageField() -> NSTextField? { confirmationField(WriteConfirmation.imageField) }

    package func confirmationField(_ identifier: String) -> NSTextField? {
        guard let root = window.attachedSheet?.contentView else { return nil }
        func find(_ view: NSView) -> NSTextField? {
            if let field = view as? NSTextField, field.identifier?.rawValue == identifier { return field }
            for sub in view.subviews { if let found = find(sub) { return found } }
            return nil
        }
        return find(root)
    }
}
#endif
