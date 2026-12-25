import OvertermModelKit
import SwiftUI
import simd

/// A 3D file's preview: its few controls, the picture, the parts it is made
/// of, and what it is in a line.
package struct ModelPreviewView: View {
    @ObservedObject var preview: ModelPreview
    @ObservedObject var theme: ChromeTheme
    let name: String
    let unsaved: String?

    package init(preview: ModelPreview, theme: ChromeTheme, name: String, unsaved: String? = nil) {
        self.unsaved = unsaved
        self._preview = ObservedObject(wrappedValue: preview)
        self._theme = ObservedObject(wrappedValue: theme)
        self.name = name
    }

    private var hasParts: Bool { preview.scene.parts.count > 1 }

    package var body: some View {
        VStack(spacing: 0) {
            ViewThatFits(in: .horizontal) {
                toolbar(labelled: true)
                toolbar(labelled: false)
                ScrollView(.horizontal) { toolbar(labelled: false) }.scrollIndicators(.never)
            }
            .frame(height: ChromeMetrics.row(36))
            Divider().opacity(0.3)
            if let stale = preview.stale { note(stale, symbol: "exclamationmark.triangle", color: TabStatusStyle.failed) }
            if let unsaved { note(unsaved, symbol: "pencil", color: theme.text2) }
            GeometryReader { space in
                HStack(spacing: 0) {
                    ModelCanvasView(preview: preview, theme: theme, name: name)
                        .overlay(alignment: .bottomLeading) { ModelAxes(viewpoint: preview.viewpoint, up: preview.scene.up, theme: theme).padding(ChromeSpace.wide) }
                        .clipped()
                    // Where it leaves the picture room.
                    if hasParts, preview.showsParts, space.size.width >= 420 {
                        Divider().opacity(0.3)
                        ModelPartsList(preview: preview, theme: theme).frame(width: min(240, space.size.width * 0.36))
                    }
                }
            }
            ForEach(preview.scene.notes, id: \.self) { note($0, symbol: "info.circle", color: theme.text2) }
            Text(verbatim: preview.status).font(ChromeText.supporting.font()).foregroundStyle(theme.text2)
                .lineLimit(1).truncationMode(.tail).help(preview.status)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, ChromeSpace.wide).padding(.vertical, ChromeSpace.tight)
                .accessibilityIdentifier("editorFilePreviewFooter")
        }
    }

    private func note(_ sentence: String, symbol: String, color: Color) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: ChromeSpace.small) {
            Image(systemName: symbol).foregroundStyle(color)
            Text(verbatim: sentence).foregroundStyle(theme.text)
            Spacer(minLength: 0)
        }
        .font(ChromeText.supporting.font())
        .padding(.horizontal, ChromeSpace.wide).padding(.vertical, ChromeSpace.tight)
        .accessibilityElement(children: .combine)
    }

    private func toolbar(labelled: Bool) -> some View {
        HStack(spacing: ChromeSpace.small) {
            Button {
                preview.fit()
            } label: {
                ChromeButtonFace("Fit", symbol: "arrow.up.left.and.down.right.and.arrow.up.right.and.down.left", labelled: labelled, theme: theme)
            }
            .help("Fit it to the view (F)").accessibilityLabel("Fit").accessibilityIdentifier("model.fit")
            ModelViewButtons(preview: preview, viewpoint: preview.viewpoint, theme: theme)
            rule
            toggle("Edges", "cube", labelled, preview.showsEdges && !preview.wireframe, "Its outline over its faces (E)", "model.edges") {
                // Edges go over faces: asked for, the wireframe gives way.
                if preview.wireframe { (preview.wireframe, preview.showsEdges) = (false, true) } else { preview.showsEdges.toggle() }
            }
            toggle("Wireframe", "cube.transparent", labelled, preview.wireframe, "Its triangles' lines alone (W)", "model.wireframe") { preview.wireframe.toggle() }
            toggle("Grid", "grid", labelled, preview.showsGrid, "The ground's grid (G)", "model.grid") { preview.showsGrid.toggle() }
            ModelProjectionButton(preview: preview, viewpoint: preview.viewpoint, theme: theme, labelled: labelled)
            Spacer(minLength: 0)
            if hasParts {
                toggle("\(ModelLimits.grouped(preview.scene.parts.count)) Parts", "list.bullet", true, preview.showsParts, "Its parts, to hide and show (L)", "model.parts") {
                    preview.showsParts.toggle()
                }
            }
        }
        .buttonStyle(.plain)
        .padding(.horizontal, ChromeSpace.wide)
    }

    private var rule: some View { Rectangle().fill(theme.border).frame(width: 1, height: 16) }

    private func toggle(_ title: String, _ symbol: String, _ labelled: Bool, _ isOn: Bool, _ help: String, _ identifier: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) { ModelToggleFace(title: title, symbol: symbol, labelled: labelled, isOn: isOn, theme: theme) }
            .help(help).accessibilityLabel(Text(verbatim: title)).accessibilityAddTraits(isOn ? .isSelected : []).accessibilityIdentifier(identifier)
    }
}

