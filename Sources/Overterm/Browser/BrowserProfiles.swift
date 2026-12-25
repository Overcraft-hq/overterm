import Combine
import Foundation

/// A browser profile (as Chrome's: "Personal", "Work"): its own cookies,
/// logins, storage and history. "Default" always exists and keeps the
/// store every page had before profiles came (`BrowserDataStores.shared`,
/// or a checkout's), so nothing anyone had is lost; the others are each a
/// `WKWebsiteDataStore(forIdentifier:)` of their own UUID, kept with name
/// and colour in `browser.profiles`. While Default is the only one, no
/// profile shows anywhere.
package struct BrowserProfile: Equatable, Identifiable, Sendable {
    package static let defaultID = "default"
    package static let `default` = BrowserProfile(id: defaultID, name: "Default", color: .gray)

    /// `defaultID`, or a UUID's string.
    package var id: String
    package var name: String
    package var color: Color

    package init(id: String, name: String, color: Color) {
        self.id = id
        self.name = name
        self.color = color
    }

    package var isDefault: Bool { id == Self.defaultID }

    /// Its store's identifier; nil for Default, which keeps today's.
    package var storeIdentifier: UUID? { isDefault ? nil : UUID(uuidString: id) }

    /// The colours a profile can be: its dot and its pages' mark.
    package enum Color: String, CaseIterable, Sendable {
        case blue, green, orange, purple, pink, red, yellow, teal, gray

        package var label: String { rawValue.capitalized }

        /// sRGB, 0…1.
        package var rgb: (Double, Double, Double) {
            switch self {
            case .blue: (0.25, 0.52, 0.96)
            case .green: (0.30, 0.74, 0.39)
            case .orange: (0.98, 0.58, 0.20)
            case .purple: (0.63, 0.42, 0.90)
            case .pink: (0.94, 0.40, 0.66)
            case .red: (0.92, 0.30, 0.28)
            case .yellow: (0.96, 0.80, 0.22)
            case .teal: (0.22, 0.72, 0.76)
            case .gray: (0.55, 0.57, 0.60)
            }
        }
    }
}

/// The profile list, pure: read from and written to `browser.profiles`'
/// entries — `{ "<uuid>": { "name": "Work", "color": "blue" } }` — Default
/// first, the rest by name. An entry whose key isn't a UUID, or without a
/// name, is passed over.
package enum BrowserProfiles {
    package static let key = "browser.profiles"

    package static func list(_ entries: [String: [String: SettingValue]]) -> [BrowserProfile] {
        let others = entries.compactMap { id, fields -> BrowserProfile? in
            guard UUID(uuidString: id) != nil, let name = fields["name"]?.string?.trimmingCharacters(in: .whitespacesAndNewlines), !name.isEmpty
            else { return nil }
            return BrowserProfile(id: id.uppercased(), name: name, color: fields["color"]?.string.flatMap(BrowserProfile.Color.init(rawValue:)) ?? .blue)
        }
        return [.default] + others.sorted { ($0.name.localizedLowercase, $0.id) < ($1.name.localizedLowercase, $1.id) }
    }

    /// Whether any profile UI shows: only with two or more.
    package static func showsProfiles(_ list: [BrowserProfile]) -> Bool { list.count > 1 }

    /// `id` if it is one of `list`'s, else Default — a page restored after
    /// its profile was deleted, an old session's page.
    package static func resolve(_ id: String?, in list: [BrowserProfile]) -> String {
        guard let id, list.contains(where: { $0.id == id }) else { return BrowserProfile.defaultID }
        return id
    }

    package static func profile(_ id: String?, in list: [BrowserProfile]) -> BrowserProfile {
        list.first { $0.id == resolve(id, in: list) } ?? .default
    }

    /// A new profile added: its fresh id and the entries with it. Its name
    /// trimmed; one already used gets " 2", " 3"…
    package static func adding(
        _ name: String, color: BrowserProfile.Color, to entries: [String: [String: SettingValue]], id: UUID = UUID()
    ) -> (id: String, entries: [String: [String: SettingValue]]) {
        let taken = Set(list(entries).map { $0.name.localizedLowercase })
        let base = name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? "Profile" : name.trimmingCharacters(in: .whitespacesAndNewlines)
        var chosen = base
        var number = 2
        while taken.contains(chosen.localizedLowercase) {
            chosen = "\(base) \(number)"
            number += 1
        }
        var entries = entries
        entries[id.uuidString] = ["name": .string(chosen), "color": .string(color.rawValue)]
        return (id.uuidString, entries)
    }

    /// Renamed or recoloured; Default isn't an entry and stays as it is.
    package static func updating(
        _ id: String, name: String? = nil, color: BrowserProfile.Color? = nil, in entries: [String: [String: SettingValue]]
    ) -> [String: [String: SettingValue]] {
        guard let key = entries.keys.first(where: { $0.caseInsensitiveCompare(id) == .orderedSame }) else { return entries }
        var entries = entries
        if let name = name?.trimmingCharacters(in: .whitespacesAndNewlines), !name.isEmpty { entries[key]?["name"] = .string(name) }
        if let color { entries[key]?["color"] = .string(color.rawValue) }
        return entries
    }

    /// Without `id`; Default can't go.
    package static func removing(_ id: String, from entries: [String: [String: SettingValue]]) -> [String: [String: SettingValue]] {
        entries.filter { $0.key.caseInsensitiveCompare(id) != .orderedSame }
    }

    /// Whether something kept under `profile` (nil: Default's, as older
    /// files say it) shows under `filter` (nil: All Profiles).
    package static func matches(_ profile: String?, filter: String?) -> Bool {
        guard let filter else { return true }
        return (profile ?? BrowserProfile.defaultID) == filter
    }

    /// `browser.agentProfile`: "tab" — the tab's current profile, its
    /// showing page's, else the one new pages open in — or a profile's id,
    /// confining agents to it. One that is gone falls back to the tab's.
    package static let agentFollowsTab = "tab"

    package static func agentProfile(setting: String, showingPage: String?, newPages: String, in list: [BrowserProfile]) -> String {
        if setting != agentFollowsTab, list.contains(where: { $0.id == setting }) { return setting }
        return resolve(showingPage ?? newPages, in: list)
    }
}

