#if E2E
import AppKit

extension E2ERunner {
    /// GIT-U15: Overgit's rows as VoiceOver meets them — one element each,
    /// a button, its name and state in words, its verbs as named actions;
    /// the stage box says whether it is ticked.
    func gitRowsAccessibilityChecks(_ repo: URL) async {
        guard let sidebar = app.sidebarItem?.viewController.view else { return check("the sidebar is there", false) }
        try? "one\nmore\n".write(to: repo.appendingPathComponent("a.txt"), atomically: true, encoding: .utf8)
        await app.diff.refresh()
        if !app.overgit.isExpanded(.changes) { app.overgit.toggle(.changes) }
        Self.accessibilityTree(true)
        defer { Self.accessibilityTree(false) }

        let unstaged = "overgit.change.unstaged.a.txt"
        var row: (text: String, actions: [String], performed: Bool)?
        check(
            "a changed file is one element: its name, what happened, its lines, and the box's state",
            await eventually(8) {
                row = Self.accessibilityActions(unstaged, in: sidebar)
                return row?.text.hasPrefix("a.txt, modified") == true && row?.text.contains("1 line added, 0 removed") == true
                    && row?.text.hasSuffix("| not staged") == true
            },
            row?.text ?? "no element \(unstaged)")
        check(
            "its verbs are named actions, Stage first", row?.actions.first == "Stage" && row?.actions.contains("Open Diff") == true,
            row?.actions.joined(separator: ", ") ?? "")
        check("Stage as VoiceOver's action stages it", Self.accessibilityActions(unstaged, in: sidebar, perform: "Stage")?.performed == true)
        let staged = "overgit.change.staged.a.txt"
        check(
            "and the row says it is staged now",
            await eventually(8) { Self.accessibilityActions(staged, in: sidebar)?.text.hasSuffix("| staged") == true },
            Self.accessibilityActions(staged, in: sidebar)?.text ?? "no element \(staged)")
        _ = Self.accessibilityActions(staged, in: sidebar, perform: "Unstage")

        // The branch folder: what it holds, open or closed; a stash and its verbs.
        check(
            "a branch folder says what it holds and whether it is open",
            await eventually(5) { Self.accessibilityActions("overgit.branch.feature", in: sidebar)?.text.hasPrefix("feature, folder of 1 branch, ") == true },
            Self.accessibilityActions("overgit.branch.feature", in: sidebar)?.text ?? "no folder row")
        let stash = Self.accessibilityActions("overgit.stash.stash@{0}", in: sidebar)
        check(
            "a stash says what it is, with Pop, Apply and Drop as actions",
            stash?.text.contains("work in progress") == true && stash?.actions == ["Pop", "Apply", "Drop…"],
            "\(stash?.text ?? "no stash row") \(stash?.actions ?? [])")
        _ = await eventually(8) { self.app.diff.files.first { $0.path == "a.txt" }?.isStaged == false }
        try? "one\n".write(to: repo.appendingPathComponent("a.txt"), atomically: true, encoding: .utf8)
        await app.diff.refresh()
    }

    /// GIT-U15: a review's file row is one element — the file, viewed or
    /// not, and Mark as Viewed as its action.
    func reviewRowAccessibilityChecks(_ review: ReviewModel) async {
        guard let page = app.reviewView else { return check("the review page is there", false) }
        Self.accessibilityTree(true)
        defer { Self.accessibilityTree(false) }
        let id = "review.file.Sources/app.swift"
        var row: (text: String, actions: [String], performed: Bool)?
        check(
            "a review's file row says the file, its lines and whether it was viewed",
            await eventually(5) {
                row = Self.accessibilityActions(id, in: page)
                return row?.text.hasPrefix("app.swift, modified, in Sources, ") == true && row?.text.hasSuffix("| not viewed") == true
            },
            row?.text ?? "no element \(id)")
        check("Mark as Viewed is its action", row?.actions == ["Mark as Viewed"], "\(row?.actions ?? [])")
        check(
            "performed, the file is viewed",
            Self.accessibilityActions(id, in: page, perform: "Mark as Viewed")?.performed == true && review.viewed.contains("Sources/app.swift"))
        review.toggleViewed("Sources/app.swift")
    }
}
#endif
