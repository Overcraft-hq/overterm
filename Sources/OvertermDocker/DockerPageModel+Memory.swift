import Combine
import Foundation

/// Where the Docker page was (DOCK-U8): its section, Running only, the
/// containers' order and folded projects, each detail's tab, each list's
/// selection and order — kept in `AppEnvironment.defaults`, never
/// settings.json, and never the filter. Every field optional: a value an
/// older or newer Overterm wrote, or none, leaves the page's own.
package struct DockerPageMemory: Codable, Equatable, Sendable {
    package struct Order: Codable, Equatable, Sendable {
        package var column: String
        package var ascending: Bool

        package init(_ sort: ResourceSort) {
            column = sort.column
            ascending = sort.ascending
        }

        package var sort: ResourceSort { ResourceSort(column: column, ascending: ascending) }
    }

    package var section: String?
    package var runningOnly: Bool?
    package var sort: String?
    /// Projects folded: a test run folds itself as it first shows.
    package var collapsed: [String]?
    package var detailTab: String?
    package var projectTab: String?
    package var imageTab: String?
    package var volumeTab: String?
    package var selection: [String]?
    package var imageSelection: [String]?
    package var volumeSelection: [String]?
    package var networkSelection: [String]?
    /// By section's name: `images`, `volumes`, `networks`.
    package var orders: [String: Order]?

    package init() {}

    /// Its key in the defaults.
    package static let key = "docker.page"

    package static func read(_ defaults: UserDefaults, key: String = key) -> DockerPageMemory? {
        guard let data = defaults.data(forKey: key) else { return nil }
        return try? JSONDecoder().decode(DockerPageMemory.self, from: data)
    }

    package func write(_ defaults: UserDefaults, key: String = Self.key) {
        guard let data = try? JSONEncoder().encode(self) else { return }
        defaults.set(data, forKey: key)
    }
}

extension DockerPageModel {
    /// What the page would remember now.
    package var memory: DockerPageMemory {
        var memory = DockerPageMemory()
        memory.section = section.rawValue
        memory.runningOnly = runningOnly
        memory.sort = sort.rawValue
        memory.collapsed = collapsed.filter { Self.session(of: $0) == nil }.sorted()
        memory.detailTab = detailTab.rawValue
        memory.projectTab = projectTab.rawValue
        memory.imageTab = imageTab.rawValue
        memory.volumeTab = volumeTab.rawValue
        memory.selection = selection.sorted()
        memory.imageSelection = imageSelection.sorted()
        memory.volumeSelection = volumeSelection.sorted()
        memory.networkSelection = networkSelection.sorted()
        var orders: [String: DockerPageMemory.Order] = [:]
        if let imageSort { orders[Section.images.rawValue] = .init(imageSort) }
        if let volumeSort { orders[Section.volumes.rawValue] = .init(volumeSort) }
        if let networkSort { orders[Section.networks.rawValue] = .init(networkSort) }
        memory.orders = orders
        return memory
    }

    /// The page where `memory` says it was: what no longer names a section
    /// or a tab is left as it is, Apple Containers only while the tool is
    /// there; a test run's folds stay the page's.
    package func apply(_ memory: DockerPageMemory) {
        if let section = memory.section.flatMap(Section.init(rawValue:)), section != .apple || apple.isInstalled { self.section = section }
        if let runningOnly = memory.runningOnly { self.runningOnly = runningOnly }
        if let sort = memory.sort.flatMap(DockerListSort.init(rawValue:)) { self.sort = sort }
        if let folded = memory.collapsed { collapsed.formUnion(folded.filter { Self.session(of: $0) == nil }) }
        if let tab = memory.detailTab.flatMap(ContainerTab.init(rawValue:)) { detailTab = tab }
        if let tab = memory.projectTab.flatMap(ProjectDetailView.Tab.init(rawValue:)) { projectTab = tab }
        if let tab = memory.imageTab.flatMap(DockerImageTab.init(rawValue:)) { imageTab = tab }
        // Files starts the volume's helper container: only when asked, never
        // by a page opened again — its Overview instead.
        if let tab = memory.volumeTab.flatMap(VolumeTab.init(rawValue:)) { volumeTab = tab == .files ? .overview : tab }
        if let ids = memory.selection { selection = Set(ids) }
        if let ids = memory.imageSelection { imageSelection = Set(ids) }
        if let ids = memory.volumeSelection { volumeSelection = Set(ids) }
        if let ids = memory.networkSelection { networkSelection = Set(ids) }
        if let orders = memory.orders {
            imageSort = orders[Section.images.rawValue]?.sort
            volumeSort = orders[Section.volumes.rawValue]?.sort
            networkSort = orders[Section.networks.rawValue]?.sort
        }
    }

    /// The window's page: back where it was left, then kept as it moves —
    /// written within a moment of a change, only when it differs.
    package func remember(in defaults: UserDefaults, key: String = DockerPageMemory.key) {
        if let memory = DockerPageMemory.read(defaults, key: key) { apply(memory) }
        var written = memory
        remembering =
            objectWillChange
            // Throttled, not debounced: the page republishes every few
            // seconds (its usage), and a debounce restarted by each never
            // wrote. The latest goes at the interval's end, read then.
            .throttle(for: .milliseconds(500), scheduler: DispatchQueue.main, latest: true)
            .sink { [weak self] _ in
                guard let self else { return }
                let now = self.memory
                guard now != written else { return }
                written = now
                now.write(defaults, key: key)
            }
    }
}
