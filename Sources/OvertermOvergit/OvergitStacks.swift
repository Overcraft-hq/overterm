import AppKit
import SwiftUI

/// What a stack's rows ask the window to do — each asked there first.
package struct StackActions {
    package var restack: (BranchStack) -> Void = { _ in }
    package var push: (BranchStack) -> Void = { _ in }
    package var retarget: (StackRetarget.Offer) -> Void = { _ in }

    package init(
        restack: @escaping (BranchStack) -> Void = { _ in }, push: @escaping (BranchStack) -> Void = { _ in },
        retarget: @escaping (StackRetarget.Offer) -> Void = { _ in }
    ) {
        self.restack = restack
        self.push = push
        self.retarget = retarget
    }
}

/// Branches ▸ Stacks: each stack as an indented chain on its trunk — a
/// row a branch with its pull request's number, review and CI, and "needs
/// restack" where the branch below moved or merged.
package struct OvergitStacksView: View {
    package let snapshot: StackSnapshot
    package let current: String?
    @ObservedObject package var theme: ChromeTheme
    package let actions: OvergitActions
    package let stackActions: StackActions

    package var body: some View {
        if !snapshot.stacks.isEmpty {
            Text(verbatim: "STACKS")
                .font(.system(size: ChromeMetrics.text(10), weight: .semibold)).foregroundStyle(theme.text3)
                .padding(.leading, 26).padding(.top, 4).padding(.bottom, 1)
                .accessibilityIdentifier("overgit.stacks")
            ForEach(snapshot.stacks) { stack in
                StackHeaderRow(stack: stack, theme: theme, actions: stackActions)
                ForEach(stack.rows) { row in
                    StackBranchRow(
                        row: row, stack: stack, isCurrent: row.branch == current, theme: theme, actions: actions, stackActions: stackActions)
                }
            }
            Divider().padding(.horizontal, 12).padding(.vertical, 4)
        }
    }
}

private struct StackHeaderRow: View {
    let stack: BranchStack
    @ObservedObject var theme: ChromeTheme
    let actions: StackActions

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: "square.3.layers.3d").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
            Text(verbatim: "on \(stack.trunk) · \(stack.rows.count) branches")
                .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
            Spacer(minLength: 0)
            if stack.needsRestack {
                Button("Restack") { actions.restack(stack) }
                    .buttonStyle(.borderless).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.accentText)
                    .help("Rebase each branch onto the one below it, bottom up — asked first")
                    .accessibilityIdentifier("overgit.stack.restack.\(stack.id)")
            }
            Button("Push") { actions.push(stack) }
                .buttonStyle(.borderless).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2)
                .help("Push Stack: every branch, --force-with-lease — asked first")
                .accessibilityIdentifier("overgit.stack.push.\(stack.id)")
        }
        .padding(.leading, 26).padding(.trailing, 10)
        .frame(height: ChromeMetrics.row(22))
        .accessibilityElement(children: .contain)
        .accessibilityLabel(Text(verbatim: "Stack of \(stack.rows.count) branches on \(stack.trunk)" + (stack.needsRestack ? ", needs restack" : "")))
    }
}

private struct StackBranchRow: View {
    let row: StackRow
    let stack: BranchStack
    let isCurrent: Bool
    @ObservedObject var theme: ChromeTheme
    let actions: OvergitActions
    let stackActions: StackActions
    @State private var hovering = false

    private var offer: StackRetarget.Offer? {
        guard let to = row.retarget, let pr = row.pullRequest else { return nil }
        return StackRetarget.Offer(number: pr.number, branch: row.branch, from: row.parent.name, to: to)
    }

    var body: some View {
        HStack(spacing: 4) {
            Image(systemName: "arrow.turn.down.right")
                .font(.system(size: ChromeMetrics.text(9))).foregroundStyle(theme.text3).frame(width: 12)
            Text(verbatim: row.branch)
                .font(.system(size: ChromeMetrics.text(12), weight: isCurrent ? .semibold : .regular))
                .foregroundStyle(isCurrent ? theme.text : theme.text2)
                .lineLimit(1).truncationMode(.middle)
            if let pr = row.pullRequest {
                Text(verbatim: "#\(pr.number)")
                    .font(.system(size: ChromeMetrics.text(10), design: .monospaced)).foregroundStyle(StatePill.color(pr.state))
            }
            if row.needsRestack {
                Text(verbatim: "needs restack")
                    .font(.system(size: ChromeMetrics.text(9), weight: .medium)).foregroundStyle(theme.orangeText)
                    .padding(.horizontal, 4).padding(.vertical, 1)
                    .background(RoundedRectangle(cornerRadius: 3).stroke(theme.orangeText.opacity(0.6), lineWidth: 1))
                    .accessibilityIdentifier("overgit.stack.needsRestack.\(row.branch)")
            }
            Spacer(minLength: 0)
            if let pr = row.pullRequest {
                ForEach(PullRequestRowView.marks(pr, me: nil), id: \.symbol) { mark in
                    Image(systemName: mark.symbol).font(.system(size: ChromeMetrics.text(9))).foregroundStyle(theme.text3).help(mark.help)
                }
                CIGlyph(overall: pr.checks.overall).font(.system(size: ChromeMetrics.text(9)))
            }
        }
        .padding(.leading, 26 + CGFloat(row.depth) * 14)
        .padding(.trailing, 10)
        .frame(height: ChromeMetrics.row(24))
        .background(RoundedRectangle(cornerRadius: 6).fill(hovering ? theme.rowHover : .clear).padding(.horizontal, 4))
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .help(help)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: help))
        .accessibilityIdentifier("overgit.stack.branch.\(row.branch)")
        .contextMenu {
            if stack.needsRestack { Button("Restack Stack…") { stackActions.restack(stack) } }
            Button("Push Stack…") { stackActions.push(stack) }
            if let offer { Button("Retarget #\(offer.number) onto \(offer.to)…" as String) { stackActions.retarget(offer) } }
            Divider()
            Button("Review Branch") { actions.reviewBranch(row.branch) }
            if let pr = row.pullRequest { Button("Open #\(pr.number)" as String) { actions.showPullRequestNumber(pr) } }
        }
    }

    private var help: String {
        var lines = ["\(row.branch), on \(row.parent.name) — from \(row.parent.source.said)"]
        if row.parentMerged { lines.append("\(row.parent.name) merged: it restacks onto \(row.onto)") }
        if row.needsRestack { lines.append("Needs restack: \(row.onto) moved since it was built on it") }
        if let pr = row.pullRequest {
            var words = "#\(pr.number) \(pr.title)"
            if let base = pr.base { words += " → \(base)" }
            lines.append(words)
            lines += PullRequestRowView.marks(pr, me: nil).map(\.help)
            switch pr.checks.overall {
            case .failing: lines.append("CI failing")
            case .pending: lines.append("CI running")
            case .passing: lines.append("CI passing")
            case .none: break
            }
        } else {
            lines.append("No pull request")
        }
        if let offer { lines.append("Its pull request still goes into \(offer.from): Retarget onto \(offer.to)") }
        return lines.joined(separator: "\n")
    }
}
