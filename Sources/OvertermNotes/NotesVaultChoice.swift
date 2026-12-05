import Foundation

/// Which vault a window's Notes panel shows (NOTE-N10): the app's one
/// vault (`NotesModel.shared`), or the `docs/` folder of the checkout the
/// window's selected tab works in, opened as a second vault beside it.
/// Memory only, a window's own; the app's vault is never switched by it.
@MainActor
package final class NotesVaultChoice: ObservableObject {
    /// The vault the panel shows.
    @Published package private(set) var model: NotesModel
    /// The checkout the window's selected tab works in, whose `docs/` the
    /// header offers.
    @Published package var checkout: URL?

    package init(model: NotesModel = .shared) {
        self.model = model
    }

    /// Whether the panel shows a checkout's docs rather than the app's vault.
    package var showsDocs: Bool { model.docsCheckout != nil }

    /// The checkout's `docs/` the header offers: only a folder that is
    /// there, never made — one stat, read while the panel draws.
    package var docsOffer: URL? {
        guard let checkout else { return nil }
        return NotesModel.docsFolder(of: checkout)
    }

    /// Shows `checkout`'s docs as the panel's vault; false when it has none.
    @discardableResult
    package func showDocs(of checkout: URL) -> Bool {
        guard let docs = NotesModel.docs(of: checkout) else { return false }
        model = docs
        return true
    }

    /// Back to the app's one vault.
    package func showAppVault() {
        model = .shared
    }
}