/// Which profile new pages open in, and what the panel lists — the app's,
/// every window's (`AppEnvironment.defaults`, never settings.json). Setting
/// a profile sets both; All Profiles widens the list only.
@MainActor
package final class BrowserProfileState: ObservableObject {
    package static let shared = BrowserProfileState()

    private static let newPageKey = "browser.newPageProfile"
    private static let filterKey = "browser.panelProfileFilter"

    /// The profile a new page opens in, as known now (Default if it went).
    @Published package private(set) var newPageProfile: String
    /// The panel's filter: a profile's id, or nil for All Profiles.
    @Published package private(set) var panelFilter: String?

    private init() {
        newPageProfile = AppEnvironment.defaults.string(forKey: Self.newPageKey) ?? BrowserProfile.defaultID
        panelFilter = AppEnvironment.defaults.string(forKey: Self.filterKey)
    }

    /// The profiles, from settings.
    package var profiles: [BrowserProfile] { BrowserProfiles.list(Settings.shared.value(BrowserProfiles.key)?.entries ?? [:]) }

    /// New pages open in `id`, and the panel lists its own.
    package func choose(_ id: String) {
        let id = BrowserProfiles.resolve(id, in: profiles)
        newPageProfile = id
        panelFilter = id
        AppEnvironment.defaults.set(id, forKey: Self.newPageKey)
        AppEnvironment.defaults.set(id, forKey: Self.filterKey)
    }

    /// The panel lists every profile's; new pages keep theirs.
    package func showAll() {
        panelFilter = nil
        AppEnvironment.defaults.removeObject(forKey: Self.filterKey)
    }

    /// What applies now: a profile that went is Default; with one profile, no filter.
    package var currentNewPageProfile: String { BrowserProfiles.resolve(newPageProfile, in: profiles) }
    package var currentFilter: String? {
        let list = profiles
        guard BrowserProfiles.showsProfiles(list), let panelFilter else { return nil }
        return BrowserProfiles.resolve(panelFilter, in: list)
    }
}

/// What Settings ▸ Browser ▸ Profiles does to the list: through
/// `Settings` (a write the page's own), and a deletion's data with it.
@MainActor
package enum BrowserProfileActions {
    private static var entries: [String: [String: SettingValue]] { Settings.shared.value(BrowserProfiles.key)?.entries ?? [:] }

    /// A new profile; its id.
    @discardableResult
    package static func add(_ name: String, color: BrowserProfile.Color, by writer: SettingsWriter = .settingsPage) -> String {
        let added = BrowserProfiles.adding(name, color: color, to: entries)
        Settings.shared.set(BrowserProfiles.key, .entries(added.entries), by: writer)
        return added.id
    }

    package static func update(_ id: String, name: String? = nil, color: BrowserProfile.Color? = nil, by writer: SettingsWriter = .settingsPage) {
        Settings.shared.set(BrowserProfiles.key, .entries(BrowserProfiles.updating(id, name: name, color: color, in: entries)), by: writer)
    }

    /// The question a deletion asks first.
    package static func deleteQuestion(_ profile: BrowserProfile, openPages: Int) -> (title: String, detail: String) {
        let pages = openPages == 0 ? "" : " Its \(openPages == 1 ? "open page closes" : "\(openPages) open pages close")."
        return (
            "Delete the profile “\(profile.name)”?",
            "Its cookies, sign-ins, saved passwords, storage, history, saved addresses and recently closed pages are removed for good.\(pages) It can't be undone."
        )
    }

    /// How many pages of `id` are open, every window's.
    package static func openPages(_ id: String) -> Int {
        BrowserWorkspace.every.allObjects.reduce(0) { $0 + $1.pages.filter { $0.profile == id }.count }
    }

    /// Deleted, once asked: its pages closed everywhere, gone from the
    /// list, its addresses forgotten, then its store removed. Default can't
    /// be. Answers WebKit's error, if the store wouldn't go.
    package static func delete(_ id: String, by writer: SettingsWriter = .settingsPage) async -> Error? {
        guard id != BrowserProfile.defaultID else { return nil }
        for workspace in BrowserWorkspace.every.allObjects { workspace.closePages(ofProfile: id) }
        Settings.shared.set(BrowserProfiles.key, .entries(BrowserProfiles.removing(id, from: entries)), by: writer)
        BrowserAddressStore.shared.forget(profile: id)
        BrowserSitePermissionStore.shared.forget(profile: id)
        BrowserLogins.shared.removeProfile(id)
        if BrowserProfileState.shared.newPageProfile == id { BrowserProfileState.shared.choose(BrowserProfile.defaultID) }
        if BrowserProfileState.shared.panelFilter == id { BrowserProfileState.shared.showAll() }
        return await BrowserDataStores.removeProfileStore(id)
    }
}
