import Foundation

/// `=`: how many replicas, before the write is asked for.
package struct KubeScaleDraft: Equatable {
    package var ref: KubeObjectRef
    /// What the scale subresource says now; nil until read.
    package var current: Int?
    package var replicas: String = ""
    /// Why what is typed won't do.
    package var problem: String?
}

/// What a write's reads found, carried from the access review to the
/// request: the verb as it stands (a toggle turned round), a scale's
/// replicas, the metadata, a trigger's Job, a namespace's counts.
package struct KubeWriteFacts {
    package var verb: KubeWriteVerb
    package var meta: KubeObjectMeta?
    package var from: Int?
    package var to: Int?
    /// A trigger's Job: its name and the request that makes it.
    package var job: String?
    package var request: KubeWriteRequest?
    package var contents: KubeNamespaceContents?
    /// What a GitOps object's delete takes with it (gitops.md, G0b).
    package var gitOps: KubeGitOpsDelete?
    /// What a namespace's GitOps objects take with its delete.
    package var gitOpsHeld: KubeNamespaceGitOps?
    /// What a Flux object's resume on production applies (gitops.md, G0d).
    package var resume: KubeFluxResume?
    /// An Argo CD Application's auto-sync, as read for its own verbs (K8S-G3).
    package var autoSync: KubeGitOps.ArgoAutoSync?
    /// A resize's changes, against the pod as read after the review.
    package var resize: [KubeResize.Change] = []
    /// The context the access review and the reads were made on: the
    /// confirmation and the request go only to the same cluster, user and
    /// class (`KubernetesModel.sameAccess`).
    package var reviewed: KubeContext?
}

/// How a scale changes the replicas.
package enum KubeScaleChange: Equatable {
    case by(Int)
    case to(Int)
}

// MARK: Writes (stage 2a — docs/design/kubernetes/analysis.md, Sections 2.4, 2.9 and 5)

/// Every write the page makes goes one way (`write`):
/// 1. the class check (`KubeWriteCheck`): only on a writable context — its
///    `writable` setting, yes unless it says no, on every class;
/// 2. the access review (SelfSubjectAccessReview through the context's
///    writable socket, `KubernetesModel.writeAccess`) — a no stops it;
/// 3. a metadata-only read where the confirmation needs one (a pod's
///    controller, the finalizers) or the scale subresource's replicas;
/// 4. the confirmation in the window naming the verb, the object, the
///    context and namespace, and the kubectl it equals; the name typed
///    where rule 4 asks it, checked here;
/// 5. the request (`KubeWrites`), its outcome said — the API's error in
///    plain words (`KubeWriteOutcome`). The list follows by its watch.
extension KubernetesPageModel {
    /// The verbs in the order a menu shows them.
    package static let writeVerbOrder: [KubeWriteVerb] = [
        .restart, .scale, .resize, .pause, .resume, .trigger, .suspend, .unsuspend, .cordon, .uncordon, .reconcile, .fluxSuspend, .fluxResume, .refresh,
        .hardRefresh, .autoSyncOff, .autoSyncOn, .terminateOperation, .fluxForce, .recreate, .evict, .removeFinalizers, .forceDelete, .delete,
    ]

    /// What a write key means: the object the detail shows, while it
    /// shows one; else the list's one selected row.
    package var writeTarget: KubeObjectRef? {
        // The GitOps section: its row picked (gitops.md 2.7).
        if section == .gitops { return gitOpsSelectedRef }
        if let detail { return detail.ref }
        guard selection.count == 1, let id = selection.first, rows.contains(where: { $0.id == id }) else { return nil }
        return ref(for: id)
    }

    /// One row picked: its writes; several, those they take together (K8S-G1).
    package func writeVerbs(for picked: [KubeRow]) -> [ResourceVerb] {
        if picked.count > 1 { return bulkWriteVerbs(for: picked) }
        guard picked.count == 1, let row = picked.first, let ref = ref(for: row.id.description) else { return [] }
        return writeVerbs(for: ref)
    }

