#if E2E
import AppKit
import GhosttyKit

/// BROW-G4: the camera buttons of the browser's and the simulator's
/// toolbars. The picture goes to the clipboard (an isolated run's own) and
/// stays as a file in this run's screenshots folder, shown small in the
/// pane's corner to be dragged out.
extension E2ERunner {
    func browserCameraChecks() async {
        guard let browser = app.browser else { return check("the window has a browser", false) }
        check("the browser's toolbar has a camera", browser.cameraButton.identifier?.rawValue == "browserScreenshot")
        check("…lit while a page shows", browser.cameraButton.isEnabled)
        browser.takeScreenshot()
        await shotChecks("browser", taken: { browser.lastScreenshot }, pane: browser.view)
    }

    func simulatorCameraChecks(_ simulator: SimulatorViewController) async {
        check(
            "the simulator's camera is lit while its screen shows",
            await eventually(3) { simulator.cameraButton.isEnabled }, "\(simulator.mirrorStatus)")
        simulator.takeScreenshot()
        await shotChecks("simulator", taken: { simulator.lastScreenshot }, pane: simulator.view, wait: 25)
    }

    private func shotChecks(_ name: String, taken: @escaping () -> URL?, pane: NSView, wait: Double = 5) async {
        let arrived = await eventually(wait) { taken() != nil }
        guard arrived, let file = taken() else { return check("the \(name)'s camera takes a picture", false) }
        let data = (try? Data(contentsOf: file)) ?? Data()
        check(
            "the \(name)'s picture is a PNG file in this run's screenshots folder",
            file.path.hasPrefix(AppEnvironment.screenshotsDirectory.path) && data.starts(with: [0x89, 0x50, 0x4E, 0x47]) && data.count > 1000,
            file.path)
        let clipboard = GhosttyRuntime.pasteboard(GHOSTTY_CLIPBOARD_STANDARD)
        check(
            "…on the run's clipboard, as the image and as the file",
            clipboard?.data(forType: .png) == data && clipboard?.string(forType: .fileURL) == file.absoluteString)
        let thumbnail = Self.find(ScreenshotThumbnailView.self, in: pane) { _ in true }
        check("…and shown small in the pane's corner, to drag out", thumbnail?.file == file)
        thumbnail?.removeFromSuperview()
    }
}
#endif
