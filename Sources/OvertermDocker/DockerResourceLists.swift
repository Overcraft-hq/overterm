import Foundation

/// What the page's other lists show of what the model holds: each
/// section's own filter applied (DOCK-U2), and the sentence a list says
/// when it shows nothing. Pure.
package enum DockerResourceLists {
    package static func builds(_ builds: [DockerBuildRecord], filter: String) -> [DockerBuildRecord] {
        guard !filter.isEmpty else { return builds }
        return builds.filter { DockerPageModel.appleMatches(filter, [$0.name, $0.ref, $0.status]) }
    }

    package static func models(_ models: [RunnerModel], filter: String) -> [RunnerModel] {
        guard !filter.isEmpty else { return models }
        return models.filter { DockerPageModel.appleMatches(filter, [$0.name, $0.reference, $0.summary]) }
    }

    /// What an empty list says: nothing at all (`none`), or nothing the
    /// filter lets through. Nil while it shows something.
    package static func emptySentence(total: Int, shown: Int, filter: String, none: String) -> String? {
        guard shown == 0 else { return nil }
        return total == 0 || filter.isEmpty ? none : nothingMatches(filter)
    }

    /// Every list's line when its filter leaves nothing.
    package static func nothingMatches(_ filter: String) -> String { "Nothing matches “\(filter)”." }
}
