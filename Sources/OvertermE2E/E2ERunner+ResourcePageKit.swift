#if E2E
import AppKit

/// The list pages' shared kit (CON-N3, `Sources/Overterm/ResourcePage`):
/// Docker's, Kubernetes' and Activity's detail is one pane, one width rule.
extension E2ERunner {
    /// The page's detail drawn as the kit's pane, within `ResourceDetailWidth`'s
    /// limits (the hairline beside it counted). Asks for the accessibility
    /// tree; the caller turns it on.
    package func resourceDetailPaneCheck(_ page: String, in view: NSView?) async {
        var width: CGFloat = 0
        let shown = await eventually(5) {
            width = view.flatMap { Self.accessibilityElement("resource.detail", in: $0) }?.frame.width ?? 0
            return width > 0
        }
        check(
            "\(page)'s detail is the shared pane, within the one width rule",
            shown && width >= ResourceDetailWidth.minimum && width <= ResourceDetailWidth.maximum + 1, "\(width) pt")
    }

    /// A failure's banner says Copy beside the page's own button (CON-G1).
    package func resourceBannerCheck(_ page: String, identifier: String, button: String, in view: NSView?) async {
        var text = ""
        let shown = await eventually(5) {
            text = view.flatMap { Self.accessibilityElement(identifier, in: $0) }?.text ?? ""
            return text.contains("Copy") && text.contains(button)
        }
        check("\(page)'s error banner offers Copy and \(button)", shown, text)
    }
}
#endif