    /// The object's writes — its detail's buttons and its right-click
    /// menu — each greyed with why: a read-only context (its `writable`
    /// setting), the access review's no (asked as the verbs are shown).
    package func writeVerbs(for ref: KubeObjectRef) -> [ResourceVerb] {
        guard let context = model.contexts.context(named: ref.context) else { return [] }
        return Self.writeVerbOrder.filter { KubeWriteCheck.offered($0, on: ref.kind) }.map { verb in
            let key: String? =
                switch verb {
                case .delete: KubernetesKey.delete.key
                case .restart, .recreate, .reconcile, .refresh: KubernetesKey.restart.key
                case .scale: KubernetesKey.scaleTo.key
                case .pause, .resume, .suspend, .unsuspend, .fluxSuspend, .fluxResume: KubernetesKey.pause.key
                case .trigger: KubernetesKey.trigger.key
                case .cordon, .uncordon: KubernetesKey.cordon.key
                default: nil
                }
            let place: ResourceVerb.Place =
                switch verb {
                case .delete: .remove
                case .restart, .scale, .pause, .resume, .trigger, .suspend, .unsuspend, .cordon, .uncordon, .reconcile, .fluxSuspend, .fluxResume, .refresh:
                    .button
                default: .more
                }
            return ResourceVerb(
                title: verb.title, label: verb.label, symbol: verb.symbol, place: place, key: key, unavailable: writeUnavailable(verb, context, ref),
                group: 5
            ) { [weak self] in
                guard let self else { return }
                switch verb {
                case .scale: self.openScaleSheet(ref)
                case .resize: self.openResizeSheet(ref)
                default: self.write(verb, on: ref)
                }
            }
        }
    }

    /// Why `verb` can't be done on the object now; nil when it can. Asks
    /// the access review when its answer isn't known.
    package func writeUnavailable(_ verb: KubeWriteVerb, _ context: KubeContext, _ ref: KubeObjectRef) -> String? {
        let rule = KubeWriteCheck.rule(verb, for: context, kind: ref.kind)
        if let refused = rule.refused { return refused }
        if let (toggle, on) = verb.toggle, let state = knownState(toggle, of: ref), state == on {
            return toggle.already(on, KubeWriteOutcome.spoken(ref))
        }
        if let why = argoKnownUnavailable(verb, ref) { return why }
        guard let access = rule.access else { return nil }
        let namespace = ref.namespace ?? ""
        let state = model.writeAccess.state(context.name, namespace: namespace, access)
        if state == .unknown { model.writeAccess.check(context, namespace: namespace, access) }
        return state.unavailable(access, namespace: namespace, review: true)
    }

    /// One row picked on a writable context: its verbs' reviews asked,
    /// so the menu is ready.
    package func askWriteAccess(for ids: Set<String>) {
        guard ids.count == 1, let id = ids.first, let ref = ref(for: id), let context = model.contexts.context(named: ref.context),
            context.isWritable
        else { return }
        for verb in Self.writeVerbOrder where KubeWriteCheck.offered(verb, on: ref.kind) {
            if let access = KubeWriteCheck.rule(verb, for: context, kind: ref.kind).access {
                model.writeAccess.check(context, namespace: ref.namespace ?? "", access)
            }
        }
    }

    // MARK: Keys

    /// ⌫: delete the object.
    package func deleteKey() -> Bool {
        if writeTarget == nil, bulkKey(.delete) { return true }
        guard let ref = writeTarget, KubeWriteCheck.offered(.delete, on: ref.kind) else { return false }
        write(.delete, on: ref)
        return true
    }

    /// `r`: a rollout restarted; a pod deleted so its controller makes it
    /// again; a Flux object reconciled, an Argo CD Application refreshed.
    package func restartKey() -> Bool {
        if writeTarget == nil, bulkKey(.restart) { return true }
        guard let ref = writeTarget else { return false }
        if let verb = [KubeWriteVerb.recreate, .restart, .reconcile, .refresh].first(where: { KubeWriteCheck.offered($0, on: ref.kind) }) {
            write(verb, on: ref)
        } else {
            return false
        }
        return true
    }

    /// `+`, `-`: by one; `=` (nil): the sheet.
    package func scaleKey(_ change: KubeScaleChange?) -> Bool {
        guard let ref = writeTarget, KubeWriteCheck.offered(.scale, on: ref.kind) else { return false }
        if let change { write(.scale, on: ref, scale: change) } else { openScaleSheet(ref) }
        return true
    }

