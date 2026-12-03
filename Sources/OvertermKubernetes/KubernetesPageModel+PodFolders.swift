import Foundation

// MARK: A pod's Files tab (K8S-G4)

/// The folders of a pod's container, listed through `kubectl exec` — one
/// path, as a shell's is:
/// 1. the process class check (`KubeProcessCheck`, `.listFiles`): refused
///    where the context's `shells` is off; asked on production;
/// 2. `kubectl auth can-i create pods/exec`;
/// 3. on production, the listing asked in the window, every time, naming
///    the context, namespace, pod, container and folder — and never read
///    in the background: the tab waits for the press;
/// 4. `kubectl exec … -- sh -c <the listing script> overterm-ls FOLDER`
///    (`KubePodFolder`), the context's kubectl and environment.
extension KubernetesPageModel {
    /// The Files tab shown: its first folder listed, unless it is on production.
    package func showPodFiles() {
        guard let files = detail?.files else { return }
        guard files.podKnown else {
            files.whenRead = { [weak self] in self?.showPodFiles() }
            return
        }
        switch files.state {
        case .idle: listPodFolder(nil)
        default: break
        }
    }

    /// `folder` listed (nil: the one shown, or where the container starts).
    package func listPodFolder(_ folder: String?) {
        guard let detail, let files = detail.files, let namespace = detail.ref.namespace else { return }
        let ref = detail.ref
        guard let context = model.contexts.context(named: ref.context) else {
            files.refuse("No context called \(ref.context).")
            return
        }
        let rule = KubeProcessCheck.rule(.listFiles, for: context)
        if let refused = rule.refused {
            files.refuse(refused)
            return
        }
        let target = folder ?? files.startFolder
        let request = KubePodFolderRequest(pod: ref.name, namespace: namespace, container: files.container, folder: target)
        guard rule.confirm else {
            run(request, files: files, context: context, rule: rule)
            return
        }
        // Production: a press, then the question, every listing.
        guard folder != nil || files.state != .idle else {
            files.wait(at: target)
            return
        }
        // What was listed stays shown while the next one is asked.
        if files.state == .waiting { files.wait(at: target) }
        let line = KubePodFolder.said(pod: request.pod, container: request.container, namespace: namespace, context: context.name, folder: target)
        let confirmation = KubeWriteConfirmation(
            verb: nil, title: "List \(target) in pod \(namespace)/\(ref.name)?",
            scope: KubeWriteConfirmation.productionMark + context.name + " · namespace \(namespace)",
            detail: "Listing a folder runs a command in the container (kubectl exec, its sh): it reads, it changes nothing.\n\(line)",
            button: "List", typedName: nil, production: true, kubectl: line)
        actions?.confirmWrite(confirmation) { [weak self, weak files] _ in
            guard let self, let files, self.detail?.files === files else { return }
            guard let now = self.model.contexts.context(named: context.name), KubernetesModel.sameAccess(context, now) else {
                files.refuse(KubernetesPageModel.contextChanged)
                return
            }
            self.run(request, files: files, context: now, rule: KubeProcessCheck.rule(.listFiles, for: now))
        }
    }

    private func run(_ request: KubePodFolderRequest, files: KubePodFilesSession, context: KubeContext, rule: KubeProcessRule) {
        if let refused = rule.refused {
            files.refuse(refused)
            return
        }
        let model = self.model
        files.list(request.folder) {
            if let access = rule.access {
                let answer = await model.access.answer(context, namespace: request.namespace, access)
                if let why = KubeAccessState.answered(answer).unavailable(access, namespace: request.namespace) { return .refused(why) }
            }
            return await model.podFolderRun(context, request)
        }
    }
}
