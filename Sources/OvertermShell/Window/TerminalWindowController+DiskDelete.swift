import AppKit
import Overterm
import OvertermDisk

/// A permanent delete of one checkout's Build output (docs/design/disk/
/// analysis.md, stage 6; D-10's alternative), the window's half: Move to
/// Trash's checks read now — never-list, identity, scan's age, what runs
/// in it, mounts it or writes its checkout — and the delete's own (Build
/// output only, `DiskDeleteCheck`); the question on `WriteConfirmation`,
/// destroying, its folder's name typed every time and saying that nothing
/// undoes it; at the button all of it read again, then
/// `DiskReclaim.delete` on `DiskQueues.remove`.
extension TerminalWindowController {
    package func diskDelete(_ request: DiskTrashRequest, done: @escaping @MainActor (DiskReclaim.Deletion) -> Void) {
        guard let row = request.review.first, request.review.count == 1 else { return }
        let context = request.context
        let item = row.item
        let checkouts = row.checkout.map { [item.path: $0] } ?? [:]
        Task { @MainActor [weak self] in
            guard let self, let window = self.window else { return }
            let live = await self.diskLiveFacts([item.path], checkouts: checkouts)
            let refused =
                Self.diskReviewRefusal(row, context: context, live: live)
                ?? DiskDeleteCheck.refusal(item, facts: DiskPathFacts.read(item.path), context: context)
            if let refused { return self.diskSayNow("Not deleted", ["\(DiskBytes.tilde(item.path, home: context.home)): \(refused)"]) }
            let frees = DiskReview.frees([row], tables: request.tables)
            let asked = WriteConfirmation(
                title: "Delete “\(item.name)” permanently?", scope: "This Mac · " + Self.diskScope([item.path]),
                detail: DiskDeleteCheck.detail(row, frees: frees, home: context.home), button: DiskDeleteCheck.button, typedName: item.name, destroys: true)
            asked.present(on: window) { [weak self] _ in
                guard let self else { return }
                Task { @MainActor in
                    // What runs there read again just before, then every other check on the queue.
                    let live = await self.diskLiveFacts([item.path], checkouts: checkouts)
                    let read = Date()
                    let deletion: DiskReclaim.Deletion = await withCheckedContinuation { continuation in
                        DiskQueues.remove.async { @Sendable in
                            continuation.resume(returning: DiskReclaim.delete(item, context: context, live: live, liveRead: read))
                        }
                    }
                    done(deletion)
                    let lines = DiskReclaim.said(deletion, home: context.home)
                    guard !lines.isEmpty else { return }
                    self.diskSayNow(deletion.partial.isEmpty ? "Not deleted" : "Partly deleted", lines)
                }
            }
        }
    }
}
