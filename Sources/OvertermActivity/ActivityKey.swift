import Foundation

/// The Activity page's keys (docs/design/activity/analysis.md, 6.3), only
/// while its list has the keyboard. Letters are case-sensitive, as Docker's
/// `d` and `D` are. ← and → aren't here: `ResourceTable` folds and unfolds
/// with them itself. `k` stops the selection the way its class asks
/// (Interrupt, Stop Agent, Stop), `K` force-quits it, `x` sends a signal
/// (`ActivityPageModel+Verbs`), `p` suspends or resumes it, `b` runs it in
/// the background or normally, `n` lowers its priority, `a` asks an agent
/// about it (`ActivityBrief`) — `f` frees a port through its owner's own verb,
/// or its holder's own (`ActivityPortHolder`); `l` the detail's Files tab:
/// its open files and sockets, read when asked. `e` opens a terminal in the
/// selection's folder, read at the focus level. ⌥o and ⌥r are
/// `ActivityPageModel.pressOption`'s. The structural keys are every page's
/// (CON-U1): ↩ the detail, Space shows or hides it, Esc closes it, ⌫ is
/// `k`'s; going to the tab moved to `g` — ↩ with the detail already
/// showing still goes there for 1.6.9 (`ActivityPageModel.press`). Pure.
package enum ActivityKey: String, ResourceKey {
    case processes, listening, leftBehind, disk
    case showDetail, detail, closeDetail, goTo, filter, command, help
    case open, reveal, tabInfo, sample, terminal, files
    case tree, group, narrower, wider
    case follow, pause, mine, connections, free
    case stop, forceQuit, signal, suspend, background, lower, ask
    case sortCPU, sortMemory, sortTime, sortPID, invert

    package var section: ActivityPageModel.Section? {
        switch self {
        case .processes: .processes
        case .listening: .listening
        case .leftBehind: .leftBehind
        case .disk: .disk
        default: nil
        }
    }

    /// The heading `?` lists it under (DISC-U6).
    package var sheetGroup: String? {
        switch self {
        case .processes, .listening, .leftBehind, .disk: "Sections"
        case .showDetail, .detail, .closeDetail, .goTo, .filter, .command, .help: "Navigation"
        case .open, .reveal, .tabInfo, .sample, .terminal, .files, .ask: "The selection"
        case .tree, .group, .narrower, .wider, .follow, .pause, .mine, .connections, .sortCPU, .sortMemory, .sortTime, .sortPID, .invert: "The list"
        case .stop, .forceQuit, .signal, .suspend, .background, .lower, .free: "Verbs — each asked first"
        }
    }

    package var key: String {
        switch self {
        case .processes: "1"
        case .listening: "2"
        case .leftBehind: "3"
        case .disk: "4"
        case .showDetail: "↩"
        case .detail: "Space"
        case .closeDetail: "Esc"
        case .goTo: "g"
        case .filter: "/"
        case .command: ":"
        case .help: "?"
        case .open: "o"
        case .reveal: "r"
        case .tabInfo: "i"
        case .sample: "s"
        case .terminal: "e"
        case .files: "l"
        case .tree: "t"
        case .group: "G"
        case .narrower: "["
        case .wider: "]"
        case .follow: "F"
        case .pause: "Z"
        case .mine: "u"
        case .connections: "c"
        case .free: "f"
        case .stop: "k"
        case .forceQuit: "K"
        case .signal: "x"
        case .suspend: "p"
        case .background: "b"
        case .lower: "n"
        case .ask: "a"
        case .sortCPU: "P"
        case .sortMemory: "M"
        case .sortTime: "T"
        case .sortPID: "N"
        case .invert: "I"
        }
    }

    /// ⌫, every page's destructive key: here `k`'s Stop, asked as it is.
    package var aliases: [String] { self == .stop ? ["⌫"] : [] }

    package var title: String {
        switch self {
        case .processes: "Processes"
        case .listening: "Listening"
        case .leftBehind: "Left Behind: what outlived its tab, its agent or an earlier Overterm"
        case .disk: "Disk: the caches and what cleans them, Big Files — there ↩ opens a folder, Esc goes up, r reveals, k (⌫) cleans or moves to the Trash, asked"
        case .showDetail: "The detail of the selection — when it already shows, still its tab (now g), as before, this version only"
        case .detail: "Show or hide the detail"
        case .closeDetail: "Close the detail"
        case .goTo: "Go to its tab and pane — a port: its process's row"
        case .filter: "Filter — name:node|bun cpu:>50 mem:>1g age:<5m port:3000 is:agent -user:root"
        case .command: "A section by name, then a filter — :listening port:3000, :left, :/node the section shown"
        case .help: "These keys"
        case .open: "Open its port in its tab's browser column — ⌥o the default browser"
        case .reveal: "Reveal its executable in Finder — ⌥r its folder"
        case .tabInfo: "Tab Info for its tab"
        case .sample: "Sample it in a new tab: sample <pid> 5"
        case .terminal: "A terminal in its folder, a new tab"
        case .files: "Its open files and sockets: the detail's Files, read now — yours only"
        case .tree: "Tree or flat"
        case .group: "Group by checkout, tab, agent, app, user or none"
        case .narrower: "Narrower: all tabs, the checkout, the tab"
        case .wider: "Wider, back to the whole Mac"
        case .follow: "Follow the selection as it moves"
        case .pause: "Pause updates"
        case .mine: "Yours only, or everyone's"
        case .connections: "Listening: your established connections too, paired end to end"
        case .free: "Listening: free the port through its owner — Stop Container, Stop Forward, Disconnect, Stop the Service, AirPlay's switch — or your process's own verb (Interrupt, Stop, Quit)"
        case .stop: "Stop it as its class asks: Interrupt a pane's foreground job (⌃C typed), Stop Agent, an app's Quit, Stop — asked (⌫ too); several rows: one sheet listing each"
        case .forceQuit: "Force Quit: SIGKILL to it alone — asked, and \"Stop it first?\" unless a Stop didn't end it; several rows: one sheet listing each"
        case .signal: "Send a signal: HUP, INT, QUIT, TERM, USR1, USR2, KILL, STOP or CONT — asked"
        case .suspend: "Suspend it — a pane's job with its pane, else with its tree — or Resume what Activity stopped; several rows: each alone, one sheet"
        case .background: "Run in Background, or Normally again — only what Activity put there"
        case .lower: "Lower Priority: nice +5, +10 or 20 — asked, since only an administrator raises it back"
        // The window's Ask an Agent by name, not its key: that is the person's to rebind.
        case .ask: "Ask an agent about it — where it runs, its usage, its ports and children, its command masked (Ask an Agent About the Selection too)"
        case .sortCPU: "Sort by CPU"
        case .sortMemory: "Sort by memory"
        case .sortTime: "Sort by CPU time"
        case .sortPID: "Sort by PID"
        case .invert: "Invert the sort"
        }
    }

    /// ← and →, which `ResourceTable` reads: listed by `?`, never typed here.
    package static let foldHelp = "← → fold or unfold the row"

    /// Rule 4 of docs/vocabulary.md, said where the keys are: the letters
    /// that are htop's, the one place a page's letters differ from Docker's
    /// and Kubernetes'.
    package static let htopNote =
        "k t l s F Z u and the sorts P M T N I are htop's letters, kept on purpose: the one place a page's letters differ from Docker's and Kubernetes', since they are the keys people here already know."

    /// Under `?`'s keys: ← →, then the htop note.
    package static let footnote = foldHelp + "\n" + htopNote
}
