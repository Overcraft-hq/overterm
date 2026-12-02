import AppKit
import Combine
import SwiftUI

/// What a status dot says, beside its colour: the four shapes System
/// Settings ▸ Accessibility ▸ Display ▸ Differentiate Without Colour turns
/// a dot into — a check for good, a cross for failed, a ring for on its way,
/// filled for at rest.
package enum StatusDotKind: String, CaseIterable, Sendable {
    /// Running, open, connected, healthy.
    case good
    /// Failed, unhealthy, down.
    case failed
    /// On its way: connecting, starting, paused, waiting.
    case pending
    /// At rest, or nothing to say: stopped, closed, idle.
    case idle

    /// How it is drawn. Without the setting every kind is the plain dot it
    /// always was; with it, each kind its own shape.
    package enum Shape: Equatable, Sendable {
        /// A filled circle.
        case dot
        /// A circle's outline.
        case ring
        /// An SF Symbol, filled with the colour.
        case symbol(String)
    }

    /// The shape for this kind: the plain dot unless colour mustn't carry it
    /// alone. Pure — `StatusDotTests`.
    package func shape(differentiate: Bool) -> Shape {
        guard differentiate else { return .dot }
        switch self {
        case .good: return .symbol("checkmark.circle.fill")
        case .failed: return .symbol("xmark.circle.fill")
        case .pending: return .ring
        case .idle: return .dot
        }
    }

    /// The kind's word, for a dot whose caller has none of its own.
    package var word: String {
        switch self {
        case .good: "OK"
        case .failed: "Failed"
        case .pending: "In progress"
        case .idle: "Idle"
        }
    }
}

/// Differentiate Without Colour, asked in one place — `Motion`'s pattern:
/// `NSWorkspace` read and followed as it changes, `override` a test's or a
/// scenario's answer in place of the system's (SwiftUI's own
/// `accessibilityDifferentiateWithoutColor` can't be set from outside).
@MainActor
package final class StatusShapes: NSObject, ObservableObject {
    package static let shared = StatusShapes()

    /// Whether the dots take shapes now: the override, else the system.
    @Published package private(set) var differentiate: Bool

    package var override: Bool? {
        didSet { refresh() }
    }

    /// Settings ▸ Accessibility ▸ Status shapes set to Always: shapes
    /// whatever the system says. Off, the system decides.
    package var always = false {
        didSet { refresh() }
    }

    private let system: () -> Bool

    package init(
        system: @escaping () -> Bool = { NSWorkspace.shared.accessibilityDisplayShouldDifferentiateWithoutColor },
        center: NotificationCenter = NSWorkspace.shared.notificationCenter
    ) {
        self.system = system
        differentiate = system()
        super.init()
        center.addObserver(
            self, selector: #selector(displayOptionsChanged),
            name: NSWorkspace.accessibilityDisplayOptionsDidChangeNotification, object: nil)
    }

    @objc private func displayOptionsChanged(_ note: Notification) {
        refresh()
    }

    package func refresh() {
        let now = Self.decide(override: override, always: always, system: system())
        if now != differentiate { differentiate = now }
    }

    /// The override wins; without one, Always, else the system.
    package nonisolated static func decide(override: Bool?, always: Bool, system: Bool) -> Bool {
        override ?? (always || system)
    }
}

/// A status dot: its colour, a shape when Differentiate Without Colour is
/// on, and always its state's name for VoiceOver.
package struct StatusDot: View {
    package let kind: StatusDotKind
    package let color: Color
    package let label: String
    package var size: CGFloat
    @ObservedObject private var shapes = StatusShapes.shared

    package init(_ kind: StatusDotKind, color: Color, label: String? = nil, size: CGFloat = 7) {
        self.kind = kind
        self.color = color
        self.label = label ?? kind.word
        self.size = size
    }

    package var body: some View {
        shape
            .accessibilityElement()
            .accessibilityLabel(Text(verbatim: label))
            .accessibilityAddTraits(.isImage)
    }

    @ViewBuilder private var shape: some View {
        switch kind.shape(differentiate: shapes.differentiate) {
        case .dot:
            Circle().fill(color).frame(width: size, height: size)
        case .ring:
            Circle().strokeBorder(color, lineWidth: max(1.5, size / 4)).frame(width: size + 2, height: size + 2)
        case .symbol(let name):
            // A little larger than the dot: a check or a cross at 7 pt is a smudge.
            Image(systemName: name).resizable().scaledToFit().foregroundStyle(color)
                .frame(width: size + 3, height: size + 3)
        }
    }
}
