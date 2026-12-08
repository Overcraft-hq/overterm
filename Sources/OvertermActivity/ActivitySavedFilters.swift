import Combine
import Foundation

/// A filter of the Activity page kept by name (ACT-N8): the section it
/// lists and the filter's text, applied again with one press — the menu
/// beside the filter field, ⌘K's item. Overterm's own come first and can't
/// be removed; the person's are kept in `Activity/filters.json` under the
/// support folder, never in a setting. A filter is words of the filter
/// language (`ActivityFilter`), never a value read from a process.
package struct ActivitySavedFilter: Codable, Equatable, Identifiable, Sendable {
    package var id: String
    package var name: String
    /// `ActivityPageModel.Section`'s raw value.
    package var section: String
    package var filter: String

    package init(id: String = UUID().uuidString, name: String, section: ActivityPageModel.Section, filter: String) {
        self.id = id
        self.name = name
        self.section = section.rawValue
        self.filter = filter
    }

    /// One of Overterm's own: never written, never removed.
    package var builtIn: Bool { id.hasPrefix(Self.builtInPrefix) }

    /// The section it lists; Processes for one an older build doesn't know.
    package var pageSection: ActivityPageModel.Section { ActivityPageModel.Section(rawValue: section) ?? .processes }

    /// `Listening · is:listening is:exposed`; a section alone when no text.
    package var said: String {
        let text = filter.trimmingCharacters(in: .whitespaces)
        return text.isEmpty ? pageSection.title : "\(pageSection.title) · \(text)"
    }

    static let builtInPrefix = "activity.builtin."

    /// Development servers of yours: what listens, or is known as a server.
    package static let devServers = ActivitySavedFilter(
        id: builtInPrefix + "servers", name: "Dev Servers", section: .processes, filter: "role:server is:mine")
    /// What closed tabs and ended agent runs left running (6.9).
    package static let strays = ActivitySavedFilter(id: builtInPrefix + "strays", name: "Strays", section: .leftBehind, filter: "")
    /// Intel code under Rosetta.
    package static let rosetta = ActivitySavedFilter(id: builtInPrefix + "rosetta", name: "Under Rosetta", section: .processes, filter: "is:rosetta")
    /// What keeps the Mac or its display awake.
    package static let preventingSleep = ActivitySavedFilter(
        id: builtInPrefix + "awake", name: "Preventing Sleep", section: .processes, filter: "is:awake")
    /// Listeners another machine can reach (ACT-N10): a wildcard or one
    /// address that isn't loopback, or a loopback one a tunnel client or an
    /// `ssh -R` publishes.
    package static let exposed = ActivitySavedFilter(
        id: builtInPrefix + "exposed", name: "Reachable from the Network", section: .listening, filter: "is:listening is:exposed")

    package static let builtIns: [ActivitySavedFilter] = [devServers, strays, rosetta, preventingSleep, exposed]
}

@MainActor
package final class ActivitySavedFilters: ObservableObject {
    package static let shared = ActivitySavedFilters(file: defaultFile)

    /// The support folder's (an isolated run's own, a unit test's too).
    package static var defaultFile: URL {
        AppEnvironment.supportDirectory.appendingPathComponent("Activity/filters.json")
    }

    package let file: URL
    /// The person's own, in the order saved.
    @Published package private(set) var saved: [ActivitySavedFilter] = []
    /// What couldn't be written, said plainly.
    @Published package private(set) var problem: String?

    /// Read here, once — a small file —, so reading the filters (a view's
    /// body, the palette's items) never publishes.
    package init(file: URL) {
        self.file = file
        load()
    }

    /// Overterm's own, then the person's by name.
    package var all: [ActivitySavedFilter] {
        ActivitySavedFilter.builtIns + saved.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    /// Kept — in place of one of the same name. Nil when there is nothing
    /// to keep: no name, no text on a section that needs one, or a
    /// built-in's name.
    @discardableResult
    package func save(name: String, section: ActivityPageModel.Section, filter: String) -> ActivitySavedFilter? {
        let name = name.trimmingCharacters(in: .whitespacesAndNewlines)
        let text = filter.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty, !text.isEmpty, !ActivitySavedFilter.builtIns.contains(where: { $0.name == name }) else { return nil }
        var kept = ActivitySavedFilter(name: name, section: section, filter: text)
        if let index = saved.firstIndex(where: { $0.name == name }) {
            kept.id = saved[index].id
            saved[index] = kept
        } else {
            saved.append(kept)
        }
        write()
        return kept
    }

    package func remove(_ id: String) {
        guard saved.contains(where: { $0.id == id }) else { return }
        saved.removeAll { $0.id == id }
        write()
    }

    private func load() {
        guard FileManager.default.fileExists(atPath: file.path) else { return }
        if let data = try? Data(contentsOf: file), let read = try? JSONDecoder().decode([ActivitySavedFilter].self, from: data) {
            saved = read.filter { !$0.builtIn }
        } else {
            // Set aside: the next save would write over what was in it.
            UnreadableFile.setAside(file)
        }
    }

    private func write() {
        do {
            try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            let encoder = JSONEncoder()
            encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
            try encoder.encode(saved).write(to: file, options: .atomic)
            problem = nil
        } catch {
            problem = "Couldn't save the filters to \(file.path): \(error.localizedDescription)"
        }
    }
}
