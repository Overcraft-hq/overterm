import Foundation

extension ComposePortStore {
    /// The ports the stacks inside a checkout were moved to (DB-N5): its
    /// saved database connections derived on them.
    package static func databaseMoves(in checkout: String) -> [DatabasePortMove] {
        moves(of: Array(shared.overrides.values), in: checkout)
    }

    /// TCP moves of the overrides whose folder is the checkout or inside it. Pure.
    /// Both sides' paths resolved alike (`/tmp` is `/private/tmp`).
    package nonisolated static func moves(of overrides: [ComposePortOverride], in checkout: String) -> [DatabasePortMove] {
        let checkout = DatabaseCheckouts.key(checkout)
        let inside = checkout.hasSuffix("/") ? checkout : checkout + "/"
        let here = overrides.filter { override in
            let folder = DatabaseCheckouts.key(override.folder)
            return folder == checkout || folder.hasPrefix(inside)
        }
        return here.flatMap(\.moves).filter { $0.proto == "tcp" }.map { DatabasePortMove(from: $0.from, to: $0.to) }
    }
}
