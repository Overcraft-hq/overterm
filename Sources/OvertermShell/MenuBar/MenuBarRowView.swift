import AppKit

/// An information line of the menu bar item's menu (`MenuBarMenu.Row`
/// with no action): its symbol, its words in the label's colour — never a
/// disabled item's faint grey, which the translucent menu all but hid —
/// a bar under a figure that has a whole, and the smaller line under it.
/// It picks nothing and isn't highlighted; VoiceOver reads it as one line
/// (`Row.spoken`). Drawn in the menu's own appearance, light or dark.
final class MenuBarRowView: NSView {
    static let width: CGFloat = 300

    private static let inset: CGFloat = 14
    private static let iconSize: CGFloat = 16
    private static let textX: CGFloat = inset + iconSize + 8
    private static let barHeight: CGFloat = 4

    private let icon = NSImageView()
    private let title = NSTextField(labelWithString: "")
    private let detail = NSTextField(labelWithString: "")
    private let bar = MenuBarMeterView()
    private var row: MenuBarMenu.Row?

    override var isFlipped: Bool { true }

    init() {
        super.init(frame: NSRect(x: 0, y: 0, width: Self.width, height: 24))
        autoresizingMask = [.width]
        icon.imageScaling = .scaleProportionallyDown
        icon.contentTintColor = .secondaryLabelColor
        title.font = .menuFont(ofSize: 0)
        title.textColor = .labelColor
        detail.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        detail.textColor = .secondaryLabelColor
        for label in [title, detail] {
            label.lineBreakMode = .byTruncatingTail
            label.maximumNumberOfLines = 1
            label.cell?.truncatesLastVisibleLine = true
        }
        for view in [icon, title, detail, bar] as [NSView] {
            view.setAccessibilityElement(false)
            addSubview(view)
        }
        setAccessibilityElement(true)
        setAccessibilityRole(.staticText)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    /// Shows `row`, in place while the menu is open.
    func show(_ row: MenuBarMenu.Row) {
        guard row != self.row else { return }
        self.row = row
        icon.image = row.symbol.flatMap { NSImage(systemSymbolName: $0, accessibilityDescription: nil) }?
            .withSymbolConfiguration(NSImage.SymbolConfiguration(pointSize: 13, weight: .regular))
        icon.contentTintColor = row.meter.map { MenuBarMeterView.color(of: $0.level, idle: .secondaryLabelColor) } ?? .secondaryLabelColor
        title.stringValue = row.title
        detail.stringValue = row.detail ?? ""
        detail.isHidden = row.detail == nil
        // A pressure or a low volume is said in its colour too.
        detail.textColor = row.detailWarns ? MenuBarMeterView.color(of: row.meter?.level ?? .warning, idle: .systemOrange) : .secondaryLabelColor
        bar.meter = row.meter
        bar.isHidden = row.meter == nil
        toolTip = row.detail.map { row.title + "\n" + $0 }
        setAccessibilityLabel(row.spoken)
        let height = Self.height(of: row)
        if frame.height != height { setFrameSize(NSSize(width: frame.width, height: height)) }
        needsLayout = true
    }

    /// Its height for `row`: a line, a bar, a smaller line.
    static func height(of row: MenuBarMenu.Row) -> CGFloat {
        var height: CGFloat = 4 + 17
        if row.meter != nil { height += 4 + barHeight }
        if row.detail != nil { height += 2 + 14 }
        return height + 5
    }

    override func layout() {
        super.layout()
        let width = bounds.width - Self.textX - Self.inset
        var y: CGFloat = 4
        icon.frame = NSRect(x: Self.inset, y: y, width: Self.iconSize, height: 17)
        title.frame = NSRect(x: Self.textX, y: y, width: width, height: 17)
        y += 17
        if !bar.isHidden {
            bar.frame = NSRect(x: Self.textX, y: y + 4, width: width, height: Self.barHeight)
            y += 4 + Self.barHeight
        }
        if !detail.isHidden { detail.frame = NSRect(x: Self.textX, y: y + 2, width: width, height: 14) }
    }
}

/// A figure's bar: the track, then how full, in the accent colour —
/// orange at a warning, red when critical. Colours are resolved as it draws,
/// so it follows the menu's appearance.
final class MenuBarMeterView: NSView {
    var meter: MenuBarMenu.Meter? { didSet { if meter != oldValue { needsDisplay = true } } }

    static func color(of level: MenuBarMenu.Meter.Level, idle: NSColor = .controlAccentColor) -> NSColor {
        switch level {
        case .normal: idle
        case .warning: .systemOrange
        case .critical: .systemRed
        }
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let meter else { return }
        let radius = bounds.height / 2
        NSColor.quaternaryLabelColor.setFill()
        NSBezierPath(roundedRect: bounds, xRadius: radius, yRadius: radius).fill()
        guard meter.fraction > 0 else { return }
        // Never thinner than its own roundness: 1% still shows.
        let width = max(bounds.width * meter.fraction, bounds.height)
        Self.color(of: meter.level).setFill()
        NSBezierPath(roundedRect: NSRect(x: 0, y: 0, width: width, height: bounds.height), xRadius: radius, yRadius: radius).fill()
    }
}
