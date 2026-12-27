import Combine
import Foundation

/// Since Checkpoint (ERA-N2): the changes pane's third scope, against one of
/// the checkout's per-turn checkpoints (`Checkpoints`), and its Restore….
/// Read only while the pane shows it.
extension DiffModel {
    /// A checkpoint taken or skipped in a checkout: read again if it's the
    /// one shown.
    func watchCheckpoints() {
        checkpointWatch = checkpoints.changed
            .receive(on: DispatchQueue.main)
            .sink { [weak self] _ in
                MainActor.assumeIsolated {
                    guard let self, self.panelVisible, self.scope == .checkpoint else { return }
                    Task { await self.refresh() }
                }
            }
    }

    func clearCheckpoints() {
        checkpointList = []
        checkpoint = nil
        checkpointFiles = []
        checkpointNow = nil
        checkpointNote = nil
        checkpointPicked = nil
    }

    /// What a refresh read of the checkpoints, applied with the rest.
    struct CheckpointRead {
        var result: Result<Checkpoints.Reading, CheckpointError>
        var skipped: String?
        var enabled: Bool
    }

    func readCheckpoints(in root: URL) async -> CheckpointRead {
        let picked = checkpointPicked
        let result = await checkpoints.read(at: root) { list, now in
            list.first { $0.id == picked } ?? Checkpoint.defaultPick(list, now: now)
        }
        return CheckpointRead(result: result, skipped: await topLevelSkip(root), enabled: Settings.shared.checkpoints)
    }

    /// Why the newest checkpoint of `root`'s checkout wasn't taken, if so.
    private func topLevelSkip(_ root: URL) async -> String? {
        guard let top = try? await Git.run(["rev-parse", "--show-toplevel"], in: root) else { return nil }
        return checkpoints.skipReason(at: URL(fileURLWithPath: top.trimmingCharacters(in: .whitespacesAndNewlines), isDirectory: true))
    }

    func apply(_ read: CheckpointRead) {
        switch read.result {
        case .success(let reading):
            checkpointList = reading.checkpoints
            checkpoint = reading.picked
            checkpointNow = reading.now
            checkpointFiles = reading.files
            checkpointLeft = reading.left
            if reading.checkpoints.isEmpty {
                checkpointNote =
                    read.skipped
                    ?? (read.enabled
                        ? "No checkpoints yet — one is taken when an agent's turn ends here"
                        : "Checkpoints are off — Settings ▸ Agents ▸ Checkpoints")
            } else {
                checkpointNote = read.skipped
            }
        case .failure(let error):
            checkpointFiles = []
            checkpointNow = nil
            checkpointNote = error.message
        }
    }

    /// Under the switch in Since Checkpoint: which, and how many there are —
    /// or why there are none.
    var checkpointScopeNote: String? {
        guard let checkpoint else { return checkpointNote }
        let count = checkpointList.count == 1 ? "1 checkpoint" : "\(checkpointList.count) checkpoints"
        let since = "Since \(checkpoint.label()) · \(count)"
        return checkpointNote.map { "\(since) · \($0)" } ?? since
    }

    /// The pane's checkpoint menu: compare with another.
    package func pickCheckpoint(_ checkpoint: Checkpoint) {
        guard checkpoint.id != self.checkpoint?.id else { return }
        checkpointPicked = checkpoint.id
        self.checkpoint = checkpoint
        checkpointFiles = []
        diffs = [:]
        Task { await refresh() }
    }

    /// Restore…, once asked: the checkout back to the checkpoint shown —
    /// a checkpoint of it as it is first. Nil when done, else why not.
    package func restoreCheckpoint(_ asked: Checkpoint? = nil) async -> String? {
        guard let root, let checkpoint = asked ?? checkpoint else { return "No checkpoint to restore" }
        let result = await checkpoints.restore(checkpoint, at: root)
        // What it was compared with stays picked: now the same as it.
        checkpointPicked = checkpoint.id
        await refresh()
        switch result {
        case .success: return nil
        case .failure(let error): return error.message
        }
    }
}
