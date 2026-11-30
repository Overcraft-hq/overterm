#if E2E
import AppKit
import Foundation

/// A11Y-G1: a pane as VoiceOver reads it — a text area named by its tab,
/// its value the screen's text, its selection within it, and a pane that
/// printed Terraform's secrets read scrubbed, as ⌘L hands it on. Read
/// through the view's own accessibility methods; nothing is posted.
extension E2ERunner {
    func paneAccessibilityChecks(_ pane: TerminalView) async {
        check("the pane is an accessibility element, a text area", pane.isAccessibilityElement() && pane.accessibilityRole() == .textArea)
        let title = app.tab(containing: pane)?.title ?? "?"
        check("named by its tab", pane.accessibilityLabel() == "Terminal, \(title)", pane.accessibilityLabel() ?? "nil")

        pane.insertText("echo voiceover-reads-this")
        pane.pressReturn()
        check(
            "its value is the screen's text",
            await eventually(8) { ((pane.accessibilityValue() as? String) ?? "").contains("\nvoiceover-reads-this") },
            String(((pane.accessibilityValue() as? String) ?? "").suffix(80)).debugDescription)
        let value = (pane.accessibilityValue() as? String) ?? ""
        check("its length is the value's", pane.accessibilityNumberOfCharacters() == (value as NSString).length)
        check("with no padding at its end", !value.hasSuffix(" ") && !value.hasSuffix("\n"))

        pane.selectAll(nil)
        let selected = await eventually(3) { !(pane.accessibilitySelectedText() ?? "").isEmpty }
        check("a selection is read", selected && (pane.accessibilitySelectedText() ?? "").contains("voiceover-reads-this"))
        let range = pane.accessibilitySelectedTextRange()
        check("…within the value", NSMaxRange(range) <= pane.accessibilityNumberOfCharacters(), "\(range)")

        // A pane that printed Terraform's secrets: read as ⌘L hands it on.
        pane.terraformSensitive = true
        pane.insertText("echo 'Authorization: Bearer acmevoicetok42'")
        pane.pressReturn()
        _ = await eventually(8) { (pane.visibleText ?? "").contains("\nAuthorization: Bearer") }
        let scrubbed = (pane.accessibilityValue() as? String) ?? ""
        check("a pane that printed secrets is read scrubbed", scrubbed.contains("Authorization") && !scrubbed.contains("acmevoicetok42"), String(scrubbed.suffix(120)).debugDescription)
        pane.terraformSensitive = false
    }
}
#endif
