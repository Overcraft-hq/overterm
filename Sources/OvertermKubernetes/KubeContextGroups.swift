import Foundation

/// The page's context list, in the order it is drawn (K8S-U8): the pinned
/// contexts first, in `kubernetes.pinnedContexts`' order, then the rest by
/// class — production, remote, local — each in kubectl's merge order.
/// A context whose `kubernetes.contexts` entry says `hidden: true` is left
/// out and counted, unless hidden ones are shown, or it is the one picked
/// (the page never loses the row it is on). Headings only when there is
/// more than one group: a list of one class needs none. Pure.
package enum KubeContextGroups {
    package enum Heading: String, CaseIterable, Sendable {
        case pinned, production, remote, local

        package var title: String {
            switch self {
            case .pinned: "Pinned"
            case .production: "Production"
            case .remote: "Remote"
            case .local: "Local"
            }
        }

        init(_ contextClass: KubeContextClass) {
            switch contextClass {
            case .production: self = .production
            case .remote: self = .remote
            case .local: self = .local
            }
        }
    }

    package struct Group: Equatable, Identifiable, Sendable {
        package let heading: Heading
        package let contexts: [KubeContext]
        package var id: String { heading.rawValue }
    }

    package struct Listing: Equatable, Sendable {
        package var groups: [Group] = []
        /// The hidden contexts' names, in kubectl's order — shown or not.
        package var hidden: [String] = []
        /// Whether the groups are worth a heading each.
        package var headed: Bool { groups.count > 1 }
        /// Every context drawn, in order.
        package var contexts: [KubeContext] { groups.flatMap(\.contexts) }
    }

    /// `contexts` (kubectl's order) as the sidebar draws them; `keep`, the
    /// context picked, is drawn even when hidden.
    package static func listing(_ contexts: [KubeContext], pinned: [String], showHidden: Bool, keep: String?) -> Listing {
        var listing = Listing()
        var shown: [KubeContext] = []
        for context in contexts {
            if context.settings.hidden == true {
                listing.hidden.append(context.name)
                guard showHidden || context.name == keep else { continue }
            }
            shown.append(context)
        }
        let byName = Dictionary(shown.map { ($0.name, $0) }, uniquingKeysWith: { first, _ in first })
        var seen = Set<String>()
        let pinnedShown = pinned.compactMap { name -> KubeContext? in
            guard seen.insert(name).inserted else { return nil }
            return byName[name]
        }
        if !pinnedShown.isEmpty { listing.groups.append(Group(heading: .pinned, contexts: pinnedShown)) }
        let rest = shown.filter { !seen.contains($0.name) }
        for heading in Heading.allCases where heading != .pinned {
            let members = rest.filter { Heading($0.contextClass) == heading }
            if !members.isEmpty { listing.groups.append(Group(heading: heading, contexts: members)) }
        }
        return listing
    }
}
