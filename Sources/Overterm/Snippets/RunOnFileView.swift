import SwiftUI

/// One line Run… on a file offers (EDIT-N5): a repository's entry point,
/// or a snippet about a file.
package struct RunOnFileChoice: Identifiable, Equatable {
    package enum Kind: Equatable {
        case task(RepoTask)
        case snippet(Snippet)
    }

    package var kind: Kind
    package var id: String
    /// What the list shows first: the command, or the snippet's name.
    package var title: String
    /// Beside it: a script's body, a recipe's parameters, the snippet's
    /// command as it would be filled.
    package var detail: String?
    /// The section it is listed under.
    package var group: String

    package init(task: RepoTask) {
        kind = .task(task)
        id = "task.\(task.tool.rawValue).\(task.name)"
        title = task.command
        detail = task.detail
        group = task.tool.label
    }

    /// `group`: the section — your snippets', or a repository's own
    /// (EDIT-N6), named for it.
    package init(snippet: Snippet, preview: String, group: String = "Snippets") {
        kind = .snippet(snippet)
        id = "snippet.\(snippet.id.uuidString)"
        title = snippet.name
        detail = preview
        self.group = group
    }
}

/// What the Run… sheet shows and does: the window builds it when the sheet
/// opens, after reading the checkout's files once.
@MainActor
package final class RunOnFileModel: ObservableObject {
    package let file: URL
    package let root: URL
    /// Names the tab the line goes to, by its title — or the new one.
    package let target: String
    package let choices: [RunOnFileChoice]
    @Published package var filter = ""
    @Published package var selection: RunOnFileChoice.ID?
    package var choose: (RunOnFileChoice) -> Void = { _ in }
    package var cancel: () -> Void = {}

    package init(file: URL, root: URL, target: String, choices: [RunOnFileChoice]) {
        self.file = file
        self.root = root
        self.target = target
        self.choices = choices
        selection = choices.first?.id
    }

    /// The choices the filter matches — by command, name or detail, case ignored.
    package var shown: [RunOnFileChoice] {
        let query = filter.trimmingCharacters(in: .whitespaces)
        guard !query.isEmpty else { return choices }
        return choices.filter { choice in
            [choice.title, choice.detail ?? "", choice.group].contains { $0.localizedCaseInsensitiveContains(query) }
        }
    }

    /// The groups in the order they come.
    package var groups: [String] {
        var seen: [String] = []
        for choice in shown where !seen.contains(choice.group) { seen.append(choice.group) }
        return seen
    }

    package func chooseSelected() {
        guard let choice = shown.first(where: { $0.id == selection }) ?? shown.first else { return }
        choose(choice)
    }

    package static let emptyText =
        "This checkout has no Makefile, package.json scripts or justfile, and no snippet uses {{file}}, {{line}} or {{selection}}."
    package static let typedNotRun = "Typed, not run: Return is yours."
}

package struct RunOnFileView: View {
    @ObservedObject package var model: RunOnFileModel

    package init(model: RunOnFileModel) { self.model = model }

    package var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(verbatim: "Run… on \(model.file.lastPathComponent)").font(.headline)
            Text(verbatim: model.target)
                .font(.callout)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            if model.choices.isEmpty {
                Text(verbatim: RunOnFileModel.emptyText)
                    .font(.callout)
                    .fixedSize(horizontal: false, vertical: true)
            } else {
                TextField("Filter", text: $model.filter)
                    .textFieldStyle(.roundedBorder)
                    .onSubmit { model.chooseSelected() }
                List(selection: $model.selection) {
                    ForEach(model.groups, id: \.self) { group in
                        Section(group) {
                            ForEach(model.shown.filter { $0.group == group }) { choice in
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(verbatim: choice.title).font(.system(.body, design: .monospaced))
                                    if let detail = choice.detail {
                                        Text(verbatim: detail)
                                            .font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                                            .foregroundStyle(.secondary)
                                            .lineLimit(1)
                                            .truncationMode(.tail)
                                    }
                                }
                                .tag(choice.id)
                                .contentShape(Rectangle())
                                .onTapGesture(count: 2) { model.choose(choice) }
                                .accessibilityAction(named: "Insert") { model.choose(choice) }
                            }
                        }
                    }
                }
                .frame(minHeight: 220)
            }
            HStack {
                Text(verbatim: RunOnFileModel.typedNotRun).font(.callout).foregroundStyle(.secondary)
                Spacer()
                Button("Cancel", role: .cancel) { model.cancel() }.keyboardShortcut(.cancelAction)
                Button("Insert") { model.chooseSelected() }
                    .keyboardShortcut(.defaultAction)
                    .disabled(model.shown.isEmpty)
            }
        }
        .padding(20)
        .frame(width: 520)
    }
}
