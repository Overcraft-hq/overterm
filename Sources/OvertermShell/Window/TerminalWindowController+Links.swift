import AppKit

/// What an `overterm://` link does (`OvertermLink`): a tab selected, Settings
/// opened — at once, neither changes anything —, a folder or a pull
/// request's review opened once asked. One at a time: a link that comes
/// while a question is up is not queued behind it, it is refused.
extension TerminalWindowController {
    package func open(link text: String) {
        switch OvertermLink.parse(text) {
        case .failure(let problem): refuseLink(problem.text)
        case .success(let link): follow(link)
        }
    }

    private func refuseLink(_ why: String) {
        inAppNotice.show(InAppNotice(tab: nil, title: "A link was ignored", text: why))
    }

    private func follow(_ link: OvertermLink) {
        guard window?.attachedSheet == nil else { return refuseLink("Answer the question on screen first, then open it again.") }
        switch link {
        case .tab(let id, let name): selectLinkedTab(id: id, name: name)
        case .setting(let name): openLinkedSetting(name)
        case .folder(let path): askToOpenFolder(path)
        case .review(let repository, let number): askToReview(repository, number)
        }
    }

    private func bringForward() {
        window?.makeKeyAndOrderFront(nil)
        if !AppEnvironment.isIsolated { NSApp.activate(ignoringOtherApps: true) }
    }

    private func selectLinkedTab(id: UUID?, name: String?) {
        if let id, let owner = WindowList.owner(ofTab: id) {
            owner.openInAppNotice(id)
            return owner.bringForward()
        }
        let named =
            name.map { name in
                WindowList.tabs(first: self).filter { $0.title.localizedCaseInsensitiveCompare(name) == .orderedSame }
            } ?? []
        guard named.count == 1, let owner = WindowList.owner(ofTab: named[0].id) else {
            return refuseLink(named.isEmpty ? "The tab it names isn't open." : "\(named.count) open tabs have the name it gives.")
        }
        owner.openInAppNotice(named[0].id)
        owner.bringForward()
    }

    private func openLinkedSetting(_ name: String?) {
        guard let name else {
            openSettings()
            return bringForward()
        }
        if let spec = SettingsSchema.byKey[name] {
            openSettings(spec.section, focus: spec.key)
        } else if let section = SettingsSection(rawValue: name) {
            openSettings(section)
        } else {
            return refuseLink("This version has no setting of that name.")
        }
        bringForward()
    }

    /// `asker`: a link, or a shortcut (`ShortcutActions`).
    func askToOpenFolder(_ path: String, asker: String = "A link") {
        guard window?.attachedSheet == nil else { return refuseLink("Answer the question on screen first, then open it again.") }
        // Where it really is: a link through /tmp/x could name one place and open another.
        let folder = URL(fileURLWithPath: path, isDirectory: true).resolvingSymlinksInPath()
        var isDirectory: ObjCBool = false
        guard FileManager.default.fileExists(atPath: folder.path, isDirectory: &isDirectory), isDirectory.boolValue,
            OvertermLink.isShowable(folder.path)
        else { return refuseLink("The folder it names isn't on this Mac.") }
        ask(
            WriteConfirmation(
                title: "Open this folder in a new tab?", scope: (folder.path as NSString).abbreviatingWithTildeInPath,
                detail: "\(asker) asks for it. A shell starts there; nothing is run in it. Open only a folder you know.", button: "Open Folder")
        ) { [weak self] in self?.open([folder]) }
    }

    private func askToReview(_ repository: String, _ number: Int) {
        guard let wanted = GitRemoteURL("https://github.com/\(repository)") else { return refuseLink("The repository it names can't be read.") }
        var roots: [URL] = []
        for tab in WindowList.tabs(first: self) {
            if let root = tab.checkoutSource?.root.standardizedFileURL, !roots.contains(root) { roots.append(root) }
        }
        Task { [weak self] in
            for root in roots {
                guard let remotes = try? await Git.run(["config", "--get-regexp", "^remote\\."], in: root, success: [0, 1], timeout: 5),
                    OvertermLink.reviewed(remotes: remotes) == wanted
                else { continue }
                guard let self else { return }
                guard self.window?.attachedSheet == nil else { return self.refuseLink("Answer the question on screen first, then open it again.") }
                return self.ask(
                    WriteConfirmation(
                        title: "Open a review of pull request #\(number)?", scope: "\(wanted) · \((root.path as NSString).abbreviatingWithTildeInPath)",
                        detail: "A link asks for it. gh reads the pull request; nothing is checked out or changed.", button: "Open Review")
                ) { [weak self] in
                    _ = self?.openReview(.pullRequest(number: number), in: root)
                }
            }
            self?.refuseLink("No open tab is in \(repository). Open its checkout first.")
        }
    }

    private func ask(_ question: WriteConfirmation, _ then: @escaping @MainActor () -> Void) {
        guard let window else { return }
        bringForward()
        Task {
            guard await question.ask(on: window) != nil else { return }
            then()
        }
    }

    /// File ▸ Copy Link to Tab.
    @objc package func copyTabLink(_ sender: Any?) {
        guard let tab = store.selected else { return NSSound.beep() }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(OvertermLink.toTab(id: tab.id, name: tab.title), forType: .string)
        blocks(of: tab.terminal).say("Link to this tab copied", done: true)
    }
}