    /// `p`: a Deployment's rollout paused or resumed, a CronJob suspended
    /// or resumed, Flux's reconciliation of one suspended or resumed —
    /// whichever it isn't, as far as is known now (a CronJob's row says; a
    /// Deployment's or a Flux object's is read after its access review).
    package func pauseKey() -> Bool {
        guard let ref = writeTarget else { return false }
        guard let pair = [KubeWriteVerb.pause, .suspend, .fluxSuspend].first(where: { KubeWriteCheck.offered($0, on: ref.kind) }) else {
            return false
        }
        toggleWrite(pair, on: ref)
        return true
    }

    /// `s`: a CronJob run now — a Job made from its template; an Argo CD
    /// Application synced, by argocd in a tab.
    package func triggerKey() -> Bool {
        guard let ref = writeTarget else { return false }
        if KubeWriteCheck.offered(.trigger, on: ref.kind) {
            write(.trigger, on: ref)
        } else if KubeTabWrite.offered(.argoSync, on: ref.kind) {
            runTabWrite(.argoSync, on: ref)
        } else {
            return false
        }
        return true
    }

    /// `u`: a node cordoned, or uncordoned if it is.
    package func cordonKey() -> Bool {
        guard let ref = writeTarget, KubeWriteCheck.offered(.cordon, on: ref.kind) else { return false }
        toggleWrite(.cordon, on: ref)
        return true
    }

    /// `verb` or its opposite, by the state known now; either way turned
    /// round if the object read says otherwise (the access review is the
    /// same for both) — the row may be behind it: the watch's coalescing,
    /// a watch stale after sleep.
    private func toggleWrite(_ verb: KubeWriteVerb, on ref: KubeObjectRef) {
        guard let (toggle, on) = verb.toggle, let opposite = verb.opposite else { return write(verb, on: ref) }
        let state = knownState(toggle, of: ref)
        write(state == on ? opposite : verb, on: ref, toggles: true)
    }

    /// What the detail's own read of an Argo CD Application already says
    /// (K8S-G3): auto-sync on or off, an operation running or not. Nil
    /// while the detail shows another object, or hasn't read it; the write
    /// reads it again either way.
    package func argoKnownUnavailable(_ verb: KubeWriteVerb, _ ref: KubeObjectRef) -> String? {
        guard [.autoSyncOff, .autoSyncOn, .terminateOperation].contains(verb), let shown = detail, Self.sameObject(shown.ref, ref),
            let object = shown.gitOps?.object, object.role == .application
        else { return nil }
        return Self.argoUnavailable(verb, autoSync: object.autoSync?.enabled == true, operation: object.operation?.phase)
    }

    /// Why an Application's verb has nothing to do, by what was read. Pure.
    package static func argoUnavailable(_ verb: KubeWriteVerb, autoSync: Bool, operation: String?) -> String? {
        switch verb {
        case .autoSyncOff where !autoSync: "Auto-sync is off already."
        case .autoSyncOn where autoSync: "Auto-sync is on already."
        case .terminateOperation where operation != "Running": "No operation is running."
        default: nil
        }
    }

    /// What the page already knows of a state: the row's cells, where the
    /// server's columns say it — they follow the watch. Not the detail's
    /// object: it is read once as the detail opens, and a pause from its
    /// own button would leave it saying the opposite.
    package func knownState(_ toggle: KubeWriteToggle, of ref: KubeObjectRef) -> Bool? {
        guard ref.context == model.selectedName, ref.kind.fullName == model.kind.fullName,
            let row = model.rows[KubeRowID(namespace: ref.namespace, name: ref.name)]
        else { return nil }
        let columns = model.rows.columns
        var cells: [String: String] = [:]
        for name in ["Suspend", "Status"] { if let cell = row.cell(name, in: columns) { cells[name] = cell.text } }
        return toggle.state(cells: cells)
    }

    // MARK: The namespace sheet

    /// The namespaces kind as the context serves it (its verbs).
    package var namespacesKind: KubeResourceKind {
        model.selectedName.flatMap { model.knownDiscovery(of: $0)?.kind("namespaces") } ?? .namespaces
    }

    /// `N`, the palette's New Namespace…: the sheet, on a context that
    /// may take one — refused with why on one that can't.
    @discardableResult
    package func openNamespaceSheet() -> Bool {
        writeStatus = nil
        guard let context = model.selected else { return false }
        if let refused = KubeWriteCheck.rule(.createNamespace, for: context, kind: namespacesKind).refused {
            writeStatus = .failed(refused)
            return true
        }
        namespaceDraft = KubeNamespaceDraft(context: context.name)
        return true
    }

