import Foundation

/// What a site may use (browser, daily driver): the camera, the microphone,
/// screen sharing, notifications and — where WebKit offers it (macOS 27) —
/// the location, each Ask, Allow or Block per site and per profile. Chosen
/// in the site menu on the address field's icon or in Settings ▸ Browser ▸
/// Site Permissions, or answered on a page's own question; never by an
/// agent: a page an agent drives is refused whatever was decided. Pure.
package enum BrowserSitePermissions {
    package enum Kind: String, CaseIterable, Codable, Sendable {
        case camera, microphone, screen, notifications, location

        package var title: String {
            switch self {
            case .camera: "Camera"
            case .microphone: "Microphone"
            case .screen: "Screen Sharing"
            case .notifications: "Notifications"
            case .location: "Location"
            }
        }

        /// What the page's question says it wants.
        package var noun: String {
            switch self {
            case .camera: "camera"
            case .microphone: "microphone"
            case .screen: "screen"
            case .notifications: "notifications"
            case .location: "location"
            }
        }
    }

    package enum Decision: String, CaseIterable, Codable, Sendable {
        case ask, allow, block

        package var title: String {
            switch self {
            case .ask: "Ask"
            case .allow: "Allow"
            case .block: "Block"
            }
        }
    }

    /// What a page's request gets.
    package enum Outcome: Equatable, Sendable {
        case grant
        case deny
        /// The person is asked; the answer is kept for the site.
        case ask
        /// An agent drives the page: refused, and the band says so.
        case refusedForAgent
    }

    /// A page's request for `kinds` (the camera and the microphone may come
    /// together): refused while an agent drives the page; else blocked if
    /// any is blocked, granted if all are allowed, asked otherwise.
    package static func outcome(_ decisions: [Decision], agentDriving: Bool) -> Outcome {
        if agentDriving { return .refusedForAgent }
        if decisions.contains(.block) { return .deny }
        if !decisions.isEmpty, decisions.allSatisfy({ $0 == .allow }) { return .grant }
        return .ask
    }

    /// The band's sentence when a request was refused because an agent drives the page.
    package static func agentRefusal(_ kind: Kind, site: String) -> String {
        "\(site) asked for the \(kind.noun) while an agent was using this page — refused: agents can never grant a permission."
    }

    /// A site as decisions are kept: `scheme://host[:port]`, the port only
    /// when it isn't the scheme's own; nil for anything but http and https.
    package static func site(of url: URL?) -> String? {
        guard let url, let scheme = url.scheme?.lowercased(), scheme == "http" || scheme == "https", let host = url.host?.lowercased(), !host.isEmpty
        else { return nil }
        return site(scheme: scheme, host: host, port: url.port ?? 0)
    }

    /// A WebKit origin's site.
    package static func site(scheme: String, host: String, port: Int) -> String {
        let scheme = scheme.lowercased()
        let defaultPort = scheme == "https" ? 443 : scheme == "http" ? 80 : 0
        return port == 0 || port == defaultPort ? "\(scheme)://\(host.lowercased())" : "\(scheme)://\(host.lowercased()):\(port)"
    }

    /// One decision, as the list in Settings shows it.
    package struct Entry: Codable, Equatable, Sendable, Identifiable {
        package var site: String
        package var kind: Kind
        package var decision: Decision
        package var id: String { "\(site) \(kind.rawValue)" }

        package init(site: String, kind: Kind, decision: Decision) {
            self.site = site
            self.kind = kind
            self.decision = decision
        }
    }

    /// Every profile's decisions: Ask is no entry.
    package struct Book: Codable, Equatable, Sendable {
        package var profiles: [String: [Entry]] = [:]

        package init() {}

        package func decision(_ kind: Kind, site: String, profile: String) -> Decision {
            profiles[profile]?.first { $0.site == site && $0.kind == kind }?.decision ?? .ask
        }

        package mutating func set(_ decision: Decision, _ kind: Kind, site: String, profile: String) {
            var entries = profiles[profile] ?? []
            entries.removeAll { $0.site == site && $0.kind == kind }
            if decision != .ask { entries.append(Entry(site: site, kind: kind, decision: decision)) }
            entries.sort { ($0.site, $0.kind.rawValue) < ($1.site, $1.kind.rawValue) }
            profiles[profile] = entries.isEmpty ? nil : entries
        }

        /// A site's every decision forgotten, in one profile.
        package mutating func forget(site: String, profile: String) {
            profiles[profile]?.removeAll { $0.site == site }
            if profiles[profile]?.isEmpty == true { profiles[profile] = nil }
        }

        /// A deleted profile's decisions go with it.
        package mutating func forget(profile: String) { profiles[profile] = nil }

        package func entries(profile: String) -> [Entry] { profiles[profile] ?? [] }

        /// The sites a profile has decided for, in order, each with its decisions.
        package func sites(profile: String) -> [(site: String, entries: [Entry])] {
            let entries = self.entries(profile: profile)
            var order: [String] = []
            for entry in entries where !order.contains(entry.site) { order.append(entry.site) }
            return order.map { site in (site, entries.filter { $0.site == site }) }
        }

        /// The notifications' state the page's shim starts with, per site:
        /// "granted", "denied"; a site not listed is "default".
        package func notificationStates(profile: String) -> [String: String] {
            var states: [String: String] = [:]
            for entry in entries(profile: profile) where entry.kind == .notifications {
                states[entry.site] = entry.decision == .allow ? "granted" : "denied"
            }
            return states
        }

        /// The sites whose screen sharing is blocked.
        package func screenBlocked(profile: String) -> [String] {
            entries(profile: profile).filter { $0.kind == .screen && $0.decision == .block }.map(\.site)
        }
    }

    /// What the page's `Notification.permission` says for a decision.
    package static func notificationState(_ decision: Decision) -> String {
        switch decision {
        case .ask: "default"
        case .allow: "granted"
        case .block: "denied"
        }
    }
}

/// Where Settings ▸ Browser's Site Permissions list is: the site menu's
/// Site Settings… scrolls there.
package enum BrowserSitePermissionsSettingsAnchor {
    package static let id = "browser.sitePermissionsList"
}
