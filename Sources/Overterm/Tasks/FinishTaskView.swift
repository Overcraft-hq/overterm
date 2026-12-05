import SwiftUI

/// The worktree Finish Task is about, in the right slot (AGT-N2): read when
/// it opens and again as tabs, worktrees, pull requests and the stack
/// change — never while the slot shows something else.
@MainActor
package final class FinishTaskModel: ObservableObject {
    package init() {}

    /// The worktree's folder: what is finished, even once it is gone.
    @Published package private(set) var path: URL?
    @Published package private(set) var facts: FinishTask.Facts?
    /// It was removed: the last facts stay, said as gone.
    @Published package private(set) var removed = false

    /// What the window reads of a worktree; nil once it is gone.
    package var read: (URL) -> FinishTask.Facts? = { _ in nil }
    /// A step's button.
    package var perform: (FinishTask.Step, URL) -> Void = { _, _ in }
    /// A step's second button (Skip, Go On Anyway).
    package var performSecondary: (FinishTask.Step, URL) -> Void = { _, _ in }

    /// How far each worktree's archive command got, by its folder: kept
    /// while the app runs, so a tab closed and the pane opened again still
    /// say it.
    package var archiveStates: [String: FinishTask.ArchiveState] = [:]

    package func archiveState(_ path: URL) -> FinishTask.ArchiveState {
        archiveStates[path.standardizedFileURL.path] ?? .notRun
    }

    package func setArchiveState(_ state: FinishTask.ArchiveState, for path: URL) {
        archiveStates[path.standardizedFileURL.path] = state
        if path.standardizedFileURL == self.path?.standardizedFileURL { refresh() }
    }

    package func open(_ path: URL) {
        self.path = path
        removed = false
        facts = nil
        refresh()
    }

    /// Read again; a worktree no longer listed is said removed.
    package func refresh() {
        guard let path else { return }
        if let read = read(path) {
            if read != facts { facts = read }
            removed = false
        } else if facts != nil {
            removed = true
        }
    }

    package func act(_ step: FinishTask.Step) {
        guard let path else { return }
        perform(step, path)
    }

    package func actSecondary(_ step: FinishTask.Step) {
        guard let path else { return }
        performSecondary(step, path)
    }
}

package struct FinishTaskView: View {
    @ObservedObject package var model: FinishTaskModel
    @ObservedObject package var theme: ChromeTheme

    package init(model: FinishTaskModel, theme: ChromeTheme) {
        self.model = model
        self.theme = theme
    }

    package var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let facts = model.facts {
                header(facts)
                Divider()
                if model.removed {
                    Text(verbatim: "Removed." + (facts.branch.map { " The branch \($0) is kept." } ?? ""))
                        .font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3).padding(12)
                        .accessibilityIdentifier("finish.removed")
                    Spacer()
                } else {
                    ScrollView {
                        let next = FinishTask.next(facts)
                        VStack(alignment: .leading, spacing: 10) {
                            ForEach(FinishTask.rows(facts)) { row in
                                stepRow(row, isNext: row.step == next)
                            }
                        }
                        .padding(12)
                    }
                }
            } else {
                Text("Finish Task… on a worktree's row or an agent tab's menu.").font(.system(size: ChromeMetrics.text(12)))
                    .foregroundStyle(theme.text3).padding(12)
                Spacer()
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }

    private func header(_ facts: FinishTask.Facts) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 6) {
                Image(systemName: "flag.checkered").foregroundStyle(theme.dimText)
                Text(verbatim: "Finish “\(facts.name)”").font(.system(size: ChromeMetrics.text(13), weight: .semibold))
                    .foregroundStyle(theme.text).lineLimit(1)
                Spacer()
                Button {
                    model.refresh()
                } label: {
                    Image(systemName: "arrow.clockwise")
                }.buttonStyle(.borderless).help("Read it again")
            }
            Text(verbatim: FinishTask.headline(facts)).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText)
                .lineLimit(2)
        }
        .padding(12)
    }

    private func stepRow(_ row: FinishTask.Row, isNext: Bool) -> some View {
        HStack(alignment: .top, spacing: 8) {
            Image(systemName: row.state == .done ? "checkmark.circle.fill" : row.state == .blocked ? "minus.circle" : "circle")
                .foregroundStyle(row.state == .done ? Color.green : theme.dimText)
                .font(.system(size: ChromeMetrics.text(13)))
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: row.title).font(.system(size: ChromeMetrics.text(12), weight: isNext ? .semibold : .regular))
                    .foregroundStyle(row.state == .todo ? theme.text : theme.dimText)
                Text(verbatim: row.detail).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 8)
            if let secondary = row.secondary {
                Button(secondary) { model.actSecondary(row.step) }
                    .controlSize(.small)
                    .accessibilityIdentifier("finish.\(row.step.rawValue).secondary")
            }
            if let button = row.button {
                Button(button) { model.act(row.step) }
                    .controlSize(.small)
                    .accessibilityIdentifier("finish.\(row.step.rawValue)")
            }
        }
        .padding(8)
        .background(RoundedRectangle(cornerRadius: 6).fill(isNext ? theme.hover : Color.clear))
    }
}
