import AppKit
import SwiftUI

/// How wide a list page's detail is — Docker's, Kubernetes', Activity's —
/// one rule for all of them: a share of the room the list and the detail
/// have together, never narrower than `minimum`, never wider than
/// `maximum`, and never so wide the list keeps less than `listMinimum`.
package enum ResourceDetailWidth {
    package static let minimum: CGFloat = 320
    package static let maximum: CGFloat = 640
    /// What the list keeps beside the detail, whatever the detail asks.
    package static let listMinimum: CGFloat = 320
    /// The detail's share before anybody has said otherwise…
    package static let share: CGFloat = 0.45
    /// …up to this much.
    package static let preferredMaximum: CGFloat = 560

    /// The detail's width in `available` points (the list's and the
    /// detail's together); `preferred` is a width somebody asked for.
    package static func width(available: CGFloat, preferred: CGFloat? = nil) -> CGFloat {
        let ceiling = max(minimum, min(maximum, available - listMinimum))
        let wanted = preferred ?? min(preferredMaximum, available * share)
        return min(ceiling, max(minimum, wanted))
    }

    /// A drag of the detail's edge: rightwards narrows it, leftwards widens
    /// it, from the width it had when the drag began.
    package static func dragged(from start: CGFloat, by translation: CGFloat, available: CGFloat) -> CGFloat {
        width(available: available, preferred: start - translation)
    }

    /// VoiceOver's increment and decrement of the edge, and the keyboard's.
    package static let step: CGFloat = 40

    package static func stepped(from current: CGFloat, wider: Bool, available: CGFloat) -> CGFloat {
        width(available: available, preferred: current + (wider ? step : -step))
    }
}

/// Each page's detail width, as its edge was last dragged — one a page
/// (`docker`, `kubernetes`, `activity`), kept in `AppEnvironment.defaults`
/// (an isolated run's own suite), none until somebody drags it.
@MainActor
package final class ResourceDetailWidths: ObservableObject {
    package static let shared = ResourceDetailWidths(defaults: AppEnvironment.defaults)

    @Published package private(set) var widths: [String: CGFloat]
    private let defaults: UserDefaults

    package init(defaults: UserDefaults) {
        self.defaults = defaults
        var read: [String: CGFloat] = [:]
        for (key, value) in defaults.dictionaryRepresentation() where key.hasPrefix(Self.prefix) {
            if let number = value as? NSNumber { read[String(key.dropFirst(Self.prefix.count))] = CGFloat(number.doubleValue) }
        }
        widths = read
    }

    package static let prefix = "resourceDetail.width."
    package static func key(_ page: String) -> String { prefix + page }

    /// The width the page's edge was left at, if it was dragged.
    package func width(of page: String) -> CGFloat? { widths[page] }

    /// Kept for the page, within the limits; nil forgets it (a double-click
    /// on the edge), and the page's detail takes its share again.
    package func set(_ width: CGFloat?, for page: String) {
        guard let width else {
            widths[page] = nil
            defaults.removeObject(forKey: Self.key(page))
            return
        }
        let kept = min(ResourceDetailWidth.maximum, max(ResourceDetailWidth.minimum, width.rounded()))
        guard widths[page] != kept else { return }
        widths[page] = kept
        defaults.set(Double(kept), forKey: Self.key(page))
    }
}

private struct ResourceDetailAvailableKey: EnvironmentKey {
    static let defaultValue: CGFloat? = nil
}

private struct ResourceDetailPageKey: EnvironmentKey {
    static let defaultValue: String? = nil
}

extension EnvironmentValues {
    /// The room a `ResourceDetailSplit` has for its list and its detail.
    package var resourceDetailAvailable: CGFloat? {
        get { self[ResourceDetailAvailableKey.self] }
        set { self[ResourceDetailAvailableKey.self] = newValue }
    }

    /// Whose detail width a `ResourceDetailSplit`'s pane keeps.
    package var resourceDetailPage: String? {
        get { self[ResourceDetailPageKey.self] }
        set { self[ResourceDetailPageKey.self] = newValue }
    }
}

