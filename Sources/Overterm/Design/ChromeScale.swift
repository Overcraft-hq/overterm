import SwiftUI

/// The chrome's few sizes (docs/design-system.md): a text size, a corner or
/// a gap is one of these, so two pages built apart still look alike. The
/// numbers are the design's at 100%; `ChromeMetrics` scales text by the
/// setting. `DesignScaleTests` counts the literals that are none of them and
/// lets no module gain one.
package enum ChromeText: CGFloat, CaseIterable, Sendable {
    /// A page's name in its header.
    case pageTitle = 20
    /// A detail's name, an empty state's sentence.
    case sectionTitle = 15
    /// A card's or a group's name.
    case emphasis = 13
    /// A list's row, a field, a button.
    case body = 12
    /// A second line, a pill, numbers beside a name.
    case supporting = 11
    /// A caption in capitals, a chart's axis.
    case label = 10

    /// At the interface's text size.
    package var size: CGFloat { ChromeMetrics.text(rawValue) }

    package func font(_ weight: Font.Weight = .regular, design: Font.Design = .default) -> Font {
        .system(size: size, weight: weight, design: design)
    }
}

/// A corner's radius, by what it is the corner of. A window's column is the
/// person's setting instead (`ChromeMetrics.cardRadius`).
package enum ChromeRadius {
    /// A tag, a key, a small mark with words in it.
    package static let badge: CGFloat = 4
    /// A button, a field, a row's highlight.
    package static let control: CGFloat = 6
    /// A box of text or a banner inside a page.
    package static let box: CGFloat = 8
    /// What floats over the window: a panel, a sheet's card.
    package static let panel: CGFloat = 12
}

/// A gap or a padding.
package enum ChromeSpace {
    package static let hair: CGFloat = 2
    package static let tight: CGFloat = 4
    package static let small: CGFloat = 6
    package static let regular: CGFloat = 8
    package static let wide: CGFloat = 12
    package static let section: CGFloat = 16
    package static let page: CGFloat = 20
}

extension View {
    /// The quiet ground a field, a chip or a note in a page stands on.
    package func quietGround(_ theme: ChromeTheme) -> some View {
        background(RoundedRectangle(cornerRadius: ChromeRadius.control).fill(theme.rowHover.opacity(0.7)))
    }
}
