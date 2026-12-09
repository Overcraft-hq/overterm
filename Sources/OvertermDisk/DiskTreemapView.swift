import SwiftUI

/// Folders' treemap (stage 6, D-15): one Canvas over the folder's items,
/// laid out by `DiskTreemap`, each coloured by its class through the
/// window's `ChromeTheme`; the selection outlined. A press selects, two
/// open a folder; the keys are the list's, below it (`DiskPageModel+Treemap`).
/// The list is what VoiceOver reads: the canvas is one labelled element.
package struct DiskTreemapView: View {
    @ObservedObject package var page: DiskPageModel
    @ObservedObject package var theme: ChromeTheme

    package init(page: DiskPageModel, theme: ChromeTheme) {
        self._page = ObservedObject(wrappedValue: page)
        self._theme = ObservedObject(wrappedValue: theme)
    }

    /// A class's colour, from the theme: what comes back warm, what doesn't cool.
    package static func color(_ diskClass: DiskClass?, file: Bool, theme: ChromeTheme) -> Color {
        if file { return theme.text3 }
        let palette = theme.chartPalette
        switch diskClass {
        case .build: return theme.orangeText
        case .dependencies: return theme.accentText
        case .cache: return theme.greenText
        case .source: return palette.count > 3 ? palette[3] : theme.text2
        case .state: return theme.text2
        case .notRecognised, nil: return theme.text3
        }
    }

    package var body: some View {
        let rows = Dictionary(page.items().map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
        let selected = page.selection
        GeometryReader { proxy in
            let size = proxy.size
            let tiles = DiskTreemap.layout(page.treemapItems(), in: CGRect(origin: .zero, size: size))
            Canvas { context, _ in
                for tile in tiles {
                    let row = rows[tile.id]
                    let rect = tile.rect.insetBy(dx: 1, dy: 1)
                    guard rect.width > 0, rect.height > 0 else { continue }
                    let color = Self.color(row?.diskClass, file: row?.kind == .file || row?.kind == .smaller, theme: theme)
                    let shape = Path(roundedRect: rect, cornerRadius: min(4, rect.width / 4, rect.height / 4))
                    context.fill(shape, with: .color(color.opacity(row?.kind == .smaller ? 0.12 : 0.28)))
                    context.stroke(shape, with: .color(color.opacity(0.55)), lineWidth: 1)
                    if selected.contains(tile.id) {
                        context.stroke(Path(roundedRect: rect.insetBy(dx: 1, dy: 1), cornerRadius: 3), with: .color(theme.accent), lineWidth: 2.5)
                    }
                    guard let row, rect.width > 54, rect.height > 18 else { continue }
                    let name = Text(verbatim: row.name).font(.system(size: ChromeMetrics.text(11), weight: .medium)).foregroundStyle(theme.text)
                    let label = context.resolve(name)
                    context.draw(label, in: CGRect(x: rect.minX + 6, y: rect.minY + 4, width: rect.width - 12, height: 15))
                    guard rect.height > 36 else { continue }
                    let bytes = context.resolve(Text(verbatim: row.sizeText).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text2))
                    context.draw(bytes, in: CGRect(x: rect.minX + 6, y: rect.minY + 20, width: rect.width - 12, height: 14))
                }
            }
            .contentShape(Rectangle())
            .gesture(
                SpatialTapGesture(count: 2).onEnded { page.pressTile(at: $0.location, open: true) }
                    .exclusively(before: SpatialTapGesture(count: 1).onEnded { page.pressTile(at: $0.location, open: false) })
            )
            .onAppear { page.treemapSize = size }
            .onChange(of: size) { _, new in page.treemapSize = new }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Self.summary(page.items()))
        .accessibilityIdentifier("disk.treemap")
    }

    /// What the canvas says to VoiceOver: the largest tiles by name, the
    /// list below being the way through them. Pure.
    package nonisolated static func summary(_ items: [DiskItemRow]) -> String {
        let shown = items.filter { $0.kind == .folder || $0.kind == .file }.sorted { $0.size > $1.size }.prefix(3)
        guard !shown.isEmpty else { return "Treemap: nothing to draw" }
        return "Treemap, largest first: " + shown.map { "\($0.name) \(DiskBytes.text($0.size))" }.joined(separator: ", ") + " — the list below has every row"
    }
}
