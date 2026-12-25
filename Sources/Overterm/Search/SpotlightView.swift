import SwiftUI

/// The ⌘F overlay, over the terminal: a query and grouped results.
package struct SpotlightView: View {
    @ObservedObject package var model: SpotlightModel
    @ObservedObject package var theme: ChromeTheme
    package let onChoose: (SpotlightModel.Row, SpotlightModel.Choice) -> Void
    package let onDismiss: () -> Void
    /// Open Results in a Tab (EDIT-N8): the query kept open in the right slot.
    package let onOpenResults: (() -> Void)?

    package init(
        model: SpotlightModel, theme: ChromeTheme, onChoose: @escaping (SpotlightModel.Row, SpotlightModel.Choice) -> Void, onDismiss: @escaping () -> Void,
        onOpenResults: (() -> Void)? = nil
    ) {
        self._model = ObservedObject(wrappedValue: model)
        self._theme = ObservedObject(wrappedValue: theme)
        self.onChoose = onChoose
        self.onDismiss = onDismiss
        self.onOpenResults = onOpenResults
    }

    package var body: some View {
        ZStack(alignment: .top) {
            Color.black.opacity(0.001).onTapGesture(perform: onDismiss)
            VStack(spacing: 0) {
                HStack(spacing: 10) {
                    Image(systemName: "magnifyingglass").foregroundStyle(theme.dimText)
                    PaletteField(
                        text: $model.query,
                        onMove: { model.move($0) },
                        // ⌥↩ (`run` false) and ⌘↩ on a file or a line: its
                        // path into the terminal, or the file in its app (EDIT-G12).
                        onSubmit: { run in model.selected.map { choose($0, run ? .open : .insertPath) } },
                        onCancel: onDismiss,
                        onTab: { model.cycleScope($0) },
                        placeholder: placeholder,
                        textColor: NSColor(theme.text),
                        onCommandSubmit: { model.selected.map { choose($0, .openExternally) } },
                        onShiftCommandSubmit: { if model.canOpenResults { onOpenResults?() } })
                    if model.root != nil { switches }
                }
                .frame(height: ChromeMetrics.row(44))
                .padding(.horizontal, 14)
                if !model.query.isEmpty { scopes }
                // Files and Notes with nothing to show say why (EDIT-U6).
                if let status = model.status {
                    Divider().opacity(0.4)
                    Text(verbatim: status)
                        .font(.system(size: ChromeMetrics.text(12)))
                        .foregroundStyle(theme.dimText)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, 16)
                        .padding(.vertical, 10)
                        .accessibilityIdentifier("spotlight.status")
                }
                if !model.rows.isEmpty {
                    Divider().opacity(0.4)
                    results
                }
            }
            .frame(maxWidth: 640)
            .background(RoundedRectangle(cornerRadius: 12).fill(theme.strip))
            .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(theme.dimText.opacity(0.25)))
            .shadow(color: .black.opacity(0.35), radius: 24, y: 10)
            .padding(.horizontal, 16)
            .padding(.top, 40)
        }
    }

    /// How the checkout's contents are searched (EDIT-G5): Match Case,
    /// Whole Word, Regular Expression — VS Code's Aa, ab, .*. They take no
    /// keyboard: the query keeps it.
    private var switches: some View {
        HStack(spacing: 2) {
            toggle("Aa", help: "Match Case (file contents)", id: "matchCase", isOn: $model.options.matchCase)
            toggle("ab", help: "Whole Word (file contents)", id: "wholeWord", isOn: $model.options.wholeWord, underline: true)
            toggle(".*", help: "Regular Expression (file contents)", id: "regex", isOn: $model.options.regex)
        }
    }

    private func toggle(_ label: String, help: String, id: String, isOn: Binding<Bool>, underline: Bool = false) -> some View {
        Button {
            isOn.wrappedValue.toggle()
        } label: {
            Text(verbatim: label)
                .underline(underline)
                .font(.system(size: ChromeMetrics.text(12), weight: .semibold, design: .monospaced))
                .foregroundStyle(isOn.wrappedValue ? theme.text : theme.text3)
                .frame(width: 26, height: ChromeMetrics.row(22))
                .background(RoundedRectangle(cornerRadius: 5).fill(isOn.wrappedValue ? theme.selected : .clear))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .focusable(false)
        .help(help)
        .accessibilityLabel(help)
        .accessibilityAddTraits(isOn.wrappedValue ? .isSelected : [])
        .accessibilityIdentifier("spotlight.\(id)")
    }

    /// All, Files, Notes, Terminal — with what each holds; ⇥ steps through.
    private var scopes: some View {
        HStack(spacing: 4) {
            ForEach(SpotlightModel.Scope.allCases) { scope in
                let selected = model.scope == scope
                Button {
                    model.scope = scope
                } label: {
                    HStack(spacing: 4) {
                        Text(scope.title).font(.system(size: ChromeMetrics.text(12), weight: selected ? .semibold : .regular))
                        if let count = model.countLabel(of: scope) {
                            Text(verbatim: count).font(.system(size: ChromeMetrics.text(11))).monospacedDigit()
                                .foregroundStyle(selected ? theme.text : theme.text3)
                        }
                    }
                    .foregroundStyle(selected ? theme.text : theme.text2)
                    .lineLimit(1)
                    .fixedSize()
                    .padding(.horizontal, 10)
                    .frame(height: ChromeMetrics.row(24))
                    .background(Capsule().fill(selected ? theme.selected : .clear))
                    .contentShape(Capsule())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("spotlight.scope.\(scope.rawValue)")
            }
            Spacer(minLength: 8)
            // The right-hand keys never wrap: when the overlay is narrow they
            // shorten, then the file keys' hint goes, rather than breaking
            // over three lines.
            ViewThatFits(in: .horizontal) {
                trailing(titled: true, fileKeys: true)
                trailing(titled: false, fileKeys: true)
                trailing(titled: false, fileKeys: false)
            }
            .layoutPriority(-1)
        }
        .padding(.horizontal, 12)
        .padding(.bottom, 8)
    }

    /// Open Results in a Tab, the file keys and ⇥, on one line.
    @ViewBuilder
    private func trailing(titled: Bool, fileKeys: Bool) -> some View {
        HStack(spacing: 10) {
            if model.canOpenResults, let onOpenResults {
                Button(action: onOpenResults) {
                    HStack(spacing: 4) {
                        Image(systemName: "rectangle.righthalf.inset.filled")
                        if titled { Text(SpotlightModel.openResultsTitle) }
                        Text(verbatim: "⇧⌘↩").foregroundStyle(theme.text3)
                    }
                    .font(.system(size: ChromeMetrics.text(11)))
                    .foregroundStyle(theme.text2)
                    .lineLimit(1)
                    .fixedSize()
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .focusable(false)
                .help("\(SpotlightModel.openResultsTitle): keep the file results open in the right-hand pane, across worktrees too" as String)
                .accessibilityLabel(SpotlightModel.openResultsTitle)
                .accessibilityIdentifier("spotlight.openResults")
            }
            if fileKeys, let selected = model.selected, SpotlightModel.fileTarget(of: selected) != nil {
                Text(verbatim: SpotlightModel.fileKeysHint)
                    .font(.system(size: ChromeMetrics.text(11)))
                    .foregroundStyle(theme.text3)
                    .lineLimit(1)
                    .fixedSize()
                    .accessibilityIdentifier("spotlight.fileKeys")
            }
            Text(verbatim: "⇥").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).help("Tab: the next one")
        }
    }

    /// A "more" row opens its tab; the rest are the window's to open.
    private func choose(_ row: SpotlightModel.Row, _ choice: SpotlightModel.Choice = .open) {
        if case .more(let scope, _, _) = row { return model.scope = scope }
        // The refine row asks for a narrower query; it opens nothing.
        if case .refine = row { return }
        // ⌥↩ and ⌘↩ mean something only on a file or a line.
        onChoose(row, SpotlightModel.fileTarget(of: row) == nil ? .open : choice)
    }

    private var placeholder: String {
        model.root.map { "Search the terminal and \($0.lastPathComponent)…" } ?? "Search the terminal…"
    }

    private var results: some View {
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(spacing: 0) {
                    ForEach(Array(model.rows.enumerated()), id: \.element.id) { index, row in
                        rowView(row, selected: index == model.selectedIndex)
                            .id(row.id)
                            .onTapGesture { choose(row) }
                    }
                }
                .padding(6)
            }
            // A ScrollView takes all the height it may; size it to the rows so
            // two results don't sit in an empty 380 pt box.
            .frame(height: min(CGFloat(model.rows.count) * 46 + 12, 380))
            .onChange(of: model.selectedIndex) { _, index in
                if model.rows.indices.contains(index) { proxy.scrollTo(model.rows[index].id) }
            }
        }
    }

    @ViewBuilder private func rowView(_ row: SpotlightModel.Row, selected: Bool) -> some View {
        HStack(spacing: 10) {
            switch row {
            case .terminal(let total):
                icon("terminal")
                title("Find “\(model.query)” in the terminal", subtitle: total.map { $0 == 1 ? "1 match" : "\($0) matches" } ?? "searching…")
                Spacer()
                tag("Terminal")
            case .file(let path):
                icon("doc")
                title((path as NSString).lastPathComponent, subtitle: (path as NSString).deletingLastPathComponent)
                Spacer()
                tag("File")
            case .content(let match):
                icon("text.magnifyingglass")
                VStack(alignment: .leading, spacing: 1) {
                    Text(verbatim: "\(match.path):\(match.line)").foregroundStyle(theme.text).lineLimit(1).truncationMode(.head)
                    Text(verbatim: match.text).font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.dimText).lineLimit(1)
                }
                Spacer()
                tag("In file")
            case .pane(let match):
                icon("rectangle.stack")
                title(match.title, subtitle: match.context ?? "its lines aren't shown: it printed Terraform's secrets")
                Spacer()
                tag(match.lines == 1 ? "1 line" : "\(match.lines) lines")
            case .more(let scope, let count, let cut):
                icon("ellipsis.circle")
                title(cut ? "\(count)+ in \(scope.title)" : "All \(count) in \(scope.title)", subtitle: "")
                Spacer()
                tag("⇥ \(scope.title)")
            case .refine:
                icon("line.3.horizontal.decrease.circle")
                title(SpotlightModel.refineTitle, subtitle: "Only the first matches are shown")
                Spacer()
            case .note(let match):
                icon("note.text")
                title(
                    ((match.path as NSString).lastPathComponent as NSString).deletingPathExtension,
                    subtitle: match.line == 0 ? (match.path as NSString).deletingLastPathComponent : match.text)
                Spacer()
                tag("Note")
            }
        }
        .font(.system(size: ChromeMetrics.text(13)))
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background(RoundedRectangle(cornerRadius: 7).fill(selected ? theme.selected : .clear))
        .contentShape(Rectangle())
    }

    private func icon(_ symbol: String) -> some View {
        Image(systemName: symbol).frame(width: 18).foregroundStyle(theme.dimText)
    }

    private func title(_ text: String, subtitle: String) -> some View {
        VStack(alignment: .leading, spacing: 1) {
            Text(verbatim: text).foregroundStyle(theme.text).lineLimit(1)
            if !subtitle.isEmpty {
                Text(verbatim: subtitle).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText).lineLimit(1).truncationMode(.head)
            }
        }
    }

    private func tag(_ text: String) -> some View {
        Text(text).font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.dimText)
    }
}
