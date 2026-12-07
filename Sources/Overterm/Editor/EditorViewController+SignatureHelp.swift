import AppKit

/// Parameter hints (EDIT-G4): the call's signature over the caret while its
/// arguments are typed, from the language server's `signatureHelp`.
///
/// Asked when one of the server's trigger characters is typed (`(` and `,`
/// for most), or by Show Parameter Hints; while they are up, every character
/// typed asks again — the server says which parameter is now being typed,
/// and answers nothing once the call is closed, which puts them away. The
/// caret leaving the call's line, or going back before where they were first
/// asked, puts them away too, as Esc does.
extension EditorViewController {
    /// Whether hints are up, or asked for and not answered yet.
    package var signatureHelpActive: Bool { signatureAnchor != nil }

    /// After `text` was typed: ask, ask again, or nothing.
    package func signatureHelpAfterTyping(_ text: String) {
        guard let buffer = active, !buffer.isNote, let capabilities = server(for: buffer)?.capabilities, capabilities.signatureHelp
        else { return dismissSignatureHelp() }
        if capabilities.signatureHelpTriggerCharacters.contains(text) {
            requestSignatureHelp(trigger: text, isRetrigger: signatureHelpActive)
        } else if signatureHelpActive {
            // A retrigger character is the server's to hear as one; anything
            // else is the text changing under hints that show (`)` too: the
            // server says whether an outer call is still being typed).
            let retrigger = capabilities.signatureHelpRetriggerCharacters.contains(text)
            requestSignatureHelp(trigger: retrigger ? text : nil, isRetrigger: true)
        }
    }

    /// Asks the server for the signature at the caret; its answer shows, or
    /// puts the hints away when it has none.
    package func requestSignatureHelp(trigger: String?, isRetrigger: Bool) {
        guard let buffer = active, textView.selectedRanges.count == 1, textView.selectedRange().length == 0,
            let server = server(for: buffer), let url = buffer.url
        else { return dismissSignatureHelp() }
        let caret = textView.selectedRange().location
        if signatureAnchor == nil { signatureAnchor = caret }
        signatureRequests += 1
        let generation = signatureRequests
        flushServerChange(buffer)
        let position = lspPosition(of: caret)
        Task { [weak self] in
            let help = try? await server.signatureHelp(url, at: position, trigger: trigger, isRetrigger: isRetrigger)
            // A newer request, a dismissal or another file since: not this answer.
            guard let self, generation == self.signatureRequests, buffer === self.active, self.signatureHelpActive else { return }
            guard let help, let text = SignatureHelpText(help) else { return self.dismissSignatureHelp() }
            self.showSignatureHelp(text)
        }
    }

    private func showSignatureHelp(_ text: SignatureHelpText) {
        guard let window = view.window, textView.selectedRanges.count == 1 else { return dismissSignatureHelp() }
        let caret = textView.selectedRange().location
        signaturePopup.show(text, font: textView.font ?? Self.font, at: textView.screenRect(forCharacterAt: caret), in: window)
    }

    /// The caret moved: the hints go when it left the call — another line,
    /// before where they were asked, a selection or several carets.
    package func updateSignatureHelpForSelection() {
        guard let anchor = signatureAnchor else { return }
        let text = textView.string as NSString
        let selection = textView.selectedRange()
        if Self.signatureHelpLeft(anchor: anchor, selection: selection, carets: textView.selectedRanges.count, in: text) {
            dismissSignatureHelp()
        }
    }

    /// Whether a caret at `selection` has left the call whose hints were
    /// asked at `anchor`. Pure.
    package nonisolated static func signatureHelpLeft(anchor: Int, selection: NSRange, carets: Int, in text: NSString) -> Bool {
        guard carets == 1, selection.length == 0, anchor <= text.length else { return true }
        let caret = selection.location
        guard caret >= anchor, caret <= text.length else { return true }
        // The anchor's line runs to its newline; the caret past it is another line.
        let line = text.lineRange(for: NSRange(location: anchor, length: 0))
        var end = NSMaxRange(line)
        if end > line.location, text.character(at: end - 1) == 0x0A { end -= 1 }
        return caret > end
    }

    package func dismissSignatureHelp() {
        guard signatureAnchor != nil || signaturePopup.isVisible else { return }
        signatureAnchor = nil
        // An answer in flight is dropped.
        signatureRequests += 1
        signaturePopup.hide()
    }
}
