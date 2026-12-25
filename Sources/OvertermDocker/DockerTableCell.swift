import SwiftUI

/// The Images, Volumes and Networks tables' cells (DOCK-U3): a table's
/// cell is its own SwiftUI root and inherits none of the page's
/// environment, so each is handed it.
package enum DockerTableCell {
    @MainActor
    package static func wrap(_ view: AnyView, theme: ChromeTheme, shown: Bool) -> AnyView {
        AnyView(view.environment(\.dockerShown, shown).environment(\.colorScheme, theme.isDark ? .dark : .light))
    }

    /// One line of a column: dimmer when it says nothing is there.
    @MainActor
    package static func text(_ string: String, dim: Bool = false, mono: Bool = false, theme: ChromeTheme) -> some View {
        Text(verbatim: string).font(mono ? ResourceListMetrics.numberFont : ChromeText.body.font())
            .foregroundStyle(dim ? theme.text3 : theme.text2).lineLimit(1).truncationMode(.tail)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading).padding(.horizontal, ResourceHeaderView.inset)
    }

    /// A numeric column's, against its trailing edge; nil, a dash.
    @MainActor
    package static func number(_ string: String?, theme: ChromeTheme) -> some View {
        Text(verbatim: string ?? ResourceListMetrics.missing).font(ResourceListMetrics.numberFont)
            .foregroundStyle(string == nil ? theme.text3 : theme.text2).lineLimit(1).truncationMode(.tail)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .trailing).padding(.horizontal, ResourceHeaderView.inset)
    }

    /// What VoiceOver says of a row (DOCK-U9): its name, what it is, who
    /// uses it, its size. The table puts it through the secrets filter.
    package static func label(image row: DockerImageTableRow) -> String {
        ResourceRowLabel.said([
            row.image.tags.first ?? "untagged image", "image", row.image.isDangling ? "dangling" : nil,
            row.users.isEmpty ? "unused" : "used by " + row.users.joined(separator: ", "), DockerBytes.string(row.image.Size),
        ])
    }

    package static func label(volume row: DockerVolumeTableRow) -> String {
        ResourceRowLabel.said([
            row.volume.shortName, row.volume.isAnonymous ? "anonymous volume" : "volume", row.volume.composeProject.map { "compose project " + $0 },
            row.users.isEmpty ? "unused" : "mounted by " + row.users.joined(separator: ", "), row.volume.UsageData.map { DockerBytes.string($0.Size) },
        ])
    }

    package static func label(network row: DockerNetworkTableRow) -> String {
        ResourceRowLabel.said([
            row.network.Name, "network", row.network.isBuiltIn ? "Docker's own" : nil, row.network.Driver,
            row.members.isEmpty ? "empty" : row.members.count == 1 ? "1 container" : "\(row.members.count) containers", row.network.subnet,
        ])
    }
}

/// What a list with no rows says (rule 14 of docs/vocabulary.md): the
/// section has nothing, in `ResourceStateView`'s words and buttons, or
/// its filter leaves nothing — one line, as the containers list says it.
package struct DockerListEmpty: View {
    package let total: Int
    package let filter: String
    package let identifier: String
    @ObservedObject package var theme: ChromeTheme
    package let none: (title: String, detail: String)
    package var symbol = "shippingbox"
    package var actions: [ResourceStateAction] = []

    package var body: some View {
        if total > 0, !filter.isEmpty {
            VStack(alignment: .leading, spacing: 0) {
                Text(verbatim: DockerResourceLists.nothingMatches(filter)).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text3)
                    .padding(.horizontal, 20).padding(.vertical, 8)
                    .accessibilityIdentifier(identifier)
                Spacer(minLength: 0)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        } else {
            ResourceStateView(symbol: symbol, title: none.title, detail: none.detail, actions: actions, identifier: identifier, theme: theme)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }
}