    package func closeNamespaceSheet() {
        namespaceDraft = nil
        giveListTheKeyboard()
    }

    /// The sheet's Create: a DNS label — then the write's own confirmation.
    package func confirmNamespace() {
        guard let draft = namespaceDraft else { return }
        let name = draft.name.trimmingCharacters(in: .whitespaces)
        if let problem = KubeNamespaceName.problem(name) {
            namespaceDraft?.problem = problem
            return
        }
        namespaceDraft = nil
        giveListTheKeyboard()
        write(.createNamespace, on: KubeObjectRef(context: draft.context, kind: namespacesKind, namespace: nil, name: name))
    }

    // MARK: The scale sheet

    package func openScaleSheet(_ ref: KubeObjectRef) {
        writeStatus = nil
        guard let context = model.contexts.context(named: ref.context) else { return }
        if let refused = KubeWriteCheck.rule(.scale, for: context, kind: ref.kind).refused {
            writeStatus = .failed(refused)
            return
        }
        scaleDraft = KubeScaleDraft(ref: ref)
        guard let client = model.client(for: ref.context) else { return }
        Task { [weak self] in
            let current = try? await client.replicas(ref)
            guard let self, self.scaleDraft?.ref == ref, self.scaleDraft?.current == nil else { return }
            self.scaleDraft?.current = current
            if self.scaleDraft?.replicas.isEmpty == true, let current { self.scaleDraft?.replicas = String(current) }
        }
    }

    package func closeScaleSheet() {
        scaleDraft = nil
        giveListTheKeyboard()
    }

    /// The sheet's Scale: a whole number, 0 to 10,000 — then the write's
    /// own confirmation.
    package func confirmScale() {
        guard let draft = scaleDraft else { return }
        guard let replicas = Int(draft.replicas.trimmingCharacters(in: .whitespaces)), (0...10_000).contains(replicas) else {
            scaleDraft?.problem = "A whole number of replicas, 0 to 10000."
            return
        }
        scaleDraft = nil
        giveListTheKeyboard()
        write(.scale, on: draft.ref, scale: .to(replicas))
    }

    // MARK: The resize sheet

    /// Resize in Place…: the pod's containers' values read into the sheet
    /// — on a server that resizes in place and a writable context; refused
    /// with why elsewhere. `suggested`: Sizing's values, typed over the
    /// pod's once read (K8S-G11) — checked and confirmed as any others.
    package func openResizeSheet(_ ref: KubeObjectRef, suggested: [KubeContainerResources]? = nil) {
        writeStatus = nil
        guard let context = model.contexts.context(named: ref.context) else { return }
        if let refused = KubeWriteCheck.rule(.resize, for: context, kind: ref.kind).refused {
            writeStatus = .failed(refused)
            return
        }
        resizeDraft = KubeResizeDraft(ref: ref, suggested: suggested)
        guard let client = model.client(for: ref.context) else { return }
        Task { [weak self] in
            let read: Result<([KubeContainerResources], [KubeContainerResources]), Error>
            do {
                let pod = try await client.object(ref.kind, namespace: ref.namespace, name: ref.name).json
                read = .success((KubeResize.containers(of: pod), KubeResize.initContainers(of: pod)))
            } catch {
                read = .failure(error)
            }
            guard let self, self.resizeDraft?.ref == ref, self.resizeDraft?.current == nil else { return }
            switch read {
            case .success(let (containers, _)) where containers.isEmpty:
                self.resizeDraft?.problem = "\(KubeWriteOutcome.spoken(ref)) has no container to resize."
            case .success(let (containers, others)):
                self.resizeDraft?.others = others
                self.resizeDraft?.current = containers
                if self.resizeDraft?.typed.isEmpty == true {
                    self.resizeDraft?.typed = self.resizeDraft?.suggested.map { KubeSizing.prefilled(containers, with: $0) } ?? containers
                }
            case .failure(let error):
                self.resizeDraft?.problem = "Couldn't read \(KubeWriteOutcome.spoken(ref)): \(KubernetesModel.said(error))"
            }
        }
    }

