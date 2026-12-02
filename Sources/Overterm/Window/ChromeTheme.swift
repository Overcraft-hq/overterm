import AppKit
import SwiftUI

/// Colours for everything around the terminal — the window ground, the
/// cards floating on it, the tab strip, the sidebar — derived from the
/// terminal theme so the chrome reads as part of it.
///
/// Three grounds, a step apart, and the order matters: `win` is the
/// window itself and shows only *between* the cards; `card` is a panel
/// (sidebar, changes, the palette); `term` is the terminal's own
/// background. Everything else is text, a hairline, or a tint over one
/// of the three.
///
/// One object per window, handed to every SwiftUI root and kept: a theme
/// picked in Settings changes the colours in place and the chrome follows
/// without a relaunch (`TerminalWindowController.applyTerminalColors`).
/// The views observe it; the AppKit pieces (the window's own background,
/// the cards' fills, the dividers) are repainted by hand, since a layer
/// colour is nobody's binding.
@MainActor
package final class ChromeTheme: ObservableObject {
    /// Whether the terminal theme is dark — AppKit chrome (popovers, their
    /// buttons) takes the matching appearance.
    package private(set) var isDark: Bool = false

    // MARK: Grounds

    /// The window itself: what shows in the gaps between the cards.
    package private(set) var win: Color = Color.clear
    package private(set) var winNS: NSColor = NSColor.clear
    /// The hairline just inside the window's rounded edge.
    package private(set) var winEdge: Color = Color.clear
    /// A panel card — the sidebar, the changes pane, a popover's body.
    package private(set) var card: Color = Color.clear
    package private(set) var cardNS: NSColor = NSColor.clear
    /// The terminal's own background, and so a terminal card's fill.
    package private(set) var term: Color = Color.clear
    package private(set) var termNS: NSColor = NSColor.clear
    /// The hairline around a card, and between a card's header and body.
    package private(set) var border: Color = Color.clear
    package private(set) var borderNS: NSColor = NSColor.clear
    /// What a card drops onto the window. Clear in a dark theme, where
    /// the hairline carries the separation on its own.
    package private(set) var cardShadow: Color = Color.clear

    // MARK: Text

    /// Body text.
    package private(set) var text: Color = Color.clear
    /// The text colour for AppKit (and SyntaxPalette, which fades it for comments).
    package private(set) var textNS: NSColor = NSColor.clear
    /// Secondary text: a label beside the thing it names.
    package private(set) var text2: Color = Color.clear
    /// Tertiary text: metadata you read only when you look for it.
    package private(set) var text3: Color = Color.clear
    /// The two for AppKit (a list's text cells).
    package private(set) var text2NS: NSColor = NSColor.clear
    package private(set) var text3NS: NSColor = NSColor.clear
    /// Counts the colours' changes: a view that keeps what it drew by a key
    /// takes it in, so a theme picked draws it again.
    package private(set) var revision = 0

    // MARK: Fills

    /// The tile behind a small glyph (a tab's kind icon).
    package private(set) var iconBg: Color = Color.clear
    /// A selected row in a list.
    package private(set) var rowSel: Color = Color.clear
    /// A hovered row in a list.
    package private(set) var rowHover: Color = Color.clear
    /// The selected tab, which sits proud of the strip.
    package private(set) var tabSel: Color = Color.clear
    /// Its hairline and its drop shadow.
    package private(set) var tabSelEdge: Color = Color.clear
    package private(set) var tabSelShadow: Color = Color.clear
    /// A menu's body and its edge — translucent, over anything.
    package private(set) var menu: Color = Color.clear
    package private(set) var menuEdge: Color = Color.clear
    /// The chip stack on a collapsed group, and an idle segment in its
    /// progress strip.
    package private(set) var stackBg: Color = Color.clear
    package private(set) var segIdle: Color = Color.clear

    // MARK: Status

    /// Behind "N need you".
    package private(set) var attnBg: Color = Color.clear
    /// Status text, legible on `win` in both themes — the status *fills*
    /// stay the same hue in both (`TabStatusStyle`), only text shifts.
    package private(set) var orangeText: Color = Color.clear
    package private(set) var greenText: Color = Color.clear
    package private(set) var accentText: Color = Color.clear

    // MARK: Charts

    /// The charts' ten categorical colours, the appearance's
    /// (`TimeChartPalette`: each 3:1 at least against its card).
    package var chartPalette: [Color] { (isDark ? TimeChartPalette.dark : TimeChartPalette.light).map(\.color) }

    // MARK: Compatibility
    //
    // The names the chrome used before it had a vocabulary. Each is one of
    // the tokens above; call sites move over as their views are redrawn.

    /// The window's ground under the name the tab strip gave it. The strip
    /// is a panel now (`card`), reading as one piece with the sidebar it
    /// runs into; what is still painted in this darker ground is what
    /// floats over the window — the palette, the switcher, Tab Info — and
    /// the panes that frame their own content (the changes pane, the
    /// editor's header and status bar).
    package var strip: Color { win }
    package var stripNS: NSColor { winNS }
    /// Translucent, the window's ground (WindowGroundView); clear, opaque.
    package private(set) var groundNS: NSColor = .clear
    /// A panel's own background inside a card (the changes, the usage,
    /// Settings' list): `strip`, or nothing over a translucent ground.
    package private(set) var panelGround: Color = .clear
    package private(set) var panelGroundNS: NSColor = .clear
    package var selected: Color { tabSel }
    package var hover: Color { rowHover }
    package var dimText: Color { text2 }

    package init(background: NSColor, foreground: NSColor, opacity: CGFloat = 1, accent: NSColor? = nil, highContrast: Bool = false) {
        apply(background: background, foreground: foreground, opacity: opacity, accent: accent, highContrast: highContrast)
    }

    /// The two colours everything here is derived from (and the window's
    /// opacity, the contrast), kept so the same can be recognised and ignored.
    private var source: (background: NSColor, foreground: NSColor, opacity: CGFloat, accent: NSColor?, high: Bool)?
    /// Drawn at high contrast (`IncreaseContrast`): text to higher floors,
    /// heavier hairlines.
    package private(set) var highContrast = false
    /// Below 1, the window is translucent (Settings ▸ Appearance ▸ Opacity).
    package private(set) var opacity: CGFloat = 1
    package var isTranslucent: Bool { opacity < 1 }

    /// Recomputes every colour from a terminal theme's two. One signal for
    /// the lot: they only ever change together.
    ///
    /// The same pair changes nothing and says nothing — the config is
    /// reloaded for reasons that have nothing to do with colour (a
    /// keybinding, the font), and a view redrawn for no reason can take
    /// the keyboard away from the terminal.
    package func apply(
        background: NSColor, foreground: NSColor, opacity: CGFloat = 1, accent chosen: NSColor? = nil, highContrast high: Bool = false
    ) {
        if let source, source.background == background, source.foreground == foreground, source.opacity == opacity,
            source.accent == chosen, source.high == high
        {
            return
        }
        source = (background, foreground, opacity, chosen, high)
        objectWillChange.send()
        revision += 1
        self.opacity = opacity
        highContrast = high
        /// A hairline's or an edge's alpha: heavier at high contrast.
        func edge(_ alpha: CGFloat) -> CGFloat { high ? min(1, alpha * 3) : alpha }
        let bg = background.usingColorSpace(.sRGB) ?? background
        let fg = foreground.usingColorSpace(.sRGB) ?? foreground
        let isDark = bg.brightnessComponent < 0.5
        self.isDark = isDark

        func mix(_ base: NSColor, _ fraction: CGFloat, _ other: NSColor) -> NSColor {
            base.blended(withFraction: fraction, of: other) ?? base
        }
        /// An overlay that reads the same over any ground: white in a dark
        /// theme, black in a light one.
        func veil(_ alpha: CGFloat) -> Color {
            Color(nsColor: (isDark ? NSColor.white : .black).withAlphaComponent(alpha))
        }

        // Grounds. In a dark theme the window is a step *down* from the
        // terminal and the cards a step up; in a light one everything is a
        // step down from white, or the cards would be invisible.
        let winColor = mix(bg, isDark ? 0.35 : 0.08, .black)
        winNS = winColor
        win = Color(nsColor: winColor)
        winEdge = veil(edge(0.10))
        let cardColor = isDark ? mix(bg, 0.02, .white) : mix(bg, 0.03, .black)
        cardNS = cardColor
        card = Color(nsColor: cardColor)
        termNS = bg
        term = Color(nsColor: bg)
        let borderColor = (isDark ? NSColor.white : .black).withAlphaComponent(edge(0.08))
        borderNS = borderColor
        border = Color(nsColor: borderColor)
        cardShadow = isDark ? .clear : Color(nsColor: NSColor.black.withAlphaComponent(0.10))
        groundNS = .clear
        if opacity < 1 {
            // Translucent: one ground, painted once, behind everything but the
            // terminals (WindowGroundView). Anything painting a ground of its
            // own over it stacks a second layer — so the terminal's cards
            // paint nothing, a panel only a veil (its hairline tells it
            // apart), and `panelGround` is clear. `win` stays opaque: what
            // floats over a terminal (the palette, the switcher) must read.
            //
            // The ground's colour is the terminal's divided by the opacity:
            // a surface draws its background unpremultiplied (see
            // WindowGroundView), so at the same opacity it comes out that
            // much lighter than the plain colour would.
            func lift(_ value: CGFloat) -> CGFloat { min(1, value / opacity) }
            groundNS = NSColor(srgbRed: lift(bg.redComponent), green: lift(bg.greenComponent), blue: lift(bg.blueComponent), alpha: opacity)
            let veilNS = (isDark ? NSColor.white : .black).withAlphaComponent(0.035)
            cardNS = veilNS
            card = Color(nsColor: veilNS)
            termNS = .clear
            term = .clear
            cardShadow = .clear
        }
        panelGround = opacity < 1 ? .clear : win
        panelGroundNS = opacity < 1 ? .clear : winNS

        // Text. One hue, three weights of presence.
        textNS = fg
        text = Color(nsColor: fg)
        // Secondary and tertiary as fractions of the foreground — raised,
        // then mixed toward white or black, until they read on the window
        // and the cards (A11Y-U1: 4.5:1 and 3:1; at high contrast 7:1 and
        // 4.5:1), whatever the theme.
        func rgb(_ color: NSColor) -> ChromeContrast.RGB {
            let c = color.usingColorSpace(.sRGB) ?? color
            return ChromeContrast.RGB(Double(c.redComponent), Double(c.greenComponent), Double(c.blueComponent))
        }
        func ns(_ color: ChromeContrast.RGB, _ alpha: Double) -> NSColor {
            NSColor(srgbRed: CGFloat(color.red), green: CGFloat(color.green), blue: CGFloat(color.blue), alpha: CGFloat(alpha))
        }
        let grounds = [rgb(winColor), rgb(cardColor), rgb(bg)]
        let floors = ChromeContrast.floors(high: high)
        let second = ChromeContrast.floored(rgb(fg), alpha: 0.62, on: grounds, floor: floors.secondary, dark: isDark)
        let third = ChromeContrast.floored(rgb(fg), alpha: 0.54, on: grounds, floor: floors.tertiary, dark: isDark)
        text2NS = ns(second.color, second.alpha)
        text3NS = ns(third.color, third.alpha)
        text2 = Color(nsColor: text2NS)
        text3 = Color(nsColor: text3NS)

        // Fills.
        iconBg = veil(isDark ? 0.08 : 0.06)
        rowSel = veil(high ? (isDark ? 0.16 : 0.12) : (isDark ? 0.08 : 0.06))
        rowHover = veil(isDark ? 0.05 : 0.04)
        // The selected tab is the terminal in a light theme (it is the
        // brightest thing there) and a lift off the window in a dark one.
        tabSel = Color(nsColor: isDark ? mix(bg, 0.10, .white) : bg)
        tabSelEdge = veil(edge(isDark ? 0.12 : 0.10))
        tabSelShadow = Color(nsColor: NSColor.black.withAlphaComponent(isDark ? 0.40 : 0.12))
        menu = Color(nsColor: mix(isDark ? mix(bg, 0.18, .white) : mix(bg, 0.02, .black), 0.02, .white).withAlphaComponent(0.98))
        menuEdge = veil(edge(isDark ? 0.18 : 0.15))
        stackBg = Color(nsColor: isDark ? mix(bg, 0.10, .white) : bg)
        segIdle = veil(isDark ? 0.28 : 0.22)

        // Status. The fills are `TabStatusStyle`'s; these are the texts and
        // tints that have to stay legible on `win`.
        attnBg = Color(nsColor: TabStatusStyle.waitingNS.withAlphaComponent(isDark ? 0.16 : 0.18))
        orangeText = isDark ? Color(red: 1.00, green: 0.70, blue: 0.25) : Color(red: 0.60, green: 0.29, blue: 0.00)
        greenText = isDark ? Color(red: 0.36, green: 0.84, blue: 0.48) : Color(red: 0.10, green: 0.50, blue: 0.22)
        // The accent (Settings ▸ Appearance ▸ Accent colour): as chosen for
        // fills; for text, lifted on a dark ground or deepened on a light
        // one until it reads. Unset, Overterm's own blue.
        if let chosen = chosen?.usingColorSpace(.sRGB) {
            accentNS = chosen
            accent = Color(nsColor: chosen)
            accentText = Color(nsColor: Self.legible(chosen, onDark: isDark))
        } else {
            accentNS = NSColor(srgbRed: 0.04, green: 0.52, blue: 1.00, alpha: 1)
            accent = Color(nsColor: accentNS)
            accentText = isDark ? Color(red: 0.39, green: 0.82, blue: 1.00) : Color(red: 0.04, green: 0.38, blue: 0.79)
        }
    }

    /// The accent, as a fill: a selected thing, a primary button.
    package private(set) var accentNS: NSColor = .systemBlue
    package private(set) var accent: Color = .blue

    /// `colour` moved in brightness until text in it reads on the ground:
    /// at least 0.72 on a dark one, at most 0.55 on a light one.
    package nonisolated static func legible(_ colour: NSColor, onDark: Bool) -> NSColor {
        let rgb = colour.usingColorSpace(.sRGB) ?? colour
        var hue: CGFloat = 0
        var saturation: CGFloat = 0
        var brightness: CGFloat = 0
        var alpha: CGFloat = 0
        rgb.getHue(&hue, saturation: &saturation, brightness: &brightness, alpha: &alpha)
        let target = onDark ? max(brightness, 0.92) : min(brightness, 0.62)
        let lessSaturated = onDark && brightness < 0.72 ? saturation * 0.8 : saturation
        return NSColor(hue: hue, saturation: lessSaturated, brightness: target, alpha: 1)
    }
}

