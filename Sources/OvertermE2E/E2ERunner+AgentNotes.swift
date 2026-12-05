#if E2E
import AppKit

/// `notes_add` (NOTE-N2, D-14 (b)), in the `drawing` scenario: off by
/// default; on, an agent's note waits as the pane's Inbox card with its
/// title, folder and first lines, and is written only on Allow — new,
/// headed, secrets masked.
extension E2ERunner {
    func agentNoteChecks(notes: NotesModel, root: URL) async {
        let settings = Settings.shared
        let key = "notes.agentWrites"
        let kept = settings.isSet(key) ? settings.value(key) : nil
        defer { settings.set(key, kept) }
        settings.set(key, nil)
        check(
            "notes_add is off by default: not offered to agents",
            !settings.notesAgentWrites && !NotesMCP.tools.contains { $0["name"] as? String == "notes_add" })
        let whileOff = try? await NotesMCP.call("notes_add", ["title": "Off", "body": "x"], notes: notes)
        check("and refused while off", whileOff == nil && !FileManager.default.fileExists(atPath: root.appendingPathComponent("Off.md").path))

        settings.set(key, .bool(true))
        check("on, notes_add is offered", NotesMCP.tools.contains { $0["name"] as? String == "notes_add" })
        guard let tab = app.store.selected else { return check("a tab to ask from", false) }
        let pane = tab.terminal.processTag
        let approvals = MCPApprovals.shared
        approvals.inFront = { _ in false }
        defer { approvals.inFront = nil }
        func add(_ title: String) -> Task<String?, Never> {
            Task { @MainActor in
                await MCPAsker.$pane.withValue(pane) {
                    let result = try? await NotesMCP.call(
                        "notes_add", ["title": title, "body": "Done today.\napi_key=sk-e2e-secret-123456\nNext: tests.", "folder": "Sketches"],
                        notes: notes, pane: pane)
                    return ((result?["content"] as? [[String: Any]])?.first?["text"] as? String)
                }
            }
        }
        let adding = add("Summary")
        check(
            "an agent's note waits as a card with its title, folder and first lines",
            await eventually(5) {
                approvals.pending.first.map {
                    $0.confirmation.detail.contains("“Summary” in Sketches/") && $0.confirmation.detail.contains("Done today.")
                        && !$0.confirmation.detail.contains("sk-e2e-secret-123456")
                } ?? false
            }, approvals.pending.first?.confirmation.detail ?? "no card")
        check("nothing is written before it is answered", !FileManager.default.fileExists(atPath: root.appendingPathComponent("Sketches/Summary.md").path))
        if let card = approvals.pending.first { approvals.answer(card.id, typed: "") }
        let said = await adding.value
        let file = root.appendingPathComponent("Sketches/Summary.md")
        let text = (try? String(contentsOf: file, encoding: .utf8)) ?? ""
        check("Allow writes it as a new note", said?.hasPrefix("Added Sketches/Summary.md") == true, said ?? "nothing")
        check(
            "headed with when it was added, the secret masked",
            text.hasPrefix("---\n") && text.contains("\nadded: ") && text.contains("Done today.") && !text.contains("sk-e2e-secret-123456"), text)
        check("the vault's index has it", await eventually(3) { notes.index.notes["Sketches/Summary.md"] != nil })

        let declined = add("Summary")
        _ = await eventually(5) { !approvals.pending.isEmpty }
        if let card = approvals.pending.first { approvals.answer(card.id, typed: nil) }
        let declinedSaid = await declined.value
        check(
            "Don't writes nothing, and the note there is kept",
            declinedSaid == nil && !FileManager.default.fileExists(atPath: root.appendingPathComponent("Sketches/Summary 1.md").path)
                && (try? String(contentsOf: file, encoding: .utf8)) == text)
    }
}
#endif
