import AppKit
import WebKit

/// Device Mode's bar over the page: the device, its size, rotate, the
/// scale it is drawn at, then pixel ratio, the device's user agent, colour
/// scheme and print media. It only shows and reports: the page's mode is
/// the session's (`BrowserSession.setDeviceMode`).
@MainActor
package final class BrowserDeviceBar: NSView, NSTextFieldDelegate {
    /// The mode changed by a control.
    package var onChange: ((BrowserDeviceMode) -> Void)?
    /// The ×: Device Mode off.
    package var onClose: (() -> Void)?
    /// Capture All Sizes (BROW-N4): the page at several sizes, for an agent.
    package var onCapture: (() -> Void)?
    package static let height: CGFloat = 58

    package private(set) var mode: BrowserDeviceMode?
    package let presetButton = NSPopUpButton()
    package let widthField = NSTextField()
    package let heightField = NSTextField()
    package let rotateButton = NSButton()
    package let captureButton = NSButton()
    package let scaleLabel = NSTextField(labelWithString: "")
    package let ratioControl = NSSegmentedControl()
    package let userAgentBox = NSButton(checkboxWithTitle: "Device user agent", target: nil, action: nil)
    package let schemeButton = NSPopUpButton()
    package let printBox = NSButton(checkboxWithTitle: "Print", target: nil, action: nil)
    /// Why a control is greyed, when one is.
    package let noteLabel = NSTextField(labelWithString: "")

    package init(text: NSColor, background: NSColor) {
        super.init(frame: .zero)
        wantsLayer = true
        layer?.backgroundColor = background.cgColor
        identifier = NSUserInterfaceItemIdentifier("browserDeviceBar")
        clipsToBounds = true

        presetButton.controlSize = .small
        presetButton.font = .systemFont(ofSize: 11)
        for preset in BrowserDevicePresets.all {
            presetButton.addItem(withTitle: preset.title)
            presetButton.lastItem?.representedObject = preset.id
        }
        presetButton.menu?.addItem(.separator())
        presetButton.addItem(withTitle: "Custom")
        presetButton.lastItem?.representedObject = BrowserDevicePresets.customID
        presetButton.target = self
        presetButton.action = #selector(presetChosen)
        presetButton.identifier = NSUserInterfaceItemIdentifier("browserDevicePreset")
        presetButton.toolTip = "The device: its size and pixel ratio"

        for (field, name) in [(widthField, "Width"), (heightField, "Height")] {
            field.controlSize = .small
            field.font = .monospacedDigitSystemFont(ofSize: 11, weight: .regular)
            field.alignment = .center
            field.delegate = self
            field.target = self
            field.action = #selector(sizeTyped)
            field.toolTip = "\(name) in CSS pixels (\(BrowserDevicePresets.sizes.lowerBound)–\(BrowserDevicePresets.sizes.upperBound)); a size typed is Custom"
            field.identifier = NSUserInterfaceItemIdentifier("browserDevice\(name)")
            field.widthAnchor.constraint(equalToConstant: 48).isActive = true
        }
        let times = NSTextField(labelWithString: "×")
        times.font = .systemFont(ofSize: 11)
        times.textColor = text.withAlphaComponent(0.6)

        EditorHeaderView.style(rotateButton, "rotate.right", tip: "Rotate", color: text, target: self, action: #selector(rotatePressed), size: 12)
        rotateButton.identifier = NSUserInterfaceItemIdentifier("browserDeviceRotate")
        rotateButton.widthAnchor.constraint(equalToConstant: 24).isActive = true

        scaleLabel.font = .systemFont(ofSize: 11)
        scaleLabel.textColor = text.withAlphaComponent(0.6)
        scaleLabel.identifier = NSUserInterfaceItemIdentifier("browserDeviceScale")
        scaleLabel.lineBreakMode = .byTruncatingTail
        scaleLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        EditorHeaderView.style(
            captureButton, "rectangle.3.group", tip: "Capture All Sizes for an Agent — the page at a phone's, a tablet's, a laptop's and a desktop's size, light and dark",
            color: text, target: self, action: #selector(capturePressed), size: 12)
        captureButton.identifier = NSUserInterfaceItemIdentifier("browserDeviceCapture")
        captureButton.widthAnchor.constraint(equalToConstant: 24).isActive = true

        let close = NSButton()
        EditorHeaderView.style(close, "xmark", tip: "Device Mode Off", color: text, target: self, action: #selector(closePressed), size: 10)
        close.identifier = NSUserInterfaceItemIdentifier("browserDeviceClose")
        close.widthAnchor.constraint(equalToConstant: 22).isActive = true

        ratioControl.segmentCount = BrowserDevicePresets.pixelRatios.count
        for (index, ratio) in BrowserDevicePresets.pixelRatios.enumerated() {
            ratioControl.setLabel("\(ratio)x", forSegment: index)
            ratioControl.setWidth(28, forSegment: index)
        }
        ratioControl.controlSize = .small
        ratioControl.font = .systemFont(ofSize: 11)
        ratioControl.trackingMode = .selectOne
        ratioControl.target = self
        ratioControl.action = #selector(ratioChosen)
        ratioControl.identifier = NSUserInterfaceItemIdentifier("browserDeviceRatio")
        ratioControl.toolTip = "Pixel ratio: what the page reads as devicePixelRatio"

        for box in [userAgentBox, printBox] {
            box.controlSize = .small
            box.font = .systemFont(ofSize: 11)
            box.target = self
            box.action = #selector(switched)
        }
        userAgentBox.identifier = NSUserInterfaceItemIdentifier("browserDeviceUserAgent")
        userAgentBox.toolTip = "The device's Safari user agent; off gives back what View ▸ Develop ▸ User Agent says. The page loads again."
        printBox.identifier = NSUserInterfaceItemIdentifier("browserDevicePrint")
        printBox.toolTip = "CSS print media: the page as it prints"

        schemeButton.controlSize = .small
        schemeButton.font = .systemFont(ofSize: 11)
        for scheme in BrowserColorScheme.allCases {
            schemeButton.addItem(withTitle: scheme.title)
            schemeButton.lastItem?.representedObject = scheme.rawValue
        }
        schemeButton.target = self
        schemeButton.action = #selector(switched)
        schemeButton.identifier = NSUserInterfaceItemIdentifier("browserDeviceScheme")
        schemeButton.toolTip = "Colour scheme: what prefers-color-scheme says"

        noteLabel.font = .systemFont(ofSize: 10)
        noteLabel.textColor = text.withAlphaComponent(0.55)
        noteLabel.lineBreakMode = .byTruncatingTail
        noteLabel.identifier = NSUserInterfaceItemIdentifier("browserDeviceNote")
        noteLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        func row(_ views: [NSView]) -> NSStackView {
            let stack = NSStackView(views: views)
            stack.orientation = .horizontal
            stack.spacing = 6
            stack.alignment = .centerY
            stack.detachesHiddenViews = true
            stack.setClippingResistancePriority(.defaultLow, for: .horizontal)
            stack.translatesAutoresizingMaskIntoConstraints = false
            addSubview(stack)
            return stack
        }
        let spacer = NSView()
        spacer.setContentHuggingPriority(.init(1), for: .horizontal)
        let top = row([presetButton, widthField, times, heightField, rotateButton, scaleLabel, spacer, captureButton, close])
        let bottom = row([ratioControl, userAgentBox, schemeButton, printBox, noteLabel])
        NSLayoutConstraint.activate([
            top.topAnchor.constraint(equalTo: topAnchor, constant: 4),
            top.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 8),
            top.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -8),
            top.heightAnchor.constraint(equalToConstant: 24),
            bottom.topAnchor.constraint(equalTo: top.bottomAnchor, constant: 2),
            bottom.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 8),
            bottom.trailingAnchor.constraint(lessThanOrEqualTo: trailingAnchor, constant: -8),
            bottom.heightAnchor.constraint(equalToConstant: 24),
        ])
    }

    package required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    /// The page's mode shown; `webView` says which private calls answer.
    package func show(_ mode: BrowserDeviceMode?, webView: WKWebView?) {
        self.mode = mode
        guard let mode else { return }
        let presetIndex = presetButton.itemArray.firstIndex { $0.representedObject as? String == mode.presetID }
        presetButton.selectItem(at: presetIndex ?? presetButton.numberOfItems - 1)
        if widthField.currentEditor() == nil { widthField.stringValue = "\(mode.viewport.width)" }
        if heightField.currentEditor() == nil { heightField.stringValue = "\(mode.viewport.height)" }
        rotateButton.toolTip = mode.landscape ? "Rotate to Portrait" : "Rotate to Landscape"
        let canRatio = webView.map(BrowserDeviceEmulation.canSetPixelRatio) ?? true
        let canScale = webView.map(BrowserDeviceEmulation.canScale) ?? true
        ratioControl.isEnabled = canRatio
        ratioControl.selectedSegment = BrowserDevicePresets.pixelRatios.firstIndex(of: mode.pixelRatio) ?? 0
        userAgentBox.state = mode.deviceUserAgent ? .on : .off
        schemeButton.selectItem(at: BrowserColorScheme.allCases.firstIndex(of: mode.colorScheme) ?? 0)
        printBox.state = mode.printMedia ? .on : .off
        var notes: [String] = []
        if !canRatio { notes.append("Pixel ratio: this WebKit has no override; the page reads the screen's.") }
        if !canScale { notes.append("Not scaled: this WebKit can't; a device larger than the column is cut off.") }
        noteLabel.stringValue = notes.joined(separator: " ")
        noteLabel.toolTip = noteLabel.stringValue.isEmpty ? nil : noteLabel.stringValue
        ratioControl.toolTip = canRatio ? "Pixel ratio: what the page reads as devicePixelRatio" : notes.first
    }

    /// The scale the column draws the device at.
    package func showScale(_ scale: CGFloat) {
        scaleLabel.stringValue = BrowserDeviceFit.scaleText(scale) ?? "100%"
    }

    private func change(_ edit: (inout BrowserDeviceMode) -> Void) {
        guard var mode else { return }
        edit(&mode)
        self.mode = mode
        onChange?(mode)
    }

    /// A device chosen, by its id: the menu's, and a scenario's.
    package func choose(_ id: String) {
        if let preset = BrowserDevicePresets.preset(id) {
            change { $0.choose(preset) }
        } else {
            change { $0.presetID = BrowserDevicePresets.customID }
        }
    }

    @objc private func presetChosen() {
        guard let id = presetButton.selectedItem?.representedObject as? String else { return }
        choose(id)
    }

    @objc private func sizeTyped() {
        guard let mode else { return }
        let width = BrowserDeviceMode.size(widthField.stringValue)
        let height = BrowserDeviceMode.size(heightField.stringValue)
        guard let width, let height else {
            NSSound.beep()
            widthField.stringValue = "\(mode.viewport.width)"
            heightField.stringValue = "\(mode.viewport.height)"
            return
        }
        change { $0.setCustom(width: width, height: height) }
    }

    package func controlTextDidEndEditing(_ notification: Notification) { sizeTyped() }

    @objc package func rotatePressed() { change { $0.rotate() } }

    @objc private func ratioChosen() {
        let index = ratioControl.selectedSegment
        guard BrowserDevicePresets.pixelRatios.indices.contains(index) else { return }
        change { $0.pixelRatio = BrowserDevicePresets.pixelRatios[index] }
    }

    @objc private func switched() {
        let scheme = (schemeButton.selectedItem?.representedObject as? String).flatMap(BrowserColorScheme.init(rawValue:)) ?? .auto
        let agent = userAgentBox.state == .on
        let print = printBox.state == .on
        change {
            $0.deviceUserAgent = agent
            $0.colorScheme = scheme
            $0.printMedia = print
        }
    }

    @objc private func closePressed() { onClose?() }

    @objc package func capturePressed() { onCapture?() }
}
