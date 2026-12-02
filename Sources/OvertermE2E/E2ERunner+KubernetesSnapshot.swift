#if E2E
import AppKit

/// Save Snapshot… (K8S-N8), in the `kubernetes` scenario's Ask Why part:
/// on fake-dev's crash-looping pod the brief is read as Ask Why reads it —
/// GETs alone — and shown first, its planted secrets scrubbed; nothing is
/// in the vault until Save as Note is pressed, which writes a new note
/// beside one of the same name, never over it; Copy puts the same text
/// on the clipboard. A pod that is fine is greyed with why.
extension E2ERunner {
    func kubernetesSnapshotChecks(_ page: KubernetesPageModel, _ fake: FakeKubeAPI) async {
        func snapshotVerb(_ id: String) -> ResourceVerb? { page.verbs(for: [id]).first { $0.title == "Save Snapshot…" } }
        check("the menu saves a snapshot of the crashing pod", snapshotVerb("shop/billing-7f")?.unavailable == nil)
        check(
            "greyed with why on a pod that is fine", snapshotVerb("shop/calm-1")?.unavailable == "pod/calm-1 isn't failing: Running, 1/1 ready.",
            snapshotVerb("shop/calm-1")?.unavailable ?? "none")

        let vault = NotesModel.shared.vault
        func notes() -> Set<String> {
            Set((try? FileManager.default.subpathsOfDirectory(atPath: vault.root.path))?.filter { $0.hasSuffix(".md") } ?? [])
        }
        let before = notes()
        app.kubernetesSnapshotShown = nil
        // What the detail just closed had on its way lands first.
        await pause(1)
        fake.forgetRequests()
        snapshotVerb("shop/billing-7f")?.perform()
        check("its brief is read and shown first", await eventually(15) { self.app.kubernetesSnapshotShown != nil }, page.commandProblem ?? "")
        check(
            "read with GETs alone, no Secret among them", fake.writes.isEmpty && !fake.requests.contains { $0.path.contains("/secrets") },
            "\(fake.requests.filter { $0.method != "GET" || $0.path.contains("/secrets") }.map { "\($0.method) \($0.path)" })")
        check("nothing is in the vault before a press", notes() == before, "\(notes().subtracting(before))")
        guard let snapshot = app.kubernetesSnapshotShown else { return }
        check("it is the brief", snapshot.text.contains("FATAL: cannot reach ledger") && snapshot.text.contains("Context fake-dev, namespace shop"), snapshot.text)
        check(
            "the planted secrets scrubbed",
            !snapshot.text.contains(Self.askWhySecret) && !snapshot.text.contains(Self.askWhyBearer), snapshot.text)
        check("named for the object", snapshot.name.hasPrefix("pod-billing-7f CrashLoopBackOff "), snapshot.name)

        // A note of that name already there: the snapshot goes beside it.
        let folder = NotesModel.shared.newNoteFolder(in: nil)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let taken = folder.appendingPathComponent(snapshot.name + ".md")
        try? "someone's own note".write(to: taken, atomically: true, encoding: .utf8)
        let written = app.keepKubernetesSnapshot(snapshot, asNote: true)
        check("Save as Note writes a new note in the vault", written.map { vault.contains($0) } == true, written?.path ?? "none")
        if let written {
            check("never over one of the same name", written.lastPathComponent == snapshot.name + " 1.md", written.lastPathComponent)
            check("holding the snapshot", (try? String(contentsOf: written, encoding: .utf8)) == snapshot.text)
            check("the other note untouched", (try? String(contentsOf: taken, encoding: .utf8)) == "someone's own note")
            try? FileManager.default.removeItem(at: written)
        }
        try? FileManager.default.removeItem(at: taken)
        check("nothing of Overterm's left in the vault", notes() == before, "\(notes().subtracting(before))")

        app.keepKubernetesSnapshot(snapshot, asNote: false)
        check("Copy puts it on the clipboard", NSPasteboard.general.string(forType: .string) == snapshot.text)
        check("no write asked of the cluster", fake.writes.isEmpty)
        app.kubernetesSnapshotShown = nil
    }
}
#endif
