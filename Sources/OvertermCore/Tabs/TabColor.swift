import SwiftUI

/// Colours a tab can be marked with — a fixed, Chrome-tab-group-like set
/// rather than a picker, so marks stay distinguishable at a glance.
package enum TabColor: String, CaseIterable, Identifiable {
    case red, orange, yellow, green, cyan, blue, purple, pink, gray

    package var id: String { rawValue }

    package var name: String { rawValue.capitalized }

    package var color: Color {
        switch self {
        case .red: Color(red: 0.94, green: 0.33, blue: 0.31)
        case .orange: Color(red: 0.98, green: 0.58, blue: 0.24)
        case .yellow: Color(red: 1.00, green: 0.88, blue: 0.29)
        case .green: Color(red: 0.36, green: 0.78, blue: 0.44)
        case .cyan: Color(red: 0.30, green: 0.78, blue: 0.85)
        case .blue: Color(red: 0.36, green: 0.56, blue: 0.96)
        case .purple: Color(red: 0.66, green: 0.47, blue: 0.94)
        case .pink: Color(red: 0.95, green: 0.45, blue: 0.70)
        case .gray: Color(red: 0.60, green: 0.60, blue: 0.62)
        }
    }
}

/// A program's glyph on a tab's tile (`TabProgram`).
extension TabProgram.Tint {
    /// Darker on a light tile, where the dark theme's would wash out.
    package func color(dark: Bool) -> Color {
        switch self {
        case .green: dark ? Color(red: 0.42, green: 0.80, blue: 0.50) : Color(red: 0.10, green: 0.45, blue: 0.20)
        case .cyan: dark ? Color(red: 0.36, green: 0.80, blue: 0.87) : Color(red: 0.00, green: 0.42, blue: 0.50)
        case .blue: dark ? Color(red: 0.50, green: 0.68, blue: 1.00) : Color(red: 0.12, green: 0.34, blue: 0.78)
        case .purple: dark ? Color(red: 0.76, green: 0.62, blue: 0.98) : Color(red: 0.43, green: 0.24, blue: 0.74)
        case .pink: dark ? Color(red: 0.96, green: 0.56, blue: 0.76) : Color(red: 0.68, green: 0.15, blue: 0.42)
        case .gray: dark ? Color(red: 0.72, green: 0.72, blue: 0.75) : Color(red: 0.36, green: 0.36, blue: 0.40)
        }
    }
}
