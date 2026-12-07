import Foundation

/// A secret env value shown or copied by hand (DOCK-G11): in memory only,
/// for a few seconds, never to an agent — and never on a remote or a
/// production engine. Pure.
package enum DockerSecretReveal {
    /// How long a value shows before it is masked again.
    package static let seconds = 30

    /// Why it can't be shown here, nil when it can.
    package static func refusal(remoteHost: String?, production: Bool) -> String? {
        if production { return "Not on a production engine: its values stay masked." }
        if let remoteHost { return "Not on a remote engine (\(remoteHost)): its values stay masked." }
        return nil
    }
}
