#if E2E
import AppKit

/// The list pages' shared kit (CON-N3, `Sources/Overterm/ResourcePage`):
/// Docker's, Kubernetes' and Activity's detail is one pane, one width rule.
extension E2ERunner {
    /// The page's detail drawn as the kit's pane, within `ResourceDetailWidth`'s
    /// limits (the hairline beside it counted), its edge there to drag
    /// (CON-U6), the width it is left at kept for this page alone and drawn
    /// so, forgotten again by a double-click. Asks for the accessibility
    /// tree; the caller turns it on.
    /// What the pane's frame has beside the detail: the hairline, and the
    /// half of the edge's 7 pt band that lies over the list.
    package static let edgeAndHairline: CGFloat = 4

    package func resourceDetailPaneCheck(_ name: String, page: String, in view: NSView?) async {
        func drawn() -> CGFloat { view.flatMap { Self.accessibilityElement("resource.detail", in: $0) }?.frame.width ?? 0 }
        var width: CGFloat = 0
        let shown = await eventually(5) {
            width = drawn()
            return width > 0
        }
        check(
            "\(name)'s detail is the shared pane, within the one width rule",
            shown && width >= ResourceDetailWidth.minimum && width <= ResourceDetailWidth.maximum + Self.edgeAndHairline, "\(width) pt")
        let edge = view.flatMap { Self.accessibilityElement("resource.detail.edge", in: $0) }
        check("its edge is there to drag, said to VoiceOver", edge?.text.contains("Detail width") == true, edge?.text ?? "no edge")
        let widths = ResourceDetailWidths.shared
        let others = widths.widths.filter { $0.key != page }
        let asked: CGFloat = abs(width - 400) < 20 ? 460 : 400
        widths.set(asked, for: page)
        let resized = await eventually(5) {
            width = drawn()
            return abs(width - (asked + Self.edgeAndHairline)) <= 1
        }
        check("left at \(Int(asked)) pt, the detail is drawn so", resized, "\(width) pt")
        check(
            "kept for \(page) alone",
            AppEnvironment.defaults.double(forKey: ResourceDetailWidths.key(page)) == Double(asked)
                && widths.widths.filter { $0.key != page } == others, "\(widths.widths)")
        widths.set(nil, for: page)
        check("a double-click's reset forgets it", widths.width(of: page) == nil && AppEnvironment.defaults.object(forKey: ResourceDetailWidths.key(page)) == nil)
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
