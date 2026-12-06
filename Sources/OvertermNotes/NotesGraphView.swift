import AppKit
import SwiftUI

/// The graph in the right-hand pane: the open note and what it links (or
/// the whole vault), a dot a note — bigger the more it links, coloured by
/// its top-level folder — a click opening it. Scroll or pinch to zoom,
/// drag to move; the filter finds a note by name (NOTE-U9): ↑↓ step
/// through what it finds, Return opens it, Esc clears.
package struct NotesGraphView: View {
    @ObservedObject package var model: NotesModel
    @ObservedObject package var theme: ChromeTheme
    package let open: (URL) -> Void

    @State private var graph = NotesGraph(nodes: [], edges: [])
    @State private var local = true
    @State private var depth = 1
    /// The whole vault's notes that link nothing and nothing links.
    @State private var orphans = true
    /// Notes links name that aren't written yet.
    @State private var unwritten = false
    @State private var query = ""
    /// The match the filter's ↑↓ stand on, an index into `matches`.
    @State private var picked = 0
    @State private var scale: CGFloat = 1
    @State private var offset: CGSize = .zero
    @State private var dragStart: CGSize?
    @State private var hovered: Int?
    @State private var size: CGSize = .zero
    @State private var generation = 0
    @State private var layout: Task<NotesGraph, Never>?

    package init(model: NotesModel, theme: ChromeTheme, open: @escaping (URL) -> Void) {
        self._model = ObservedObject(wrappedValue: model)
        self._theme = ObservedObject(wrappedValue: theme)
        self.open = open
    }

    private var center: String? { local ? model.current.map(model.path(of:)) : nil }

    /// What the filter finds, best first.
    private var matches: [Int] { graph.matches(query) }

    /// The colours the legend gives the top-level folders, in its order.
    private static let palette: [Color] = [.blue, .green, .orange, .pink, .purple, .teal, .yellow]

    package var body: some View {
        VStack(spacing: 0) {
            controls
            filterBar
            GeometryReader { geometry in
                canvas(size: geometry.size)
                    .onAppear { size = geometry.size }
                    .onChange(of: geometry.size) { _, new in size = new }
            }
            legend
        }
        .onAppear { relayout() }
        // Every reload: a link added between two notes changes no name.
        .onChange(of: model.revision) { _, _ in relayout() }
        .onChange(of: model.current) { _, _ in if local { relayout() } }
        .onChange(of: local) { _, _ in relayout() }
        .onChange(of: depth) { _, _ in relayout() }
        .onChange(of: orphans) { _, _ in relayout() }
        .onChange(of: unwritten) { _, _ in relayout() }
        .onChange(of: query) { _, _ in
            picked = 0
            centreOnMatches()
        }
    }

    private var controls: some View {
        HStack(spacing: 8) {
            Picker("", selection: $local) {
                Text("This Note").tag(true)
                Text("Whole Vault").tag(false)
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .fixedSize()
            if local {
                Stepper(value: $depth, in: 1...3) {
                    Text(verbatim: "\(depth) link\(depth == 1 ? "" : "s") away").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText)
                }
                .fixedSize()
            } else {
                Toggle("Orphans", isOn: $orphans).toggleStyle(.checkbox).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText)
                    .help("Show notes that link nothing and nothing links")
                    .fixedSize()
            }
            Toggle("Unwritten", isOn: $unwritten).toggleStyle(.checkbox).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText)
                .help("Show notes that links name but that aren't written yet")
                .fixedSize()
            Spacer(minLength: 0)
            Text(verbatim: "\(graph.nodes.count)").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText)
                .help("Notes in the graph")
            Button {
                scale = 1
                offset = .zero
            } label: {
                Image(systemName: "scope").font(.system(size: ChromeMetrics.text(11)))
            }
            .buttonStyle(.plain)
            .foregroundStyle(theme.dimText)
            .help("Fit")
            .accessibilityLabel("Fit")
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
    }

    /// Find a note by name: what it finds lit and the view centred on it.
    private var filterBar: some View {
        HStack(spacing: 6) {
            Image(systemName: "magnifyingglass").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.dimText)
            PaletteField(
                text: $query, onMove: { step($0) }, onSubmit: { _ in openPicked() }, onCancel: { query = "" },
                placeholder: Self.filterPlaceholder, textColor: theme.textNS, fontSize: 12
            )
            .frame(height: ChromeMetrics.row(20))
            .accessibilityIdentifier("notesGraphFilter")
            if !query.isEmpty {
                Text(verbatim: Self.found(matches.count)).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText)
                    .fixedSize()
                    .accessibilityIdentifier("notesGraphFound")
            }
        }
        .padding(.horizontal, 8)
        .frame(height: ChromeMetrics.row(24))
        .background(RoundedRectangle(cornerRadius: 6).fill(theme.rowHover.opacity(0.7)))
        .padding(.horizontal, 10)
        .padding(.bottom, 4)
        .help("Find a note by name — ↑↓ step through what it finds, Return opens it")
    }

    package static let filterPlaceholder = "Find a note"

    /// What the filter says it found.
    package static func found(_ count: Int) -> String {
        count == 0 ? "None" : "\(count) found"
    }

    /// The top-level folders' colours, said.
    @ViewBuilder private var legend: some View {
        let folders = graph.folders()
        if !folders.isEmpty {
            HStack(spacing: 10) {
                ForEach(Array(folders.enumerated()), id: \.offset) { i, folder in
                    HStack(spacing: 4) {
                        Circle().fill(Self.palette[i % Self.palette.count]).frame(width: 7, height: 7)
                        Text(verbatim: folder).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.dimText).lineLimit(1)
                    }
                    .accessibilityElement(children: .combine)
                }
                if graph.nodes.contains(where: { !$0.folder.isEmpty && !folders.contains($0.folder) }) {
                    HStack(spacing: 4) {
                        Circle().fill(theme.dimText).frame(width: 7, height: 7)
                        Text("Other").font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.dimText)
                    }
                    .accessibilityElement(children: .combine)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 5)
            .help("Notes are coloured by the vault's top-level folder they are in")
            .accessibilityElement(children: .contain)
            .accessibilityLabel("Folders' colours")
            .accessibilityIdentifier("notesGraphLegend")
        }
    }

    /// A node's colour: its folder's, "Other"'s, or the text's at the top.
    private func colour(of node: NotesGraph.Node, folders: [String]) -> Color {
        guard !node.folder.isEmpty else { return theme.text }
        guard let at = folders.firstIndex(of: node.folder) else { return theme.dimText }
        return Self.palette[at % Self.palette.count]
    }

    /// ↑↓ in the filter: the next or previous match, the view on it.
    private func step(_ by: Int) {
        let found = matches
        guard !found.isEmpty else { return }
        picked = ((picked + by) % found.count + found.count) % found.count
        centre(on: [found[picked]])
    }

    /// Return in the filter: the match stood on, opened — a note not
    /// written yet has no file to open.
    private func openPicked() {
        let found = matches
        guard !found.isEmpty else { return }
        let node = graph.nodes[found[min(picked, found.count - 1)]]
        guard !node.unwritten else { return NSSound.beep() }
        open(model.url(of: node.path))
    }

    private func centreOnMatches() {
        let found = matches
        guard !found.isEmpty else { return }
        centre(on: found)
    }

    /// Moves the view so the nodes at `indices` gather round its middle.
    private func centre(on indices: [Int]) {
        guard let point = graph.centre(of: indices) else { return }
        let box = graph.bounds.insetBy(dx: -30, dy: -30)
        let fit = min(size.width / max(box.width, 1), size.height / max(box.height, 1), 2.5) * scale
        offset = CGSize(width: -(point.x - box.midX) * fit, height: -(point.y - box.midY) * fit)
    }

    /// The layout's own space onto the view: fitted, then zoomed and moved.
    private func transform(size: CGSize) -> (CGPoint) -> CGPoint {
        let box = graph.bounds.insetBy(dx: -30, dy: -30)
        let fit = min(size.width / max(box.width, 1), size.height / max(box.height, 1), 2.5) * scale
        return { point in
            CGPoint(
                x: (point.x - box.midX) * fit + size.width / 2 + offset.width,
                y: (point.y - box.midY) * fit + size.height / 2 + offset.height)
        }
    }

    private func radius(_ node: NotesGraph.Node) -> CGFloat { 3.5 + min(CGFloat(node.degree), 20) * 0.6 }

    private func canvas(size: CGSize) -> some View {
        let place = transform(size: size)
        let current = model.current.map(model.path(of:))
        let accent = theme.accentText
        let text = theme.text
        let dim = theme.dimText
        let folders = graph.folders()
        // Read here, not in the drawing: the theme is the window's.
        let colours = graph.nodes.map { colour(of: $0, folders: folders) }
        let found = matches
        let lit = Set(found)
        let filtering = !query.trimmingCharacters(in: .whitespaces).isEmpty
        let pickedNode = found.isEmpty ? nil : found[min(picked, found.count - 1)]
        let neighbours: Set<Int> =
            hovered.map { h in
                Set(graph.edges.compactMap { $0[0] == h ? $0[1] : $0[1] == h ? $0[0] : nil })
            } ?? []
        return Canvas { context, _ in
            for edge in graph.edges {
                var line = Path()
                line.move(to: place(graph.nodes[edge[0]].position))
                line.addLine(to: place(graph.nodes[edge[1]].position))
                let bright = hovered != nil && (edge[0] == hovered || edge[1] == hovered)
                context.stroke(line, with: .color(bright ? accent.opacity(0.8) : dim.opacity(filtering ? 0.15 : 0.35)), lineWidth: bright ? 1.4 : 0.8)
            }
            for (i, node) in graph.nodes.enumerated() {
                let point = place(node.position)
                let r = radius(node)
                let isCurrent = !node.unwritten && node.path == current
                let faded = (hovered != nil && hovered != i && !neighbours.contains(i)) || (filtering && !lit.contains(i))
                let base = colours[i]
                let fill = isCurrent || hovered == i || pickedNode == i ? accent : base.opacity(faded ? 0.2 : 0.75)
                let dot = Path(ellipseIn: CGRect(x: point.x - r, y: point.y - r, width: 2 * r, height: 2 * r))
                if node.unwritten {
                    // Not written yet: a ring, as Obsidian draws it hollow.
                    context.stroke(dot, with: .color(fill), lineWidth: 1.2)
                } else {
                    context.fill(dot, with: .color(fill))
                }
                if lit.contains(i) {
                    let ring = Path(ellipseIn: CGRect(x: point.x - r - 3, y: point.y - r - 3, width: 2 * r + 6, height: 2 * r + 6))
                    context.stroke(ring, with: .color(accent.opacity(pickedNode == i ? 1 : 0.6)), lineWidth: pickedNode == i ? 2 : 1)
                }
                // Names where they can be read: the open note's, the one under
                // the pointer and its neighbours, what the filter finds, and
                // all of them up close.
                if isCurrent || hovered == i || neighbours.contains(i) || lit.contains(i) || scale > 1.6 || graph.nodes.count <= 30 {
                    context.draw(
                        Text(verbatim: node.name).font(.system(size: ChromeMetrics.text(10.5), weight: isCurrent || pickedNode == i ? .semibold : .regular))
                            .foregroundColor(faded ? dim.opacity(0.4) : text),
                        at: CGPoint(x: point.x, y: point.y + r + 8))
                }
            }
        }
        .contentShape(Rectangle())
        .onContinuousHover { phase in
            switch phase {
            case .active(let location): hovered = node(at: location, place: place)
            case .ended: hovered = nil
            }
        }
        .gesture(
            DragGesture(minimumDistance: 3)
                .onChanged { value in
                    if dragStart == nil { dragStart = offset }
                    offset = CGSize(width: dragStart!.width + value.translation.width, height: dragStart!.height + value.translation.height)
                }
                .onEnded { _ in dragStart = nil }
        )
        .simultaneousGesture(MagnificationGesture().onChanged { value in scale = min(max(value, 0.2), 8) })
        .onTapGesture { location in
            if let i = node(at: location, place: place), !graph.nodes[i].unwritten { open(model.url(of: graph.nodes[i].path)) }
        }
        .overlay(alignment: .center) {
            if graph.nodes.isEmpty {
                Text(local ? "Open a note to see what it links to" : "No notes yet")
                    .font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.dimText)
            }
        }
        // Each note its own element to VoiceOver (NOTE-U9) — the open one
        // first, then what the filter finds, then the most linked; a press
        // opens it.
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Notes graph")
        .accessibilityChildren {
            ForEach(graph.spoken(current: current, matches: found), id: \.self) { i in
                let node = graph.nodes[i]
                let point = place(node.position)
                let r = radius(node) + 4
                Rectangle()
                    .frame(width: 2 * r, height: 2 * r)
                    .position(point)
                    .accessibilityLabel(Text(verbatim: graph.accessibilityLabel(i)))
                    .accessibilityAddTraits(node.unwritten ? [] : .isButton)
                    .accessibilityAction {
                        if !node.unwritten { open(model.url(of: node.path)) }
                    }
            }
        }
    }

    private func node(at location: CGPoint, place: (CGPoint) -> CGPoint) -> Int? {
        var best: (Int, CGFloat)?
        for (i, node) in graph.nodes.enumerated() {
            let p = place(node.position)
            let distance = hypot(p.x - location.x, p.y - location.y)
            if distance <= radius(node) + 6, distance < (best?.1 ?? .infinity) { best = (i, distance) }
        }
        return best?.0
    }

    /// Laid out off the main thread: a big vault takes a moment.
    private func relayout() {
        model.whenLoaded {
            generation += 1
            let token = generation
            let index = model.index
            let center = self.center
            let depth = self.depth
            let local = self.local
            let orphans = self.orphans
            let unwritten = self.unwritten
            // The one before is stopped, not only ignored: a whole vault's
            // layout is a lot of work to finish for nothing.
            layout?.cancel()
            let task = Task.detached(priority: .userInitiated) {
                local && center == nil
                    ? NotesGraph(nodes: [], edges: [])
                    : NotesGraph.make(from: index, center: center, depth: depth, orphans: orphans, unwritten: unwritten)
            }
            layout = task
            Task {
                let made = await task.value
                guard token == generation, !task.isCancelled else { return }
                graph = made
                hovered = nil
                picked = 0
            }
        }
    }
}
