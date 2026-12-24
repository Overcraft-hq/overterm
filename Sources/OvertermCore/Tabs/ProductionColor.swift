import AppKit
import SwiftUI

/// The red every page says production in, and a banner's warning orange.
package enum ProductionColor {
    package static let color = Color(red: 0.86, green: 0.17, blue: 0.17)
    package static let colorNS = NSColor(srgbRed: 0.86, green: 0.17, blue: 0.17, alpha: 1)
    /// A held change's and an edited object's banner (`KubeResourceBanner`).
    package static let warning = Color(red: 0.93, green: 0.6, blue: 0.2)
}
