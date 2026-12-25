import Foundation
import UserNotifications

/// What a tab's notification sounds like, a setting a kind of event
/// (`notifications.soundWaiting`, `soundFinished`, `soundFailed`): macOS's
/// own notification sound, one of its alert sounds by name, or none.
package enum NotificationSound: Equatable, Sendable {
    /// The notification sound macOS plays for any app.
    case standard
    case silent
    /// One of `/System/Library/Sounds`, by its file's name without `.aiff`.
    case named(String)

    /// The alert sounds macOS ships, in the order its own settings list them.
    package static let names = [
        "Basso", "Blow", "Bottle", "Frog", "Funk", "Glass", "Hero", "Morse", "Ping", "Pop", "Purr", "Sosumi", "Submarine", "Tink",
    ]

    /// From settings.json; a name macOS doesn't have is the standard sound,
    /// never silence nobody asked for.
    package init(id: String) {
        switch id {
        case "none": self = .silent
        case let name where Self.names.contains(name): self = .named(name)
        default: self = .standard
        }
    }

    package var id: String {
        switch self {
        case .standard: "default"
        case .silent: "none"
        case .named(let name): name
        }
    }

    package static let options: [SettingOption] =
        [.init(value: "default", label: "Standard"), .init(value: "none", label: "None")] + names.map { .init(value: $0, label: $0) }

    package var system: UNNotificationSound? {
        switch self {
        case .standard: .default
        case .silent: nil
        case .named(let name): UNNotificationSound(named: UNNotificationSoundName("\(name).aiff"))
        }
    }
}
