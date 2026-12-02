import SwiftUI

/// The Terraform page (TF-N9): a header — what is open, how many roots,
/// applies going, stale plans —, a filter, then every open checkout's
/// roots in a `ResourceTable`, one row a root, the panel's verbs on its
/// menu and keys. Presentation only: the rows are `TerraformRootsPageModel`'s.
package struct TerraformRootsPageView: View {
    @ObservedObject package var page: TerraformRootsPageModel
    @ObservedObject package var theme: ChromeTheme
    package var focusList: () -> Void = {}

    package init(page: TerraformRootsPageModel, theme: ChromeTheme, focusList: @escaping () -> Void = {}) {
        self.page = page
        self.theme = theme
        self.focusList = focusList
    }

    package var body: some View {
        // A clock: the ages move and a plan past 30 minutes turns stale
        // with nothing else redrawing it — no file read.
        TimelineView(.periodic(from: .now, by: 15)) { context in
            content(rows: page.rows(now: context.date))
        }
        .padding(.horizontal, 16)
        .padding(.top, 12)
        .padding(.bottom, 10)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(Color(nsColor: GhosttyRuntime.shared.backgroundColor))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("terraform.page")
    }

    private func content(rows: [TerraformRootsPageRow]) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            header(rows)
            if rows.isEmpty {
                empty
                Spacer(minLength: 0)
            } else {
                ResourceTable(
                    rows: rows, selection: $page.selection, columns: TerraformRootsPage.columns, sort: $page.sort,
                    cell: { row, column in cell(row, column?.id ?? "") },
                    verbs: { [weak page] ids in page?.verbs(for: ids) ?? [] },
                    copy: { [weak page] in
                        guard let page else { return }
                        let lines = page.rows().filter { page.selection.contains($0.id) }.map(\.said)
                        if !lines.isEmpty { page.actions.copy(lines.joined(separator: "\n")) }
                    }, accessibilityIdentifier: "terraform.page.list", accessibilityLabel: { $0.said }
                )
                .clipShape(RoundedRectangle(cornerRadius: ResourceCard.radius, style: .continuous))
                .overlay(RoundedRectangle(cornerRadius: ResourceCard.radius, style: .continuous).strokeBorder(theme.border))
            }
        }
    }

    private func header(_ rows: [TerraformRootsPageRow]) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Image(systemName: "square.stack.3d.up").font(.system(size: ChromeMetrics.text(13), weight: .semibold)).foregroundStyle(theme.text2)
                Text(verbatim: "Terraform").font(.system(size: ChromeMetrics.text(15), weight: .semibold)).foregroundStyle(theme.text)
                Text(verbatim: "every open checkout's roots").font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3)
                Spacer(minLength: 8)
                if page.reading { ProgressView().controlSize(.mini) }
                Text(verbatim: TerraformRootsPage.summary(checkouts: page.checkouts, rows: rows))
                    .font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text3).lineLimit(1)
                    .accessibilityIdentifier("terraform.page.summary")
                Button("Refresh") { page.refresh() }.controlSize(.small).disabled(page.reading)
            }
            HStack(spacing: 8) {
                TextField("Filter: checkout, root, class, workspace, backend", text: $page.filter)
                    .textFieldStyle(.roundedBorder).controlSize(.small).frame(maxWidth: 320)
                    .onSubmit { focusList() }
                    .accessibilityIdentifier("terraform.page.filter")
                ForEach(notes, id: \.self) { note in
                    Text(verbatim: note).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.orangeText).lineLimit(1)
                }
            }
        }
    }

    /// What the read couldn't cover, said once.
    private var notes: [String] {
        var notes: [String] = []
        if page.cappedCheckouts > 0 { notes.append("\(page.cappedCheckouts) more checkout\(page.cappedCheckouts == 1 ? "" : "s") open: not read") }
        let capped = page.checkouts.filter(\.capped).map(\.name)
        if !capped.isEmpty { notes.append("Too many files to list whole: " + capped.joined(separator: ", ")) }
        return notes
    }

    private var empty: some View {
        let sentence: String =
            if page.reading && page.checkouts.isEmpty {
                "Reading the open checkouts…"
            } else if !page.filter.isEmpty {
                "No root matches the filter."
            } else if page.checkouts.isEmpty {
                "No checkout is open: open a tab in a repository with Terraform roots."
            } else {
                "No Terraform root in the open checkouts (" + page.checkouts.map(\.name).joined(separator: ", ") + ")."
            }
        return Text(verbatim: sentence).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3)
            .frame(maxWidth: .infinity, alignment: .leading).padding(.top, 8)
            .accessibilityIdentifier("terraform.page.empty")
    }

    // MARK: Cells

    private func cell(_ row: TerraformRootsPageRow, _ column: String) -> AnyView {
        switch column {
        case "class":
            let rootClass = row.card.rootClass
            return AnyView(
                Text(verbatim: rootClass.title.uppercased())
                    .font(.system(size: ChromeMetrics.text(9.5), weight: .bold))
                    .foregroundStyle(rootClass == .local ? theme.text2 : Color.white)
                    .padding(.horizontal, 5).frame(height: 16)
                    .background(RoundedRectangle(cornerRadius: 4).fill(rootClass == .local ? theme.rowSel : TerraformPanelView.color(rootClass, theme: theme)))
                    .help(rootClass.title + ": " + row.card.verdict.reason)
                    .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 6))
        case "plan", "drift", "apply":
            let facts = column == "plan" ? row.plan : column == "drift" ? row.drift : row.apply
            return AnyView(text(row.cell(column), color: facts?.warns == true ? theme.orangeText : facts == nil ? theme.text3 : theme.text2, help: facts?.why))
        case "checkout": return AnyView(text(row.checkoutName, color: theme.text2, help: row.checkout.path))
        case "root": return AnyView(text(row.card.name, color: theme.text, help: row.card.path.isEmpty ? "." : row.card.path))
        case "shared":
            return AnyView(
                text(
                    row.cell(column), color: theme.text2,
                    help: row.sharedWith.isEmpty ? nil : "An apply in one changes what the other deploys"))
        default: return AnyView(text(row.cell(column), color: theme.text2, help: nil))
        }
    }

    private func text(_ string: String, color: Color, help: String?) -> some View {
        Text(verbatim: string).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(color).lineLimit(1).truncationMode(.middle)
            .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 6)
            .help(help ?? "")
    }
}
