import AppKit
import GhosttyKit

/// The window a terminal is in, as libghostty's actions and the clipboard
/// reach it (`GhosttyRuntime`): `TerminalWindowController`, which sits
/// above this module.
@MainActor
package protocol TerminalWindowHost: NSWindowController {
    var store: TabStore { get }
    func tab(containing pane: TerminalView?) -> Tab?
    func blocks(of pane: TerminalView?) -> PaneBlocks
    func newTab(from source: TerminalView?, joining group: TabGroup.ID?)
    func split(_ source: TerminalView?, _ direction: SplitTree<TerminalView>.Direction)
    func focusSplit(from source: TerminalView?, _ focus: SplitTree<TerminalView>.Focus) -> Bool
    func resizeSplit(_ source: TerminalView?, toward direction: SplitTree<TerminalView>.Direction, points: Double)
    func equalizeSplits(_ source: TerminalView?)
    func toggleSplitZoom(_ source: TerminalView?)
    func confirmClipboard(_ confirmation: ClipboardConfirmation, from terminal: TerminalView, answer: @escaping @MainActor (Bool) -> Void)
    func showPalette(_ sender: Any?)
    func closeTabs(of view: TerminalView, mode: ghostty_action_close_tab_mode_e)
    func gotoTab(_ value: Int32) -> Bool
    func moveTab(of view: TerminalView, by amount: Int)
    /// Whether what is copied from `pane` is one of Overterm's secrets
    /// (`PasteboardMarks.writeSecret`): a pane that printed Terraform's
    /// secrets, one pinned to a cluster, a pod's — ⌘L's scrub rules.
    func copiesAreSensitive(from pane: TerminalView) -> Bool
}
