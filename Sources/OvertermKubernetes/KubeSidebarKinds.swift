import Foundation

/// The sidebar's kinds past its sections: the favourites on top
/// (`kubernetes.favoriteKinds`, by kubectl's full name, in its order) and
/// what a filter over every kind finds. Pure.
package enum KubeSidebarKinds {
    /// The favourites this context serves, each once; one it doesn't serve is left out, not forgotten.
    package static func favorites(_ names: [String], in catalog: KubeKindCatalog) -> [KubeResourceKind] {
        var seen: Set<String> = []
        return names.compactMap { name in seen.insert(name).inserted ? catalog.kind(fullName: name) : nil }
    }

    /// The kinds `text` finds, as many words as it has all in a kind's
    /// title, full name or short names: a short name typed whole first
    /// (`po`), then a title or name that starts with it, then the rest,
    /// each in the sections' order.
    package static func matches(_ text: String, in catalog: KubeKindCatalog) -> [KubeResourceKind] {
        let words = text.lowercased().split(whereSeparator: \.isWhitespace).map(String.init)
        guard !words.isEmpty else { return [] }
        let whole = words.joined(separator: " ")
        var ranked: [[KubeResourceKind]] = [[], [], []]
        for kind in catalog.all {
            let title = KubeKindCatalog.title(of: kind).lowercased()
            let name = kind.fullName.lowercased()
            let short = kind.shortNames.map { $0.lowercased() }
            guard words.allSatisfy({ word in title.contains(word) || name.contains(word) || short.contains(word) }) else { continue }
            ranked[short.contains(whole) ? 0 : title.hasPrefix(whole) || name.hasPrefix(whole) ? 1 : 2].append(kind)
        }
        return ranked.flatMap { $0 }
    }
}

extension KubernetesPageModel {
    package static let favoritesKey = "kubernetes.favoriteKinds"

    /// The favourites the shown context serves.
    package var favoriteKinds: [KubeResourceKind] { KubeSidebarKinds.favorites(model.favoriteKinds, in: model.catalog) }

    /// What the sidebar's filter finds; nil while it is empty.
    package var foundKinds: [KubeResourceKind]? {
        kindFilter.contains { !$0.isWhitespace } ? KubeSidebarKinds.matches(kindFilter, in: model.catalog) : nil
    }

    package func isFavorite(_ kind: KubeResourceKind) -> Bool { model.favoriteKinds.contains(kind.fullName) }

    /// `kind` among the favourites — last — or not: `kubernetes.favoriteKinds`
    /// written through the store, in place, as a context's pin is. A file
    /// that doesn't parse writes nothing, said.
    package func setFavorite(_ kind: KubeResourceKind, _ favorite: Bool) {
        let title = KubeKindCatalog.title(of: kind)
        guard let current = settingsStore.fileValue(Self.favoritesKey) else {
            writeStatus = .failed(
                "settings.json doesn't parse, so \(title) wasn't \(favorite ? "added to" : "removed from") Favourites: fix it in Settings ▸ Kubernetes first.")
            return
        }
        let names = current.list ?? []
        let next = favorite ? (names.contains(kind.fullName) ? names : names + [kind.fullName]) : names.filter { $0 != kind.fullName }
        guard next != names else { return }
        if let spec = SettingsSchema.byKey[Self.favoritesKey], let problem = spec.problem(with: .list(next)) {
            writeStatus = .failed(problem)
            return
        }
        objectWillChange.send()
        settingsStore.set(Self.favoritesKey, .list(next))
    }

    /// The filter's ↩: the first kind found shown, the list given the keyboard.
    package func submitKindFilter() {
        guard let kind = foundKinds?.first else { return }
        kindFilter = ""
        showKind(kind)
        giveListTheKeyboard()
    }

    /// Whether the sidebar shows a section's kinds: the section shown, and those a chevron unfolded.
    package func isOpen(_ section: KubeSection) -> Bool {
        openSections.contains(section) || (section == self.section && !shownSectionFolded)
    }

    /// A section folded or unfolded without going to it.
    package func toggleSection(_ section: KubeSection) {
        let open = isOpen(section)
        if open { openSections.remove(section) } else { openSections.insert(section) }
        if section == self.section { shownSectionFolded = open }
    }
}