    package func closeResizeSheet() {
        resizeDraft = nil
        giveListTheKeyboard()
    }

    /// The sheet's Resize: what is typed checked against what was read —
    /// then the write's own confirmation. While another write is being
    /// checked, said in the sheet, the values kept.
    package func confirmResize() {
        guard let draft = resizeDraft, let current = draft.current else { return }
        guard writeChecking == nil else {
            resizeDraft?.problem = "Another write is being checked: try again once it is asked or done."
            return
        }
        switch KubeResize.plan(current: current, typed: draft.typed, others: draft.others) {
        case .failure(let refused):
            resizeDraft?.problem = refused.reason
        case .success(let changes):
            resizeDraft = nil
            giveListTheKeyboard()
            write(.resize, on: draft.ref, resize: changes)
        }
    }

    // MARK: The guard path

    /// `verb` on the object, by the one path every write takes. `toggles`:
    /// a key's pause, suspend or cordon, turned to its opposite when the
    /// object read says it is so already. While another write is between
    /// its key and its confirmation, nothing.
    package func write(_ verb: KubeWriteVerb, on ref: KubeObjectRef, scale: KubeScaleChange? = nil, resize: [KubeResize.Change] = [], toggles: Bool = false) {
        guard writeChecking == nil else { return }
        writeStatus = nil
        guard let context = model.contexts.context(named: ref.context) else {
            writeStatus = .failed("No context called \(ref.context).")
            return
        }
        let first = KubeWriteCheck.rule(verb, for: context, kind: ref.kind)
        if let refused = first.refused {
            writeStatus = .failed(refused)
            return
        }
        guard let client = model.client(for: ref.context) else {
            writeStatus = .failed("Kubernetes is off, or the context is gone.")
            return
        }
        let namespace = ref.namespace ?? ""
        let object = KubeWriteOutcome.spoken(ref)
        let discovery = model.knownDiscovery(of: ref.context)
        let suffix = jobSuffix
        writeChecks += 1
        let token = writeChecks
        writeChecking = token
        writeStatus = .working("Checking… \(object)")
        Task { [weak self] in
            defer { self?.endChecking(token) }
            // The access review first: nothing is read or asked before it says yes.
            if let access = first.access {
                let answer = await self?.model.writeAccess.answer(context, namespace: namespace, access) ?? .failed("")
                guard let self else { return }
                if let why = KubeAccessState.answered(answer).unavailable(access, namespace: namespace, review: true) {
                    self.writeStatus = .failed(why)
                    return
                }
            }
            // What the confirmation says: metadata only (never a Secret's
            // values), the replicas, a state's spec field, a CronJob's
            // template, a namespace's counts.
            var facts = KubeWriteFacts(verb: verb)
            facts.reviewed = context
            do {
                switch verb {
                case .recreate, .removeFinalizers: facts.meta = try await client.metadata(ref)
                case .scale:
                    let current = try await client.replicas(ref)
                    facts.from = current
                    switch scale {
                    case .by(let step): facts.to = max(0, current + step)
                    case .to(let count): facts.to = count
                    case nil: facts.to = current
                    }
                case .pause, .resume, .suspend, .unsuspend, .cordon, .uncordon, .fluxSuspend, .fluxResume:
                    guard let (toggle, on) = verb.toggle else { break }
                    let read = try await client.specRead(ref)
                    if toggle.state(of: read.object) == on {
                        // Its access review is the opposite's too.
                        guard toggles, let opposite = verb.opposite else {
                            self?.writeStatus = .failed(toggle.already(on, object))
                            return
                        }
                        facts.verb = opposite
                    }
                    // Resuming on production applies whatever its source holds now: said, from the same read.
                    if facts.verb == .fluxResume, context.isProduction {
                        facts.resume = await client.fluxResume(read, ref: ref, discovery: discovery)
                    }
                case .trigger:
                    let job = KubeWrites.manualJobName(ref.name, suffix: suffix())
                    let cronJob = try await client.specRead(ref)
                    guard let request = KubeWrites.trigger(ref, cronJob: cronJob.object, job: job) else {
                        self?.writeStatus = .failed("\(object) has no jobTemplate to make a Job from.")
                        return
                    }
                    facts.job = job
                    facts.request = request
                case .resize:
                    // Against the pod as it is now: a value changed meanwhile is said as it is.
                    // Planned again on it, so what the read makes wrong is refused before the confirmation.
                    let pod = try await client.object(ref.kind, namespace: ref.namespace, name: ref.name).json
                    let rebased = KubeResize.rebase(resize, on: KubeResize.containers(of: pod), others: KubeResize.initContainers(of: pod))
                    guard let rebased else {
                        self?.writeStatus = .failed("\(object)'s containers changed meanwhile: nothing was sent — look again.")
                        return
                    }
                    let changes: [KubeResize.Change]
                    switch rebased {
                    case .success(let planned): changes = planned
                    case .failure(let refused):
                        self?.writeStatus = .failed("\(object) changed meanwhile, nothing was sent: \(refused.reason)")
                        return
                    }
                    guard !changes.isEmpty else {
                        self?.writeStatus = .failed("\(object) has those values already.")
                        return
                    }
                    facts.resize = changes
                case .delete where KubeWriteCheck.isNamespace(ref.kind):
                    facts.contents = await client.contents(of: ref.name, discovery: discovery)
                    facts.gitOpsHeld = await client.gitOpsHeld(in: ref.name, discovery: discovery)
                case .delete where KubeGitOpsDelete.tool(ref.kind) != nil:
                    // Read after the review, bounded; a failed read is the worst case, not a refusal.
                    facts.gitOps = await client.gitOpsDelete(ref)
                case .terminateOperation:
                    // Only a running operation: one ended meanwhile is refused here, and by the patch's test.
                    let read = try await client.specRead(ref)
                    guard KubeGitOps.operationGoing(read.object) == "Running" else {
                        self?.writeStatus = .failed(
                            KubeGitOps.operationGoing(read.object) == "Terminating"
                                ? "\(object)'s operation is being terminated already." : "No operation is running on \(object): nothing to terminate.")
                        return
                    }
                case .autoSyncOff, .autoSyncOn:
                    let read = KubeGitOps.ArgoAutoSync(try await client.specRead(ref).object)
                    facts.autoSync = read
                    if read.enabled == (verb == .autoSyncOn) {
                        guard toggles else {
                            self?.writeStatus = .failed("Auto-sync of \(object) is \(read.enabled ? "on" : "off") already.")
                            return
                        }
                        facts.verb = verb == .autoSyncOn ? .autoSyncOff : .autoSyncOn
                    }
                case .reconcile, .fluxForce:
                    // flux reconcile refuses a suspended one: its controller would ignore the ask.
                    let read = try await client.specRead(ref)
                    if KubeWriteToggle.suspended.state(of: read.object) {
                        self?.writeStatus = .failed(KubeGitOps.suspended(object))
                        return
                    }
                default: break
                }
            } catch {
                self?.writeStatus = .failed("Couldn't read \(object): \(KubernetesModel.said(error))")
                return
            }
            guard let self else { return }
            if verb == .removeFinalizers, facts.meta?.finalizers.isEmpty == true {
                self.writeStatus = .failed("\(object) has no finalizers.")
                return
            }
            if verb == .scale, let from = facts.from, from == facts.to {
                self.writeStatus = .failed("\(object) has \(from) replicas already.")
                return
            }
            self.endChecking(token)
            self.confirm(ref, facts)
        }
    }

