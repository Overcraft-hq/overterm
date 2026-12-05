import Foundation

extension PaletteItem {
    /// The selected row's verbs as ⌘K rows (SET-N1): the same `ResourceVerb`s
    /// its right-click menu draws, in the menu's order (the buttons', the
    /// rest's, removal), each doing what the menu item does — a write still
    /// asks first, because the verb's own `perform` is what asks. A verb
    /// that can't be done now is a row all the same, greyed with why; a
    /// submenu's items are rows of their own, `Parent ▸ Child`. Pure.
    package static func verbs(of selection: ResourceSelection, page: String) -> [PaletteItem] {
        var items: [PaletteItem] = []
        var seen = Set<String>()
        func add(_ verb: ResourceVerb, parent: ResourceVerb?) {
            let title = parent.map { "\($0.title) ▸ \(verb.title)" } ?? verb.title
            let unavailable = parent?.unavailable ?? verb.unavailable
            if !verb.children.isEmpty, unavailable == nil {
                for child in verb.children { add(child, parent: verb) }
                return
            }
            let id = "v.\(page).\(title)"
            guard seen.insert(id).inserted else { return }
            let key = parent == nil ? verb.key.map { "  \($0)" } ?? "" : ""
            let subtitle = unavailable.map { "\(selection.subject) — \($0)" } ?? selection.subject + key
            let perform = verb.perform
            var item = PaletteItem(
                id: id, group: .selection, title: title, subtitle: subtitle, symbol: (parent ?? verb).symbol,
                detail: "The selected row on the \(page) page, as its right-click menu has it"
            ) { _, _ in perform() }
            item.unavailable = unavailable
            items.append(item)
        }
        for place in [ResourceVerb.Place.button, .more, .remove] {
            for verb in selection.verbs where verb.place == place { add(verb, parent: nil) }
        }
        return items
    }
}
