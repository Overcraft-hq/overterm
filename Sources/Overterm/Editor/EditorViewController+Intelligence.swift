import AppKit

/// Every editor hears every server's diagnostics: one registry, any number
/// of windows. Each takes the ones for files it has open.
extension Notification.Name {
    package static let editorDiagnostics = Notification.Name("OvertermEditorDiagnostics")
    /// A buffer's problems changed, whoever set them — a server, Terraform's
    /// validate, a manifest's check: an open problems list lists them again.
    package static let editorProblemsChanged = Notification.Name("OvertermEditorProblemsChanged")
    /// A language server that was kept from starting may start now.
    package static let languageServersMayStart = Notification.Name("OvertermLanguageServersMayStart")
    /// A language server, the object, was stopped and is none any more.
    package static let languageServerStopped = Notification.Name("OvertermLanguageServerStopped")
}

extension EditorViewController {
    // MARK: Servers

    /// The language server for the buffer's file — nil when Settings turns
    /// them off, or the language has none on this machine.
    package func server(for buffer: EditorBuffer) -> LanguageServer? {
        // A cluster object's YAML is no file: no server hears of it.
        guard Settings.shared.editorLanguageServers, let url = buffer.url, buffer.document.unavailable == nil, !buffer.document.isVirtual else { return nil }
        if let cached = buffer.server, cached.state == .running || cached.state == .starting { return cached }
        // None yet, or it died: the registry restarts it (once) or gives up.
        Self.routeDiagnostics()
        buffer.server = LanguageServers.shared.server(for: url)
        return buffer.server
    }

    package func serverName(for buffer: EditorBuffer) -> String? {
        guard buffer.serverOpen, let server = server(for: buffer) else { return nil }
        var name = server.command.executable.lastPathComponent
        // node runs the JavaScript servers: name the script, not node.
        if name == "node", let script = server.command.arguments.first { name = (script as NSString).lastPathComponent }
        return Self.displayName(ofServer: name)
    }