/// The strip's background: the window's colour, or nothing over a
/// translucent window's ground. A view, so it follows the theme.
package struct StripGround: View {
    @ObservedObject package var theme: ChromeTheme

    package init(theme: ChromeTheme) {
        self._theme = ObservedObject(wrappedValue: theme)
    }

    package var body: some View { theme.isTranslucent ? Color.clear : theme.strip }
}

/// Settings ▸ Appearance ▸ Accent colour.
package enum ChromeAccent: String, CaseIterable, Sendable {
    case overterm, system, terminal, blue, purple, pink, red, orange, yellow, green, teal, graphite

    package var label: String {
        switch self {
        case .overterm: "Overterm blue"
        case .system: "macOS accent"
        case .terminal: "The terminal theme's blue"
        default: rawValue.capitalized
        }
    }

    /// nil: Overterm's own, as before there was a choice.
    @MainActor package func color(isDark: Bool) -> NSColor? {
        switch self {
        case .overterm: nil
        case .system: NSColor.controlAccentColor
        // The theme's bright blue on a dark ground, its blue on a light one.
        case .terminal: GhosttyRuntime.shared.paletteColor(isDark ? 12 : 4)
        case .blue: NSColor(srgbRed: 0.04, green: 0.52, blue: 1.00, alpha: 1)
        case .purple: NSColor(srgbRed: 0.58, green: 0.36, blue: 0.96, alpha: 1)
        case .pink: NSColor(srgbRed: 0.96, green: 0.33, blue: 0.62, alpha: 1)
        case .red: NSColor(srgbRed: 0.94, green: 0.27, blue: 0.27, alpha: 1)
        case .orange: NSColor(srgbRed: 0.98, green: 0.55, blue: 0.13, alpha: 1)
        case .yellow: NSColor(srgbRed: 0.96, green: 0.77, blue: 0.10, alpha: 1)
        case .green: NSColor(srgbRed: 0.20, green: 0.74, blue: 0.40, alpha: 1)
        case .teal: NSColor(srgbRed: 0.10, green: 0.72, blue: 0.74, alpha: 1)
        case .graphite: NSColor(srgbRed: 0.55, green: 0.57, blue: 0.62, alpha: 1)
        }
    }
}
