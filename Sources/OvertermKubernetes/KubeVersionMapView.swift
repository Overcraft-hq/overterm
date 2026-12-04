import SwiftUI

/// A workload detail's "Across pinned contexts" (K8S-N11): a row a
/// context — the version running there (its images' tags, a commit when a
/// tag is shaped like one), how long ago it rolled out, same or differs
/// against this one. Production's row in red, read only on its Read; a
/// row pressed shows the object in its context.
package struct KubeVersionMapView: View {
    @ObservedObject package var page: KubernetesPageModel
    @ObservedObject package var map: KubeVersionMapSession
    @ObservedObject package var detail: KubeDetailSession
    @ObservedObject package var theme: ChromeTheme

    package var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 8) {
                Text(verbatim: "Across pinned contexts").font(.system(size: ChromeMetrics.text(10.5), weight: .semibold)).textCase(.uppercase)
                    .foregroundStyle(theme.text3)
                Spacer(minLength: 0)
                Button("Refresh") { map.refresh() }.buttonStyle(.plain).foregroundStyle(theme.accentText).font(.system(size: ChromeMetrics.text(11)))
                    .help("Read every pinned context again — production's only once you press its Read")
                    .accessibilityIdentifier("kubernetes.versionMap.refresh")
            }
            if map.ref == detail.ref {
                let here = map.cells.first(where: \.isHere)?.running
                ForEach(map.cells) { cell in row(cell, here: here) }
            }
        }
        .onAppear { page.showVersionMap(detail) }
        .onChange(of: detail.object?.resourceVersion) { _, _ in page.showVersionMap(detail) }
        .accessibilityIdentifier("kubernetes.versionMap")
    }

    private func row(_ cell: KubeVersionMap.Cell, here: KubeVersionMap.Running?) -> some View {
        let tint = cell.production ? KubernetesPageView.production : theme.text
        return Button {
            page.pressVersionCell(cell)
        } label: {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(verbatim: cell.displayName + (cell.isHere ? " (this one)" : "")).font(.system(size: ChromeMetrics.text(12), weight: .medium))
                    .foregroundStyle(tint).lineLimit(1).truncationMode(.middle).frame(width: 170, alignment: .leading)
                state(cell, here: here)
                Spacer(minLength: 0)
            }
            .padding(.vertical, 3)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(cell.isHere || cell.state == .waiting)
        .help(help(cell))
        .accessibilityIdentifier("kubernetes.versionMap.\(cell.context)")
    }

    @ViewBuilder private func state(_ cell: KubeVersionMap.Cell, here: KubeVersionMap.Running?) -> some View {
        let small = Font.system(size: ChromeMetrics.text(11.5))
        switch cell.state {
        case .waiting: Text("Reading…").font(small).foregroundStyle(theme.text3)
        case .held:
            Text(verbatim: "PRODUCTION · Read").font(small.weight(.semibold)).foregroundStyle(KubernetesPageView.production)
        case .absent: Text(verbatim: "not there").font(small).foregroundStyle(theme.text3)
        case .notRead(let why): Text(verbatim: "Not read: \(why)").font(small).foregroundStyle(theme.text3).lineLimit(2)
        case .read(let running):
            Text(verbatim: running.said.isEmpty ? "no image" : running.said).font(.system(size: ChromeMetrics.text(11.5), design: .monospaced))
                .foregroundStyle(theme.text).lineLimit(1).truncationMode(.middle)
            if let commit = running.commit {
                Text(verbatim: commit).font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.text2)
            }
            if let age = KubeVersionMap.age(running.since, now: Date()) {
                Text(verbatim: age).font(small).foregroundStyle(theme.text3)
            }
            if !cell.isHere {
                switch KubeVersionMap.match(cell, against: here) {
                case .same: Text(verbatim: "same").font(small).foregroundStyle(TabStatusStyle.done)
                case .differs: Text(verbatim: "differs").font(small.weight(.semibold)).foregroundStyle(TabStatusStyle.waiting)
                case .unknown: EmptyView()
                }
            }
        }
    }

    private func help(_ cell: KubeVersionMap.Cell) -> String {
        if cell.isHere { return "The object this detail shows" }
        if cell.state == .held { return "\(cell.displayName) is production: read it now — one GET of this object, nothing else" }
        return "Show it in \(cell.displayName)"
    }
}
