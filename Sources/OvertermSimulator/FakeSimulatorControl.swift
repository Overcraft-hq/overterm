#if E2E
import AppKit

/// The tests' and the scenario's simulators (BROW-N1): devices invented,
/// `simctl`'s lines recorded and never run, a rendered picture for a
/// screenshot — no device is booted, read or touched.
@MainActor
package final class FakeSimulatorControl: SimulatorAgentControl {
    package var listed: [SimulatorDevice]
    /// Every line a real `simctl` would have been handed.
    package private(set) var ran: [[String]] = []
    /// What `simctl` would have refused with, nil for done.
    package var refusal: String?
    package var picture: Data?

    package init(devices: [SimulatorDevice]) {
        listed = devices
        picture = Self.renderedPNG()
    }

    package func devices() async -> [SimulatorDevice] { listed }

    package func screenshotPNG(_ udid: String) async -> Data? {
        ran.append(["simctl", "io", udid, "screenshot", "--type", "png"])
        return picture
    }

    package func perform(_ verb: SimulatorControl.Verb, on udid: String) async -> String? {
        ran.append(verb.arguments(udid))
        return refusal
    }

    package func setAppearance(_ udid: String, dark: Bool) async -> String? {
        ran.append(SimulatorControl.appearanceArguments(udid, dark: dark))
        return refusal
    }

    /// A phone-shaped PNG, 60×130 px.
    package static func renderedPNG() -> Data? {
        guard
            let bitmap = NSBitmapImageRep(
                bitmapDataPlanes: nil, pixelsWide: 60, pixelsHigh: 130, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)
        else { return nil }
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
        NSColor.systemTeal.setFill()
        NSRect(x: 0, y: 0, width: 60, height: 130).fill()
        NSGraphicsContext.restoreGraphicsState()
        return bitmap.representation(using: .png, properties: [:])
    }
}

/// A simulator pane that takes input, or doesn't: what it was sent.
@MainActor
package final class FakeSimulatorScreen: SimulatorAgentScreen {
    package var shownDevice: SimulatorDevice?
    package var takesInput: Bool
    package private(set) var taps: [CGPoint] = []
    package private(set) var typed: [SimulatorAgentInput.Stroke] = []

    package init(shownDevice: SimulatorDevice?, takesInput: Bool) {
        self.shownDevice = shownDevice
        self.takesInput = takesInput
    }

    package func agentTap(at point: CGPoint) -> Bool {
        guard takesInput else { return false }
        taps.append(point)
        return true
    }

    package func agentType(_ strokes: [SimulatorAgentInput.Stroke]) async -> Bool {
        guard takesInput else { return false }
        typed += strokes
        return true
    }
}
#endif
