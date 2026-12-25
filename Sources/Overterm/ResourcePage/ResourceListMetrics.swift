import SwiftUI

/// What every page's list is measured by (docs/design-system.md, Lists and
/// charts): a row's height, and what a cell with no number says.
package enum ResourceListMetrics {
    /// A row of one line; `ChromeMetrics.row` scales it by the settings.
    package static var rowHeight: CGFloat { ChromeMetrics.row(28) }
    /// A row with a second line.
    package static var tallRowHeight: CGFloat { ChromeMetrics.row(40) }
    /// What a cell with no number says.
    package static let missing = "–"

    /// Where a page's command bar floats: under its header.
    package static let floatTop: CGFloat = 70

    /// A number's font in a list.
    package static var numberFont: Font { ChromeText.supporting.font(design: .monospaced) }
}
