import Foundation

/// What a press on an Overgit row does (GIT-U3). Pure.
package enum OvergitRowTap: Equatable {
    case toggle
    /// What `head` has that `base` doesn't, in the right-hand pane.
    case compare(base: String, head: String)
    case none

    /// A branch row: a folder opens; a branch other than the checked-out
    /// one compares with it; the checked-out one, or one with nothing
    /// checked out, does nothing.
    package static func branch(isFolder: Bool, branch: String?, current: String?) -> OvergitRowTap {
        if isFolder { return .toggle }
        guard let branch, let current, branch != current else { return .none }
        return .compare(base: current, head: branch)
    }

    /// A tag's ref, spelled out — a branch of the same name never answers —
    /// and peeled: an annotated tag's own header would come first in `show`.
    package static func tagRef(_ name: String) -> String { "refs/tags/" + name + "^{commit}" }
}
