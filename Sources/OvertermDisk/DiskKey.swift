import Foundation

/// The Disk page's keys (docs/design/disk/analysis.md, 6.6), only while its
/// list has the keyboard. The structural keys are every page's
/// (docs/vocabulary.md, rules 1–3): ↩ opens a folder or a group, Esc goes
/// up, ⌫ is the page's destructive verb — Move to Trash…, asked —, `/` the
/// filter, `:` the bar, `?` these keys, `G` the next grouping. The letters
/// are Docker's and Kubernetes' where the verb is the same: `o` reveals,
/// `g` goes to its tab, `r` reads again; `x` ticks a row for the review
/// (6.6), as a mark, never a verb that changes anything by itself. Activity's `k`, which Disk
/// borrowed while it was Activity's section, went with the lift. `[` `]`
/// are Activity's ladder: the scope, Mac → Checkout → Tab. ⌥o is
/// `DiskPageModel.pressOption`'s. Pure.
package enum DiskKey: String, ResourceKey {
    case checkouts, tools, folders, volume, agents, grew
    case open, up, filter, command, help, group, narrower, wider
    case trash, clean, tick, reveal, goTo, measure
    case sortSize, sortFrees, sortName, sortUsed
    case earlier, later
    case treemap

    package var section: DiskPageModel.Section? {
        switch self {
        case .checkouts: .checkouts
        case .tools: .tools
        case .folders: .folders
        case .volume: .volume
        case .agents: .agents
        case .grew: .grew
        default: nil
        }
    }

    package var sheetGroup: String? {
        switch self {
        case .checkouts, .tools, .folders, .volume, .agents, .grew: "Sections"
        case .open, .up, .filter, .command, .help, .narrower, .wider: "Navigation"
        case .reveal, .goTo, .measure: "The selection"
        case .group, .sortSize, .sortFrees, .sortName, .sortUsed, .earlier, .later, .treemap: "The list"
        case .trash, .clean, .tick: "Verbs — each asked first"
        }
    }

    package var key: String {
        switch self {
        case .checkouts: "1"
        case .tools: "2"
        case .folders: "3"
        case .volume: "4"
        case .agents: "5"
        case .grew: "6"
        case .open: "↩"
        case .up: "Esc"
        case .filter: "/"
        case .command: ":"
        case .help: "?"
        case .group: "G"
        case .narrower: "["
        case .wider: "]"
        case .trash: "⌫"
        case .clean: "c"
        case .tick: "x"
        case .reveal: "o"
        case .goTo: "g"
        case .measure: "r"
        case .sortSize: "S"
        case .sortFrees: "F"
        case .sortName: "N"
        case .sortUsed: "U"
        case .earlier: "<"
        case .later: ">"
        case .treemap: "m"
        }
    }

    package var title: String {
        switch self {
        case .checkouts: "Checkouts: every checkout Overterm knows, by what removing it would free"
        case .tools: "Tools: the caches and what cleans them — the tools' own commands, typed in a tab"
        case .folders: "Folders: a folder ranked by size, the scope's checkout unless you choose one"
        case .volume: "Volume: the disk's figures and where each comes from"
        case .agents: "Agents: their transcripts and sessions, and the worktrees they made — read only"
        case .grew: "What Grew: each checkout's classes, the tools and the agents' files against an earlier checkpoint"
        case .open: "Open a folder or a group — a checkout opens in Folders"
        case .up: "Up a folder, or close the group"
        case .filter: "Filter — name:api is:idle is:merged is:running class:build >1gb -word a|b"
        case .command: "A section by name, then a filter — :checkouts is:idle, :tools, :/api the section shown"
        case .help: "These keys"
        case .group: "Group Checkouts by repository, by class, by tab group, or flat"
        case .narrower: "Narrower: the Mac, the selected tab's checkout, the tab"
        case .wider: "Wider, back to the whole Mac"
        case .trash: "Move to Trash… — asked; ticked rows reviewed together; a worktree: Remove Worktree…, the window's own removal"
        case .tick: "Tick a checkout's build output or dependencies for the review — again unticks; ⌫ reviews them"
        case .clean: "Clean: the tool's own command typed in a new tab, left for your Return — its dry run first; several tools selected: Clean Selected, on one question (⌫ too)"
        case .reveal: "Reveal in the Files panel — ⌥o in Finder"
        case .goTo: "Go to its tab"
        case .measure: "Measure again"
        case .sortSize: "Sort by size"
        case .sortFrees: "Sort by what it frees"
        case .sortName: "Sort by name"
        case .sortUsed: "Sort by when it was last changed"
        case .earlier: "What Grew: compare with an earlier checkpoint"
        case .later: "What Grew: compare with a later checkpoint"
        case .treemap: "The treemap of a checkout's folder, above Folders' list — ← → the tile beside; in Checkouts, the selected checkout's"
        }
    }

    /// ← and →, which `ResourceTable` reads: listed by `?`, never typed here.
    package static let footnote = "← → fold or unfold a group. Frees is what removing it gives back once the Trash is emptied — clones and hard links outside keep part."
}