    package static let writeContextChanged = "The context changed while it was asked (another cluster, user or class): nothing was changed."

    /// Whether `now` is the cluster, user and class the facts were read on.
    package static func sameAsReviewed(_ facts: KubeWriteFacts, _ now: KubeContext) -> Bool {
        facts.reviewed.map { KubernetesModel.sameAccess($0, now) } ?? false
    }

    package func endChecking(_ token: Int) {
        if writeChecking == token { writeChecking = nil }
    }

    /// The confirmation, made against the context as it stands now (its
    /// switch may have changed while the review was asked).
    private func confirm(_ ref: KubeObjectRef, _ facts: KubeWriteFacts) {
        guard let context = model.contexts.context(named: ref.context) else {
            writeStatus = .failed("The context is gone: nothing was changed.")
            return
        }
        guard Self.sameAsReviewed(facts, context) else {
            writeStatus = .failed(Self.writeContextChanged)
            return
        }
        let rule = KubeWriteCheck.rule(
            facts.verb, for: context, kind: ref.kind, replicas: facts.to, gitOps: facts.gitOps, held: facts.gitOpsHeld, resume: facts.resume, autoSync: facts.autoSync)
        if let refused = rule.refused {
            writeStatus = .failed(refused)
            return
        }
        writeStatus = nil
        // One of an Argo CD app's objects opened from its detail read from marks: Argo CD may undo it (gitops.md 14.2.3).
        let confirmation = KubeWriteConfirmation.make(
            facts.verb, ref, context: context, rule: rule, from: facts.from, to: facts.to, meta: facts.meta, job: facts.job, contents: facts.contents,
            resize: facts.resize, discovery: model.knownDiscovery(of: ref.context), note: markedUndone(facts.verb, on: ref), autoSync: facts.autoSync)
        actions?.confirmWrite(confirmation) { [weak self] answer in
            guard let self else { return }
            guard confirmation.accepts(answer.typed) else {
                self.writeStatus = .failed("The name typed wasn't \(confirmation.typedName ?? ref.name): nothing was changed.")
                return
            }
            self.send(ref, facts)
        }
    }

