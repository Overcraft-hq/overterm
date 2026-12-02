import Combine
import Foundation

/// Settings ▸ Accessibility (A11Y-N1): the four settings, handed to the
/// objects that already ask the system — `Motion`, `IncreaseContrast`,
/// `StatusShapes`, `Announcer`. Each defaults to following macOS, so
/// nothing changes for anyone who leaves them; set, it answers for this
/// app alone (a person who wants motion off only here, or the chrome at
/// high contrast over a faint terminal colour scheme).
///
/// A test's or a scenario's `override` on those objects still wins over
/// the setting.
@MainActor
package enum AccessibilityOptions {
    package enum MotionChoice: String, CaseIterable, Sendable {
        case system, reduced, full

        package var label: String {
            switch self {
            case .system: "As macOS (Reduce Motion)"
            case .reduced: "Reduced"
            case .full: "Full"
            }
        }

        /// `Motion.preference`: nil follows the system.
        package var preference: Bool? {
            switch self {
            case .system: nil
            case .reduced: true
            case .full: false
            }
        }
    }

    package enum ContrastChoice: String, CaseIterable, Sendable {
        case system, standard, high

        package var label: String {
            switch self {
            case .system: "As macOS (Increase Contrast)"
            case .standard: "Standard"
            case .high: "High"
            }
        }

        /// `IncreaseContrast.preference`: nil follows the system.
        package var preference: Bool? {
            switch self {
            case .system: nil
            case .standard: false
            case .high: true
            }
        }
    }

    package enum ShapesChoice: String, CaseIterable, Sendable {
        case system, always

        package var label: String {
            switch self {
            case .system: "As macOS (Differentiate Without Colour)"
            case .always: "Always"
            }
        }
    }

    /// The settings that are these.
    package static let keys: Set<String> = [
        "accessibility.motion", "accessibility.contrast", "accessibility.statusShapes", "accessibility.announceAgents",
    ]

    /// What the four settings say, read from `settings`; an unknown value
    /// is the default.
    package struct Choices: Equatable, Sendable {
        package var motion: MotionChoice = .system
        package var contrast: ContrastChoice = .system
        package var shapes: ShapesChoice = .system
        package var announceAgents = true

        package init(motion: MotionChoice = .system, contrast: ContrastChoice = .system, shapes: ShapesChoice = .system, announceAgents: Bool = true) {
            self.motion = motion
            self.contrast = contrast
            self.shapes = shapes
            self.announceAgents = announceAgents
        }

        package init(_ value: (String) -> SettingValue?) {
            motion = value("accessibility.motion")?.string.flatMap(MotionChoice.init(rawValue:)) ?? .system
            contrast = value("accessibility.contrast")?.string.flatMap(ContrastChoice.init(rawValue:)) ?? .system
            shapes = value("accessibility.statusShapes")?.string.flatMap(ShapesChoice.init(rawValue:)) ?? .system
            announceAgents = value("accessibility.announceAgents")?.bool ?? true
        }
    }

    /// Hands `choices` to the objects that act on them.
    package static func apply(
        _ choices: Choices, motion: Motion = .shared, contrast: IncreaseContrast = .shared, shapes: StatusShapes = .shared,
        announcer: Announcer = .shared
    ) {
        if motion.preference != choices.motion.preference { motion.preference = choices.motion.preference }
        if contrast.preference != choices.contrast.preference { contrast.preference = choices.contrast.preference }
        if shapes.always != (choices.shapes == .always) { shapes.always = choices.shapes == .always }
        announcer.announcesMarks = choices.announceAgents
    }

    private static var watching: AnyCancellable?

    /// Applies the settings now and again whenever one of them changes —
    /// once, at launch.
    package static func start(_ settings: Settings = .shared) {
        apply(Choices { settings.value($0) })
        guard watching == nil else { return }
        watching = settings.changes
            .filter { !$0.isDisjoint(with: keys) }
            .sink { _ in
                // `changes` is sent once the values are in (`Settings.set`).
                MainActor.assumeIsolated { apply(Choices { settings.value($0) }) }
            }
    }
}
