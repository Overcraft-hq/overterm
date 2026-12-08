import SwiftUI

/// The right slot's Search tab (EDIT-N8): the query, its switches and
/// scope, Refresh, and the results grouped by worktree and file — each
/// line with the lines around it, opened in the editor at a click while
/// the list stays.
package struct SearchResultsView: View {
    @ObservedObject package var model: SearchResultsModel
    @ObservedObject package var theme: ChromeTheme
    package let onOpen: (SearchResultsModel.Pick) -> Void
    package let onClose: () -> Void

    package init(model: SearchResultsModel, theme: ChromeTheme, onOpen: @escaping (SearchResultsModel.Pick) -> Void, onClose: @escaping () -> Void) {
        self._model = ObservedObject(wrappedValue: model)
        self._theme = ObservedObject(wrappedValue: theme)
        self.onOpen = onOpen
        self.onClose = onClose
    }

    package var body: some View {
        VStack(spacing: 0) {
            header
            Divider().opacity(0.4)
            Text(verbatim: model.summary)
                .font(.system(size: ChromeMetrics.text(11)))
                .foregroundStyle(theme.dimText)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
                .accessibilityIdentifier("searchResults.summary")
            Divider().opacity(0.4)
            results
        }
        .background(theme.panelGround)
    }

    private var header: some View {
        VStack(spacing: 6) {
            HStack(spacing: 6) {
                Image(systemName: "magnifyingglass").foregroundStyle(theme.dimText)
                TextField("Search the files", text: $model.query)
                    .textFieldStyle(.plain)
                    .font(.system(size: ChromeMetrics.text(13)))
                    .onSubmit { model.refresh() }
                    .accessibilityIdentifier("searchResults.query")
                switches
                Button {
                    model.refresh()
                } label: {
                    Image(systemName: "arrow.clockwise")
                }
                .buttonStyle(.plain)
                .foregroundStyle(theme.text2)
                .help("Refresh: search again")
                .accessibilityLabel("Refresh")
                .accessibilityIdentifier("searchResults.refresh")
                Button(action: onClose) { Image(systemName: "xmark") }
                    .buttonStyle(.plain)
                    .foregroundStyle(theme.text2)
                    .help("Close the results")
                    .accessibilityLabel("Close")
            }
            Picker("Scope", selection: $model.scope) {
                ForEach(FileSearchResults.Scope.allCases) { Text($0.title).tag($0) }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .accessibilityIdentifier("searchResults.scope")
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
    }

    private var switches: some View {
        HStack(spacing: 2) {
            toggle("Aa", help: "Match Case", id: "matchCase", isOn: $model.options.matchCase)
            toggle("ab", help: "Whole Word", id: "wholeWord", isOn: $model.options.wholeWord, underline: true)
            toggle(".*", help: "Regular Expression", id: "regex", isOn: $model.options.regex)
        }
    }

    private func toggle(_ label: String, help: String, id: String, isOn: Binding<Bool>, underline: Bool = false) -> some View {
        Button {
            isOn.wrappedValue.toggle()
        } label: {
            Text(verbatim: label)
                .underline(underline)
                .font(.system(size: ChromeMetrics.text(11), weight: .semibold, design: .monospaced))
                .foregroundStyle(isOn.wrappedValue ? theme.text : theme.text3)
                .frame(width: 24, height: ChromeMetrics.row(20))
                .background(RoundedRectangle(cornerRadius: 5).fill(isOn.wrappedValue ? theme.selected : .clear))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(help)
        .accessibilityLabel(help)
        .accessibilityAddTraits(isOn.wrappedValue ? .isSelected : [])
        .accessibilityIdentifier("searchResults.\(id)")
    }

    private var results: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                // A worktree's heading only where there is more than one to tell apart.
                let labelled = model.searched.count > 1
                ForEach(model.merged.groups) { group in
                    if labelled {
                        HStack(spacing: 6) {
                            Image(systemName: "arrow.triangle.branch").font(.system(size: ChromeMetrics.text(10)))
                            Text(verbatim: group.root.label).font(.system(size: ChromeMetrics.text(12), weight: .semibold))
                            Text(verbatim: "\(group.lineCount)").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText)
                            Spacer()
                        }
                        .foregroundStyle(theme.text)
                        .padding(.horizontal, 10)
                        .padding(.top, 10)
                        .padding(.bottom, 2)
                        .accessibilityIdentifier("searchResults.worktree.\(group.root.label)")
                    }
                    ForEach(group.files) { file in
                        fileView(file, root: group.root)
                    }
                }
            }
            .padding(.vertical, 4)
        }
    }

    private func fileView(_ file: FileSearchResults.File, root: FileSearchResults.Root) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 6) {
                Image(systemName: "doc").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.dimText)
                Text(verbatim: (file.path as NSString).lastPathComponent).foregroundStyle(theme.text)
                Text(verbatim: (file.path as NSString).deletingLastPathComponent).foregroundStyle(theme.dimText).lineLimit(1).truncationMode(.head)
                Spacer(minLength: 4)
                Text(verbatim: "\(file.lines.count)").foregroundStyle(theme.dimText)
            }
            .font(.system(size: ChromeMetrics.text(12)))
            .padding(.horizontal, 10)
            .padding(.top, 6)
            .padding(.bottom, 2)
            ForEach(file.lines) { line in
                lineView(line, pick: SearchResultsModel.Pick(root: root.url, path: file.path, line: line.line))
            }
        }
    }

    private func lineView(_ line: FileSearchResults.Line, pick: SearchResultsModel.Pick) -> some View {
        let picked = model.picked == pick
        return VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(line.context.before.enumerated()), id: \.offset) { offset, text in
                contextLine(line.line - line.context.before.count + offset, text)
            }
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(verbatim: "\(line.line)").foregroundStyle(theme.text2).frame(minWidth: 34, alignment: .trailing)
                Text(verbatim: line.text).foregroundStyle(theme.text).lineLimit(1)
                Spacer(minLength: 0)
            }
            ForEach(Array(line.context.after.enumerated()), id: \.offset) { offset, text in
                contextLine(line.line + 1 + offset, text)
            }
        }
        .font(.system(size: ChromeMetrics.text(11), design: .monospaced))
        .padding(.horizontal, 10)
        .padding(.vertical, 3)
        .background(RoundedRectangle(cornerRadius: 5).fill(picked ? theme.selected : .clear).padding(.horizontal, 4))
        .contentShape(Rectangle())
        .onTapGesture {
            model.picked = pick
            onOpen(pick)
        }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isButton)
        .accessibilityIdentifier("searchResults.line.\(pick.path):\(pick.line)")
    }

    private func contextLine(_ number: Int, _ text: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Text(verbatim: "\(number)").foregroundStyle(theme.text3).frame(minWidth: 34, alignment: .trailing)
            Text(verbatim: text).foregroundStyle(theme.dimText).lineLimit(1)
            Spacer(minLength: 0)
        }
    }
}
