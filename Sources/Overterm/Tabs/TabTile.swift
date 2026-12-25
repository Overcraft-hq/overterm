import AppKit
import SwiftUI

/// One tile of a tab's icon: an agent, the program a pane runs, or what the
/// tab is (`TabKind`).
package struct TabTile: Equatable, Sendable {
    package let name: String
    package let glyph: TabProgram.Glyph
    /// A program's own; nil for the chrome's text colour.
    package let tint: TabProgram.Tint?

    package init(_ agent: Agent) {
        name = agent.name
        glyph = .symbol(agent.symbol)
        tint = nil
    }

    package init(_ program: TabProgram) {
        name = program.name
        glyph = program.glyph
        tint = program.tint
    }

    package init(_ kind: TabKind) {
        name = kind.name
        glyph = .symbol(kind.symbol)
        tint = nil
    }

    /// For what draws only symbols (the breathing glyph of a pinned tab).
    package var symbol: String {
        if case .symbol(let name) = glyph { return name }
        return "terminal"
    }

    /// What one pane's tile is; nil for a shell at its prompt. A program
    /// gives way to where the pane is — a container, a pod, another
    /// machine, a Terraform root —, and names a server by what serves.
    package static func of(agent: Agent?, program: TabProgram?, kind: TabKind) -> TabTile? {
        if let agent { return TabTile(agent) }
        switch kind {
        case .container, .pod, .ssh, .kubernetes, .terraform: return TabTile(kind)
        case .agent, .server, .shell: break
        }
        if let program { return TabTile(program) }
        return kind == .server ? TabTile(kind) : nil
    }

    /// A tab's tiles from its panes', the focused one's first: each
    /// program once, at most two, a plain shell only when there is no more.
    package static func stack(_ panes: [TabTile?]) -> [TabTile] {
        var tiles: [TabTile] = []
        for case let tile? in panes where tiles.count < 2 && !tiles.contains(where: { $0.name == tile.name }) { tiles.append(tile) }
        return tiles.isEmpty ? [TabTile(.shell)] : tiles
    }
}

extension Tab {
    /// A command must run this long to change the tile: `ls` and
    /// `git status` would only make it flicker.
    package static let programDelay: TimeInterval = 0.4

    /// The command `pane` runs now, by its ledger; nil at the prompt.
    /// `since`: when it began; nil when that isn't known (a pane moved here).
    package func noteCommand(_ command: String?, in pane: TerminalView, since: Date? = Date()) {
        let key = ObjectIdentifier(pane)
        guard programCommands[key] != command else { return }
        programCommands[key] = command
        commandsSince[key] = command == nil ? nil : since
        let program = command.flatMap { TabProgram.of(command: $0) }
        guard let program else {
            if panePrograms[key] != nil { panePrograms[key] = nil }
            return
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.programDelay) { [weak self, weak pane] in
            guard let self, let pane, self.programCommands[key] == command, self.splits.contains(pane), self.panePrograms[key] != program else { return }
            self.panePrograms[key] = program
        }
    }

    package func program(of pane: TerminalView) -> TabProgram? { panePrograms[ObjectIdentifier(pane)] }

    /// The agent in `pane`: the one the census saw, else — before it has
    /// read the tab — the one the tab was opened for, in its first pane.
    package func shownAgent(of pane: TerminalView) -> Agent? {
        if let seen = resume(of: pane) { return seen.agent }
        guard let agent, paneResumes.isEmpty, pane === terminals.first, program(of: pane) == nil else { return nil }
        return agent
    }

    package func tile(of pane: TerminalView) -> TabTile? {
        let listens = isSplit ? !ports(of: pane).isEmpty : !ports.isEmpty
        let kind = TabKind.of(
            agent: nil, title: pane === terminal ? shellTitle : pane.title ?? "", hasPort: listens, terraform: pane.terraformRoot != nil)
        return TabTile.of(agent: shownAgent(of: pane), program: program(of: pane), kind: kind)
    }

    /// The tab's icon: a tile, or two for a split with different programs.
    /// One pinned to a cluster is that first, whatever runs in it.
    package var tiles: [TabTile] {
        if kind == .kubernetes { return [TabTile(.kubernetes)] }
        return TabTile.stack(([terminal] + terminals.filter { $0 !== terminal }).map(tile(of:)))
    }
}

/// A tile's glyph alone.
package struct TabGlyphView: View {
    package let tile: TabTile
    package let color: Color
    package let size: CGFloat
    package var weight: Font.Weight = .regular

    package init(tile: TabTile, color: Color, size: CGFloat, weight: Font.Weight = .regular) {
        self.tile = tile
        self.color = color
        self.size = size
        self.weight = weight
    }

    package var body: some View {
        Group {
            switch tile.glyph {
            case .symbol(let name): Image(systemName: name).font(.system(size: size, weight: weight))
            case .letters(let letters): Text(verbatim: letters).font(.system(size: size - 1, weight: .bold, design: .rounded)).fixedSize()
            }
        }
        .foregroundStyle(color)
    }
}

/// A tab's icon in the strip, the Tabs panel and Tab Peek: its tiles, the
/// second behind the first, and the tab's state on the first's corner.
package struct TabTilesView<Badge: View>: View {
    private let tiles: [TabTile]
    @ObservedObject private var theme: ChromeTheme
    /// The tab's colour, or production's: over every program's own.
    private let color: Color?
    private let selected: Bool
    private let bold: Bool
    private let size: CGFloat
    private let badge: Badge

    package init(
        tiles: [TabTile], theme: ChromeTheme, color: Color? = nil, selected: Bool = false, bold: Bool = false, size: CGFloat = 20,
        @ViewBuilder badge: () -> Badge
    ) {
        self.tiles = tiles
        self._theme = ObservedObject(wrappedValue: theme)
        self.color = color
        self.selected = selected
        self.bold = bold
        self.size = size
        self.badge = badge()
    }

    package var body: some View {
        HStack(spacing: -2) {
            if let first = tiles.first {
                tile(first, size: size).overlay(alignment: .bottomTrailing) { badge.offset(x: 4, y: 4) }.zIndex(1)
            }
            if tiles.count > 1 { tile(tiles[1], size: size - 4) }
        }
        .fixedSize()
    }

    private func tile(_ tile: TabTile, size: CGFloat) -> some View {
        TabGlyphView(
            tile: tile, color: color ?? tile.tint?.color(dark: theme.isDark) ?? (selected ? theme.text : theme.text2),
            size: ChromeMetrics.text(size * 0.55), weight: bold || tile == TabTile(.shell) ? .bold : .regular
        )
        .frame(width: size, height: size)
        .background(RoundedRectangle(cornerRadius: 5).fill(theme.iconBg))
    }
}