    /// "gopls", not "gopls_0.23.0_go_1.27.0" (Zed's download) or "vtsls.js".
    package static func displayName(ofServer file: String) -> String {
        var name = file.hasSuffix(".js") ? String(file.dropLast(3)) : file
        if let version = name.range(of: #"[_-]v?[0-9]"#, options: .regularExpression) { name = String(name[..<version.lowerBound]) }
        return name.isEmpty ? file : name
    }

    private static var routing = false

    /// Once per run: the registry's diagnostics become a notification.
    private static func routeDiagnostics() {
        guard !routing else { return }
        routing = true
        LanguageServers.shared.onDiagnostics = { url, diagnostics in
            NotificationCenter.default.post(name: .editorDiagnostics, object: nil, userInfo: ["url": url, "diagnostics": diagnostics])
        }
    }

    package func observeDiagnostics() {
        NotificationCenter.default.addObserver(forName: .editorDiagnostics, object: nil, queue: .main) { [weak self] note in
            guard let url = note.userInfo?["url"] as? URL, let diagnostics = note.userInfo?["diagnostics"] as? [LSP.Diagnostic] else { return }
            MainActor.assumeIsolated { self?.receive(diagnostics, for: url) }
        }
        NotificationCenter.default.addObserver(forName: .editorProblemsChanged, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.problemsListNeedsRefresh() }
        }
        NotificationCenter.default.addObserver(forName: .languageServersMayStart, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self else { return }
                for buffer in self.buffers where !buffer.serverOpen { self.openOnServer(buffer) }
            }
        }
        NotificationCenter.default.addObserver(forName: .languageServerStopped, object: nil, queue: .main) { [weak self] notice in
            nonisolated(unsafe) let stopped = notice.object as? LanguageServer
            MainActor.assumeIsolated { self?.serverStopped(stopped) }
        }
    }

    /// What it said of the files is gone with it; another one is told of them anew.
    private func serverStopped(_ server: LanguageServer?) {
        guard let server else { return }
        for buffer in buffers where buffer.server === server {
            buffer.server = nil
            buffer.serverOpen = false
            buffer.diagnostics = []
        }
        if let buffer = active {
            textView.diagnostics = buffer.diagnostics
            updateProblemLines()
        }
        updateStatus()
    }

    private func receive(_ diagnostics: [LSP.Diagnostic], for url: URL) {
        let key = url.standardizedFileURL.resolvingSymlinksInPath()
        guard let buffer = buffers.first(where: { $0.url?.standardizedFileURL.resolvingSymlinksInPath() == key }) else { return }
        let starts = LineIndex.starts(of: buffer.storage.string as NSString)
        let length = buffer.storage.length
        buffer.diagnostics = diagnostics.map { diagnostic in
            let start = Self.offset(of: diagnostic.range.start, starts: starts, length: length)
            let end = max(start, Self.offset(of: diagnostic.range.end, starts: starts, length: length))
            let severity = EditorDiagnostic.Severity(rawValue: diagnostic.level.rawValue) ?? .error
            return EditorDiagnostic(
                range: NSRange(location: start, length: end - start), severity: severity, message: diagnostic.message,
                source: diagnostic.source)
        }
        guard buffer === active else { return }
        textView.diagnostics = buffer.diagnostics
        updateProblemLines()
        updateStatus()
    }

    package func bufferDidOpen(_ buffer: EditorBuffer) {
        refreshGitBase(buffer)
        openOnServer(buffer)
    }

    private func openOnServer(_ buffer: EditorBuffer) {
        guard let server = server(for: buffer), let url = buffer.url, let language = LanguageServers.languageID(for: url) else { return }
        buffer.serverVersion = buffer.version
        buffer.serverOpen = true
        server.didOpen(url, languageID: language, version: buffer.serverVersion, text: buffer.storage.string)
        updateStatus()
        // The outline, for the breadcrumb (and a warm ⇧⌘O).
        loadSymbols(buffer) { [weak self] _ in self?.updateBreadcrumb() }
    }

    package func bufferWillClose(_ buffer: EditorBuffer) {
        guard buffer.serverOpen, let url = buffer.url else { return }
        buffer.serverOpen = false
        LanguageServers.shared.existingServer(for: url)?.didClose(url)
    }

    package func bufferDidReload(_ buffer: EditorBuffer) {
        sendChange(buffer)
        refreshGitBase(buffer)
        if buffer === active { refreshChrome() }
    }

    /// An edit: the server hears it once typing pauses (or before any request).
    package func bufferDidChange(_ buffer: EditorBuffer) {
        for hook in Self.hooks.didChange { hook(self, buffer) }
        guard buffer.serverOpen else { return }
        pendingServerChange?.cancel()
        let work = DispatchWorkItem { [weak self, weak buffer] in
            MainActor.assumeIsolated {
                guard let self, let buffer else { return }
                // Every file with edits: the timer is shared, and a newer edit
                // elsewhere cancelled this one's send.
                self.buffers.forEach(self.sendChange)
                if buffer === self.active { self.loadSymbols(buffer) { [weak self] _ in self?.updateBreadcrumb() } }
            }
        }
        pendingServerChange = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.25, execute: work)
    }

    /// Before a request: the server must have the text the position is in —
    /// and the other files' edits the cancelled timer was holding.
    package func flushServerChange(_ buffer: EditorBuffer) {
        pendingServerChange?.cancel()
        pendingServerChange = nil
        sendChange(buffer)
        buffers.forEach(sendChange)
    }

    package func sendChange(_ buffer: EditorBuffer) {
        guard buffer.serverOpen, buffer.serverVersion != buffer.version, let url = buffer.url, let server = server(for: buffer) else { return }
        buffer.serverVersion = buffer.version
        server.didChange(url, version: buffer.serverVersion, text: buffer.storage.string)
    }

    package func bufferDidSave(_ buffer: EditorBuffer) {
        for hook in Self.hooks.didSave { hook(self, buffer) }
        guard buffer.serverOpen, let url = buffer.url else { return }
        flushServerChange(buffer)
        server(for: buffer)?.didSave(url, text: buffer.storage.string)
    }

    package func languageServersSettingChanged() {
        for buffer in buffers {
            if Settings.shared.editorLanguageServers {
                if !buffer.serverOpen { openOnServer(buffer) }
            } else {
                // Closed on the server too: turned back on, it is opened anew,
                // not opened twice.
                if buffer.serverOpen, let url = buffer.url { LanguageServers.shared.existingServer(for: url)?.didClose(url) }
                buffer.serverOpen = false
                buffer.diagnostics = []
            }
        }
        if let buffer = active {
            textView.diagnostics = buffer.diagnostics
            updateProblemLines()
        }
        updateStatus()
    }

    // MARK: Positions

    /// LSP positions are UTF-16 offsets within a line, as NSString counts.
    package func lspPosition(of offset: Int) -> LSP.Position {
        let starts = gutter.lineStarts
        let line = LineIndex.line(of: offset, in: starts) - 1
        return LSP.Position(line: line, character: offset - starts[line])
    }

    package func offset(of position: LSP.Position) -> Int {
        Self.offset(of: position, starts: gutter.lineStarts, length: (textView.string as NSString).length)
    }

    package func range(of range: LSP.Range) -> NSRange {
        let start = offset(of: range.start)
        return NSRange(location: start, length: max(0, offset(of: range.end) - start))
    }

    /// The same in `buffer`'s text — which may not be the one showing.
    package func range(of range: LSP.Range, in buffer: EditorBuffer) -> NSRange {
        if buffer === active { return self.range(of: range) }
        let starts = LineIndex.starts(of: buffer.storage.string as NSString)
        let start = Self.offset(of: range.start, starts: starts, length: buffer.storage.length)
        let end = max(start, Self.offset(of: range.end, starts: starts, length: buffer.storage.length))
        return NSRange(location: start, length: end - start)
    }

    package static func offset(of position: LSP.Position, starts: [Int], length: Int) -> Int {
        guard position.line >= 0 else { return 0 }
        guard position.line < starts.count else { return length }
        let lineEnd = position.line + 1 < starts.count ? starts[position.line + 1] - 1 : length
        return min(starts[position.line] + max(0, position.character), max(starts[position.line], lineEnd))
    }
}