/// `ChromeButtonFace`, for a thing that is on or off: filled when on.
private struct ModelToggleFace: View {
    let title: String
    let symbol: String?
    let labelled: Bool
    let isOn: Bool
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        HStack(spacing: ChromeSpace.tight) {
            if let symbol { Image(systemName: symbol).font(ChromeText.label.font()) }
            if labelled { Text(verbatim: title).font(ChromeText.supporting.font(isOn ? .semibold : .regular)).lineLimit(1).fixedSize() }
        }
        .foregroundStyle(isOn ? theme.text : theme.text2)
        .padding(.horizontal, labelled ? ChromeSpace.regular : 0)
        .frame(minWidth: labelled ? nil : 26, minHeight: 24, maxHeight: 24)
        .background(RoundedRectangle(cornerRadius: ChromeRadius.control).fill(isOn ? theme.rowSel : theme.rowHover.opacity(0.5)))
        .contentShape(Rectangle())
    }
}

/// The four views, the one it is in filled.
private struct ModelViewButtons: View {
    let preview: ModelPreview
    @ObservedObject var viewpoint: ModelViewpoint
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        HStack(spacing: ChromeSpace.hair) {
            ForEach(ModelCamera.View.allCases, id: \.self) { view in
                let isOn = viewpoint.camera.standardView == view
                Button {
                    preview.look(from: view)
                } label: {
                    ModelToggleFace(title: view.title, symbol: nil, labelled: true, isOn: isOn, theme: theme)
                }
                .help(Text(verbatim: "Look at it \(view == .isometric ? "from a corner" : "from the \(view.rawValue)") (\(view.key))"))
                .accessibilityAddTraits(isOn ? .isSelected : []).accessibilityIdentifier("model.view.\(view.rawValue)")
            }
        }
    }
}

private struct ModelProjectionButton: View {
    let preview: ModelPreview
    @ObservedObject var viewpoint: ModelViewpoint
    @ObservedObject var theme: ChromeTheme
    let labelled: Bool

    var body: some View {
        let isFlat = viewpoint.camera.isOrthographic
        Button {
            preview.toggleProjection()
        } label: {
            ModelToggleFace(title: isFlat ? "Orthographic" : "Perspective", symbol: isFlat ? "square.on.square" : "perspective", labelled: labelled, isOn: false, theme: theme)
        }
        .help(isFlat ? "Orthographic: parallel edges stay parallel. Press for perspective (O)" : "Perspective: nearer is larger. Press for orthographic (O)")
        .accessibilityLabel(isFlat ? "Orthographic" : "Perspective").accessibilityIdentifier("model.projection")
    }
}

