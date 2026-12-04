import SwiftUI

/// The strip down the right edge of a pane: the whole scrollback as one
/// column, the viewport as a thumb, and a mark for every command.
///
/// A terminal's scrollback is the one place in the window with no overview
/// at all — you scroll until you recognise something. The map answers "is
/// there a failure above me, and how far" without scrolling; clicking a
/// mark goes there, a mark under the pointer says its command, and a drag
/// scrolls.
///
/// It draws over the terminal rather than beside it. libghostty owns the
/// grid, so insetting it would mean 16 pt off every pane's width forever
/// for something you look at while scrolling; macOS's own scrollbars
/// overlay for the same reason.
package struct ScrollMapView: View {
    @ObservedObject package var blocks: PaneBlocks
    @ObservedObject package var theme: ChromeTheme
    /// Scroll the pane by this many rows (positive is down).
    package let scroll: (Int) -> Void

    package init(blocks: PaneBlocks, theme: ChromeTheme, scroll: @escaping (Int) -> Void) {
        self._blocks = ObservedObject(wrappedValue: blocks)
        self._theme = ObservedObject(wrappedValue: theme)
        self.scroll = scroll
    }

    package static let width: CGFloat = 16
    /// How near a mark the pointer counts as on it, above or below.
    static let markReach: CGFloat = 4

    @State private var dragging = false

    private var ledger: CommandLedger { blocks.ledger }

    package var body: some View {
        GeometryReader { proxy in
            let height = proxy.size.height
            ZStack(alignment: .top) {
                // Translucent, the opaque window colour was a dark band down
                // the terminal's edge: a veil there instead.
                Rectangle().fill(theme.isTranslucent ? theme.rowHover : theme.win.opacity(0.5))
                if let viewport = ledger.viewport {
                    RoundedRectangle(cornerRadius: 3)
                        .fill(theme.text.opacity(0.14))
                        .frame(height: max(24, span(viewport, height)))
                        .offset(y: start(viewport, height))
                        .padding(.horizontal, 3)
                }
                ForEach(marks) { mark in
                    RoundedRectangle(cornerRadius: 1)
                        .fill(mark.color)
                        .frame(height: mark.failed ? 4 : 2)
                        // Its own tooltip (TERM-U7): the command and how it
                        // went, over a band taller than the 2 pt it draws.
                        .frame(height: Self.markReach * 2)
                        .contentShape(Rectangle())
                        .help(mark.label)
                        .offset(y: mark.y * height - Self.markReach)
                        .padding(.horizontal, mark.failed ? 2 : 4)
                }
            }
            .contentShape(Rectangle())
            // A click puts what was under it at the top of the viewport (a
            // mark: its command); a drag moves the viewport with the
            // pointer, as a scrollbar's thumb does.
            .gesture(
                DragGesture(minimumDistance: 0)
                    .onChanged { drag in
                        if !dragging, abs(drag.translation.height) < 3 { return }
                        dragging = true
                        scroll(blocks.mapScroll(toFraction: drag.location.y / max(height, 1), dragging: true))
                    }
                    .onEnded { drag in
                        if !dragging {
                            scroll(
                                blocks.mapScroll(
                                    toFraction: drag.location.y / max(height, 1), dragging: false,
                                    tolerance: Self.markReach / max(height, 1)))
                        }
                        dragging = false
                        blocks.mapScrollEnded()
                    })
        }
        .frame(width: Self.width)
        .opacity(blocks.showMap ? 1 : 0)
        .motionAnimation(.easeOut(duration: 0.18), value: blocks.showMap)
        // It lies over the terminal's right edge, so while it is invisible
        // it must be as if it were not there — otherwise selecting text at
        // the edge of a pane would hit the map instead.
        .allowsHitTesting(blocks.showMap)
        .onHover { blocks.hoverMap($0) }
        .help("The scrollback — a mark for each command, red where one failed. Drag to scroll, click to jump")
        // A11Y-G6: one element, the map in words; its marks are drawn only.
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Scrollback map")
        .accessibilityValue(ledger.accessibilitySummary)
        .accessibilityHidden(!blocks.showMap)
    }

    private struct Mark: Identifiable {
        let id: Int
        let y: Double
        let failed: Bool
        let color: Color
        let label: String
    }

    private var marks: [Mark] {
        ledger.blocks.compactMap { block in
            guard let position = ledger.position(of: block) else { return nil }
            return Mark(
                id: block.id, y: position.lowerBound, failed: block.failed,
                color: block.failed ? TabStatusStyle.failed : (block.isRunning ? TabStatusStyle.working : theme.text3),
                label: block.mapLabel)
        }
    }

    private func start(_ range: ClosedRange<Double>, _ height: CGFloat) -> CGFloat {
        CGFloat(range.lowerBound) * height
    }

    private func span(_ range: ClosedRange<Double>, _ height: CGFloat) -> CGFloat {
        CGFloat(range.upperBound - range.lowerBound) * height
    }
}