    /// The request, through the context as it is now: writes turned off
    /// while the confirmation showed stop it here (and at the proxies).
    private func send(_ ref: KubeObjectRef, _ facts: KubeWriteFacts) {
        let verb = facts.verb
        guard let context = model.contexts.context(named: ref.context), let client = model.client(for: ref.context) else {
            writeStatus = .failed("The context is gone: nothing was changed.")
            return
        }
        // The kubeconfig read again while the confirmation showed may point
        // the name at another cluster or user: the review was for this one.
        guard Self.sameAsReviewed(facts, context) else {
            writeStatus = .failed(Self.writeContextChanged)
            return
        }
        if let refused = KubeWriteCheck.rule(verb, for: context, kind: ref.kind, replicas: facts.to).refused {
            writeStatus = .failed(refused)
            return
        }
        let request: KubeWriteRequest
        switch verb {
        case .delete, .recreate: request = KubeWrites.delete(ref)
        case .forceDelete: request = KubeWrites.delete(ref, gracePeriod: 0)
        case .removeFinalizers: request = KubeWrites.removeFinalizers(ref, finalizers: facts.meta?.finalizers ?? [])
        case .evict: request = KubeWrites.evict(ref)
        case .restart: request = KubeWrites.restart(ref, at: clock())
        case .scale: request = KubeWrites.scale(ref, replicas: facts.to ?? 0)
        case .resize: request = KubeResize.request(ref, facts.resize)
        case .pause, .resume, .suspend, .unsuspend, .cordon, .uncordon:
            guard let (toggle, on) = verb.toggle else { return }
            request = KubeWrites.toggle(ref, toggle, on: on)
        case .trigger:
            guard let made = facts.request else { return }
            request = made
        case .createNamespace: request = KubeWrites.createNamespace(ref)
        case .reconcile: request = KubeGitOps.reconcile(ref, at: clock())
        case .fluxSuspend: request = KubeGitOps.suspend(ref)
        case .fluxResume: request = KubeGitOps.resume(ref, at: clock())
        case .refresh: request = KubeGitOps.refresh(ref)
        case .hardRefresh: request = KubeGitOps.hardRefresh(ref)
        case .terminateOperation: request = KubeGitOps.terminate(ref)
        case .autoSyncOff, .autoSyncOn: request = KubeGitOps.autoSync(ref, on: verb == .autoSyncOn, read: facts.autoSync ?? KubeGitOps.ArgoAutoSync())
        case .fluxForce: request = KubeGitOps.force(ref, at: clock())
        }
        writeStatus = .working("\(verb.label)… \(KubeWriteOutcome.spoken(ref))")
        Task { [weak self] in
            do {
                try await client.write(request)
                var said = KubeWriteOutcome.done(verb, ref, from: facts.from, replicas: facts.to, job: facts.job)
                // Its rollout followed until it settles, the tab marked then (K8S-N1).
                if KubeFollows.followsAfter(verb), KubeFollows.shared.followAfterWrite(ref) { said += " — following its rollout" }
                self?.writeStatus = .done(said)
            } catch {
                self?.writeStatus = .failed(KubeWriteOutcome.failed(verb, ref, error))
            }
        }
    }
}