/// Which way the file's axes point now.
private struct ModelAxes: View {
    @ObservedObject var viewpoint: ModelViewpoint
    let up: Model3D.UpAxis
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        let stand = ModelScene.stand(up)
        let (right, above, back) = viewpoint.camera.axes
        // Furthest first, so the nearest is drawn over it.
        // Red, green, blue, as every CAD program has them.
        let isDark = theme.isDark
        let series = isDark ? TimeChartPalette.dark : TimeChartPalette.light
        let colors = [TimeChartPalette.reference(.limit, dark: isDark), TimeChartPalette.reference(.request, dark: isDark), series[0]].map(\.color)
        let axes = [("X", stand.columns.0, colors[0]), ("Y", stand.columns.1, colors[1]), ("Z", stand.columns.2, colors[2])]
            .map { ($0.0, SIMD3(dot($0.1.xyz, right), dot($0.1.xyz, above), dot($0.1.xyz, back)), $0.2) }
            .sorted { $0.1.z < $1.1.z }
        Canvas { context, size in
            let middle = CGPoint(x: size.width / 2, y: size.height / 2)
            let reach = size.width / 2 - 8
            for (name, way, color) in axes {
                let end = CGPoint(x: middle.x + CGFloat(way.x) * reach * 0.8, y: middle.y - CGFloat(way.y) * reach * 0.8)
                var line = Path()
                line.move(to: middle)
                line.addLine(to: end)
                context.stroke(line, with: .color(color), lineWidth: 1.5)
                context.draw(
                    Text(verbatim: name).font(ChromeText.label.font(.semibold)).foregroundColor(theme.text2),
                    at: CGPoint(x: middle.x + CGFloat(way.x) * (reach + 2), y: middle.y - CGFloat(way.y) * (reach + 2)))
            }
        }
        .frame(width: 60, height: 60)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

/// The file's parts: a tick hides or shows one, ⌥ all the others.
private struct ModelPartsList: View {
    @ObservedObject var preview: ModelPreview
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        let names = ModelPreview.names(preview.scene.parts)
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: ChromeSpace.small) {
                ResourceCardCaption(text: "Parts", theme: theme)
                Spacer(minLength: 0)
                Button("Show All") { preview.hidden = [] }
                    .buttonStyle(.plain).font(ChromeText.supporting.font()).foregroundStyle(theme.text2)
                    .opacity(preview.hidden.isEmpty ? 0 : 1).disabled(preview.hidden.isEmpty).accessibilityIdentifier("model.parts.showAll")
            }
            .padding(.horizontal, ChromeSpace.wide).frame(height: ChromeMetrics.row(28))
            ScrollView {
                LazyVStack(spacing: 0) {
                    ForEach(names.indices, id: \.self) { index in row(index, names[index]) }
                }
            }
        }
        .accessibilityElement(children: .contain).accessibilityLabel("Parts")
    }

    private func row(_ index: Int, _ name: String) -> some View {
        let shown = !preview.hidden.contains(index)
        return Button {
            NSEvent.modifierFlags.contains(.option) ? preview.showOnly(index) : preview.setPart(index, shown: !shown)
        } label: {
            HStack(spacing: ChromeSpace.small) {
                Image(systemName: shown ? "eye" : "eye.slash").font(ChromeText.supporting.font()).frame(width: 18)
                    .foregroundStyle(shown ? theme.text2 : theme.text3)
                Text(verbatim: name).font(ChromeText.body.font()).foregroundStyle(shown ? theme.text : theme.text3).lineLimit(1).truncationMode(.middle)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, ChromeSpace.wide).frame(height: ChromeMetrics.row(28))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(Text(verbatim: "\(name): \(ModelLimits.grouped(preview.scene.parts[index].triangles)) triangles. Click to \(shown ? "hide" : "show"), ⌥-click for it alone"))
        .contextMenu {
            Button(shown ? "Hide" : "Show") { preview.setPart(index, shown: !shown) }
            Button("Show Only This") { preview.showOnly(index) }
            Button("Show All") { preview.hidden = [] }
        }
        .accessibilityLabel(Text(verbatim: name)).accessibilityValue(shown ? "shown" : "hidden").accessibilityIdentifier("model.part.\(index)")
    }
}
