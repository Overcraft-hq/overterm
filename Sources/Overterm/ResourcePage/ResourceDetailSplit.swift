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
}

private struct ResourceDetailAvailableKey: EnvironmentKey {
    static let defaultValue: CGFloat? = nil
}

extension EnvironmentValues {
    /// The room a `ResourceDetailSplit` has for its list and its detail.
    package var resourceDetailAvailable: CGFloat? {
        get { self[ResourceDetailAvailableKey.self] }
        set { self[ResourceDetailAvailableKey.self] = newValue }
    }
}

/// A list page's list with its detail beside it: the list first, always —
/// moved into another container, SwiftUI made the list again, and its
/// table took the keyboard and its scroll with it — then, when there is
/// one, a `ResourceDetailPane`. Measures the room they share for the pane.
package struct ResourceDetailSplit<Content: View>: View {
    private let content: Content

    package init(@ViewBuilder content: () -> Content) {
        self.content = content()
    }

    package var body: some View {
        GeometryReader { geometry in
            HStack(spacing: 0) {
                content
            }
            .frame(width: geometry.size.width, height: geometry.size.height, alignment: .topLeading)
            .environment(\.resourceDetailAvailable, geometry.size.width)
        }
    }
}

/// The detail beside a list: a hairline, then the detail at
/// `ResourceDetailWidth`'s width of the split it is in.
package struct ResourceDetailPane<Content: View>: View {
    @ObservedObject private var theme: ChromeTheme
    @Environment(\.resourceDetailAvailable) private var available
    private let content: Content

    package init(theme: ChromeTheme, @ViewBuilder content: () -> Content) {
        self._theme = ObservedObject(wrappedValue: theme)
        self.content = content()
    }

    package var body: some View {
        HStack(spacing: 0) {
            Rectangle().fill(theme.border).frame(width: 1)
            content
                .frame(width: ResourceDetailWidth.width(available: available ?? ResourceDetailWidth.preferredMaximum / ResourceDetailWidth.share))
                .frame(maxHeight: .infinity)
        }
        // A container of its own, so the identifier is the pane's and the
        // detail's own (`docker.volume.detail`…) stay theirs.
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("resource.detail")
    }
}