/// A list page's list with its detail beside it: the list first, always —
/// moved into another container, SwiftUI made the list again, and its
/// table took the keyboard and its scroll with it — then, when there is
/// one, a `ResourceDetailPane`. Measures the room they share for the pane;
/// `page` names whose dragged width it keeps.
package struct ResourceDetailSplit<Content: View>: View {
    private let page: String
    private let content: Content

    package init(page: String, @ViewBuilder content: () -> Content) {
        self.page = page
        self.content = content()
    }

    package var body: some View {
        GeometryReader { geometry in
            HStack(spacing: 0) {
                content
            }
            .frame(width: geometry.size.width, height: geometry.size.height, alignment: .topLeading)
            .environment(\.resourceDetailAvailable, geometry.size.width)
            .environment(\.resourceDetailPage, page)
        }
    }
}

/// The detail beside a list: its edge — a hairline to drag, double-click
/// to give back its share, adjustable by VoiceOver — then the detail at
/// `ResourceDetailWidth`'s width of the split it is in, as the page's edge
/// was left (`ResourceDetailWidths`).
package struct ResourceDetailPane<Content: View>: View {
    @ObservedObject private var theme: ChromeTheme
    @ObservedObject private var widths = ResourceDetailWidths.shared
    @Environment(\.resourceDetailAvailable) private var measured
    @Environment(\.resourceDetailPage) private var page
    @State private var dragStart: CGFloat?
    @State private var dragging: CGFloat?
    /// True while a drag of the edge lasts; back to false however it ends —
    /// a cancelled one too, which `onEnded` never hears of.
    @GestureState private var pressing = false
    private let content: Content

    package init(theme: ChromeTheme, @ViewBuilder content: () -> Content) {
        self._theme = ObservedObject(wrappedValue: theme)
        self.content = content()
    }

    private var available: CGFloat { measured ?? ResourceDetailWidth.preferredMaximum / ResourceDetailWidth.share }

    private var width: CGFloat {
        dragging ?? ResourceDetailWidth.width(available: available, preferred: page.flatMap { widths.width(of: $0) })
    }

    package var body: some View {
        let width = self.width
        HStack(spacing: 0) {
            Rectangle().fill(theme.border).frame(width: 1)
                .overlay { edge(width) }
                .zIndex(1)
            content
                .frame(width: width)
                .frame(maxHeight: .infinity)
        }
        // A container of its own, so the identifier is the pane's and the
        // detail's own (`docker.volume.detail`…) stay theirs.
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("resource.detail")
    }

    /// The grab band over the hairline: 7 pt, the resize cursor while over it.
    private func edge(_ width: CGFloat) -> some View {
        Color.clear
            .frame(width: 7)
            .frame(maxHeight: .infinity)
            .contentShape(Rectangle())
            .onHover { inside in if inside { NSCursor.resizeLeftRight.push() } else { NSCursor.pop() } }
            .gesture(
                DragGesture(minimumDistance: 1, coordinateSpace: .global)
                    .updating($pressing) { _, pressing, _ in pressing = true }
                    .onChanged { value in
                        if dragStart == nil { dragStart = width }
                        dragging = ResourceDetailWidth.dragged(from: dragStart ?? width, by: value.translation.width, available: available)
                    }
                    .onEnded { _ in
                        if let page, let dragging { widths.set(dragging, for: page) }
                        dragStart = nil
                        dragging = nil
                    }
            )
            .onChange(of: pressing) { _, pressing in
                // A drag cancelled leaves no width half-dragged: after the
                // turn, so a finished one's `onEnded` has kept its width.
                guard !pressing else { return }
                DispatchQueue.main.async {
                    dragStart = nil
                    dragging = nil
                }
            }
            .simultaneousGesture(TapGesture(count: 2).onEnded { if let page { widths.set(nil, for: page) } })
            .help("Drag to resize the detail; double-click for its usual width")
            .accessibilityElement()
            .accessibilityLabel("Detail width")
            .accessibilityValue(Text(verbatim: "\(Int(width)) points"))
            .accessibilityAdjustableAction { direction in
                guard let page else { return }
                switch direction {
                case .increment: widths.set(ResourceDetailWidth.stepped(from: width, wider: true, available: available), for: page)
                case .decrement: widths.set(ResourceDetailWidth.stepped(from: width, wider: false, available: available), for: page)
                @unknown default: break
                }
            }
            .accessibilityIdentifier("resource.detail.edge")
    }
}
