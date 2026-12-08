import AppKit
import WebKit

/// Capture All Sizes (BROW-N4): the page showing, pictured at a phone's, a
/// tablet's, a laptop's and a desktop's size — Device Mode's own presets —
/// each light and dark, as PNGs for an agent.
///
/// Drawn off screen, never on the page a person looks at: a second web
/// view, in a borderless window of its own off every screen (as
/// `BrowserParking`'s, so it draws), on the page's website data store — so
/// signed in as the page is — with the page's user agent and Disable
/// JavaScript, loads the page's address again. It shares nothing else with
/// the page: none of its scripts or message handlers (the page's console
/// and network log never hear of it), no UI delegate (its dialogs answered
/// as WebKit answers them without one), media only on a gesture. Resizing
/// the person's page and putting it back would have laid it out again
/// under them — its scroll place, a playing video, an open menu — and its
/// scripts would have seen the sizes go by. What is lost: what was typed
/// into the page and never saved, a page reached by a form's POST (its
/// address loads as a GET). The brief says so.
///
/// Bounded: the load waits `loadLimit` seconds, each size `settleLimit`;
/// a page that hasn't settled by then is pictured as it shows and said to
/// be, never waited on. Masked as an agent's screenshot is, by
/// `browser.agentScreenshotMasking`: a picture whose secrets can't be
/// placed isn't taken (`BrowserSession.screenshot(of:masking:run:)`).
package enum BrowserSizeCapture {
    /// One picture: a preset at one colour scheme.
    package struct Shot: Equatable, Sendable {
        package let preset: BrowserDevicePreset
        package let scheme: BrowserColorScheme

        package init(preset: BrowserDevicePreset, scheme: BrowserColorScheme) {
            self.preset = preset
            self.scheme = scheme
        }
    }

    /// The sizes, smallest first: Device Mode's iPhone, iPad, Laptop, Desktop.
    package static let presetIDs = ["iPhone", "iPad", "laptop", "desktop"]
    package static let schemes: [BrowserColorScheme] = [.light, .dark]

    package static var presets: [BrowserDevicePreset] { presetIDs.compactMap(BrowserDevicePresets.preset) }

    /// Every picture, a size's light then its dark.
    package static var shots: [Shot] { presets.flatMap { preset in schemes.map { Shot(preset: preset, scheme: $0) } } }

    /// How long the page's load is waited for; a scenario shortens it.
    @MainActor package static var loadLimit: TimeInterval = 15
    /// How long each size is waited for to lay out and paint.
    @MainActor package static var settleLimit: TimeInterval = 5

    /// "1-iPhone-393x852-light.png": in the order taken, so a folder's
    /// listing is the brief's. Pure.
    package static func fileName(_ shot: Shot, index: Int) -> String {
        "\(index + 1)-\(shot.preset.id)-\(shot.preset.width)x\(shot.preset.height)-\(shot.scheme.rawValue).png"
    }

    /// "Sizes 2026-12-08 at 14.03.22": a capture's own folder in this
    /// run's screenshots folder (`AppEnvironment.screenshotsDirectory`,
    /// removed when the app quits). Pure.
    package static func folderName(at date: Date, timeZone: TimeZone = .current) -> String {
        String(PaneScreenshot.fileName("Sizes", at: date, timeZone: timeZone).dropLast(4))
    }

    /// Whether an address can be loaded again off screen: the web's and a
    /// file's; never `about:`, `data:` or `blob:`. Pure.
    package nonisolated static func canCapture(_ url: URL?) -> Bool {
        guard let scheme = url?.scheme?.lowercased() else { return false }
        return ["http", "https", "file"].contains(scheme)
    }

    /// What one picture came to.
    package struct Outcome: Equatable, Sendable {
        package let shot: Shot
        /// The PNG, `width` × `height` pixels; nil when it wasn't taken.
        package var file: URL?
        /// Laid out and painted within `settleLimit` (and the load done).
        package var settled: Bool
        /// The viewport the page read, when it differs from the size asked.
        package var laidOut: [Int]?
        /// Regions boxed out; nil unmasked.
        package var hidden: Int?
        /// Why it wasn't taken.
        package var problem: String?

        package init(shot: Shot, file: URL? = nil, settled: Bool, laidOut: [Int]? = nil, hidden: Int? = nil, problem: String? = nil) {
            self.shot = shot
            self.file = file
            self.settled = settled
            self.laidOut = laidOut
            self.hidden = hidden
            self.problem = problem
        }
    }

    package struct Report: Sendable {
        package let folder: URL
        package var outcomes: [Outcome]
        /// The load finished within `loadLimit`.
        package var loaded: Bool
        /// Why nothing was taken: the load failed.
        package var problem: String?
        /// The limits it ran under, in seconds: what the brief says.
        package var loadLimit: TimeInterval = 15
        package var settleLimit: TimeInterval = 5

        package init(folder: URL, outcomes: [Outcome] = [], loaded: Bool, problem: String? = nil) {
            self.folder = folder
            self.outcomes = outcomes
            self.loaded = loaded
            self.problem = problem
        }

        package var files: [URL] { outcomes.compactMap(\.file) }
    }

    /// A PNG drawn again at exactly `width` × `height` pixels: one image
    /// pixel per CSS pixel, whatever the window's backing scale.
    package static func resized(_ png: Data, width: Int, height: Int) -> Data? {
        guard width > 0, height > 0, let source = CGImageSourceCreateWithData(png as CFData, nil),
            let image = CGImageSourceCreateImageAtIndex(source, 0, nil)
        else { return nil }
        if image.width == width, image.height == height { return png }
        guard
            let context = CGContext(
                data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
                space: CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB(),
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { return nil }
        context.interpolationQuality = .high
        context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
        return context.makeImage().flatMap(ScreenshotMask.png)
    }

    /// One capture at a time, app-wide.
    @MainActor package private(set) static var isRunning = false

    /// Draws `url` at every shot into `folder`: off screen, see above.
    @MainActor
    package static func capture(
        url: URL, store: WKWebsiteDataStore, userAgent: String?, javaScriptDisabled: Bool, masking values: [String]?,
        shots: [Shot] = shots, into folder: URL
    ) async -> Report {
        var report = Report(folder: folder, outcomes: [], loaded: false)
        report.loadLimit = loadLimit
        report.settleLimit = settleLimit
        guard canCapture(url), let first = shots.first else {
            report.problem = "\(url.scheme ?? "This") addresses can't be loaded again to be pictured."
            return report
        }
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        } catch {
            report.problem = "The pictures' folder couldn't be made: \(error.localizedDescription)"
            return report
        }
        isRunning = true
        let stage = CaptureStage(width: first.preset.width, height: first.preset.height, store: store, userAgent: userAgent, javaScriptDisabled: javaScriptDisabled)
        defer {
            stage.close()
            isRunning = false
        }
        stage.web.appearance = first.scheme.appearance
        switch await within(loadLimit, { await stage.load(url) }) {
        case .some(.some(let error)):
            report.problem = "The page didn't load off screen: \(error)"
            return report
        case .some(.none): report.loaded = true
        case .none: report.loaded = false
        }
        for (index, shot) in shots.enumerated() {
            let size = (width: shot.preset.width, height: shot.preset.height)
            stage.resize(width: size.width, height: size.height)
            stage.web.appearance = shot.scheme.appearance
            var outcome = Outcome(shot: shot, settled: false)
            let viewport = await within(settleLimit) { await stage.settle() } ?? nil
            outcome.settled = report.loaded && viewport != nil
            if let viewport, viewport != [size.width, size.height] { outcome.laidOut = viewport }
            let web = stage.web
            let taken = await within(settleLimit) { () -> Result<PageScreenshot, BrowserError> in
                do {
                    return .success(
                        try await BrowserSession.screenshot(of: web, masking: values) { script, arguments in
                            let value = try await web.callAsyncJavaScript(script, arguments: arguments, in: nil, contentWorld: ScreenshotMask.world)
                            return value as? String ?? value.map { String(describing: $0) }
                        })
                } catch let error as BrowserError {
                    return .failure(error)
                } catch {
                    return .failure(.script(error.localizedDescription))
                }
            }
            switch taken {
            case .none:
                outcome.problem = "the page didn't answer within \(Int(settleLimit)) s"
            case .some(.failure(let error)):
                outcome.problem = error.localizedDescription
            case .some(.success(let picture)):
                let file = folder.appendingPathComponent(fileName(shot, index: index))
                if let png = resized(picture.png, width: size.width, height: size.height), (try? png.write(to: file, options: .atomic)) != nil {
                    outcome.file = file
                    outcome.hidden = picture.masked ? picture.hidden : nil
                } else {
                    outcome.problem = "the picture couldn't be written"
                }
            }
            report.outcomes.append(outcome)
        }
        return report
    }

    /// `work`'s answer, or nil once `seconds` have passed — `work` left to
    /// end on its own (WebKit's calls can't be cancelled).
    @MainActor
    static func within<T: Sendable>(_ seconds: TimeInterval, _ work: @escaping @MainActor () async -> T) async -> T? {
        let once = Once()
        return await withCheckedContinuation { (continuation: CheckedContinuation<T?, Never>) in
            Task { @MainActor in
                let value = await work()
                if once.take() { continuation.resume(returning: value) }
            }
            Task { @MainActor in
                try? await Task.sleep(nanoseconds: UInt64(max(0, seconds) * 1_000_000_000))
                if once.take() { continuation.resume(returning: nil) }
            }
        }
    }

    @MainActor
    private final class Once {
        private var done = false
        func take() -> Bool {
            guard !done else { return false }
            done = true
            return true
        }
    }

    /// Run in a world of its own: fonts loaded, then two frames painted
    /// (a timer in their stead where frames don't come), then the viewport
    /// as the page reads it.
    static let settleScript = """
        const wait = ms => new Promise(r => setTimeout(r, ms));
        const frame = () => Promise.race([new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))), wait(250)]);
        if (document.fonts && document.fonts.ready) await Promise.race([document.fonts.ready, wait(2000)]);
        await frame();
        await wait(120);
        await frame();
        return JSON.stringify([innerWidth, innerHeight]);
        """
    @MainActor static let world = WKContentWorld.world(name: "overterm.sizeCapture")
}

/// The offscreen web view and its window, for one capture.
@MainActor
private final class CaptureStage: NSObject, WKNavigationDelegate {
    let web: WKWebView
    private let window: NSWindow
    private var loading: CheckedContinuation<String?, Never>?

    init(width: Int, height: Int, store: WKWebsiteDataStore, userAgent: String?, javaScriptDisabled: Bool) {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = store
        configuration.mediaTypesRequiringUserActionForPlayback = .all
        configuration.defaultWebpagePreferences.allowsContentJavaScript = !javaScriptDisabled
        let frame = NSRect(x: 0, y: 0, width: width, height: height)
        window = NSWindow(
            contentRect: frame.offsetBy(dx: -30000, dy: -30000), styleMask: [.borderless], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.ignoresMouseEvents = true
        window.hasShadow = false
        window.collectionBehavior = [.transient, .ignoresCycle, .stationary]
        window.contentView = NSView(frame: frame)
        web = WKWebView(frame: frame, configuration: configuration)
        super.init()
        web.customUserAgent = userAgent
        web.navigationDelegate = self
        web.setAccessibilityIdentifier("browserSizeCapture")
        window.contentView?.addSubview(web)
        window.orderFrontRegardless()
        window.orderBack(nil)
    }

    func resize(width: Int, height: Int) {
        let size = NSSize(width: width, height: height)
        window.setContentSize(size)
        window.contentView?.frame = NSRect(origin: .zero, size: size)
        web.frame = NSRect(origin: .zero, size: size)
    }

    /// nil once loaded; else why not.
    func load(_ url: URL) async -> String? {
        await withCheckedContinuation { continuation in
            loading = continuation
            if url.isFileURL {
                web.loadFileURL(url, allowingReadAccessTo: url.deletingLastPathComponent())
            } else {
                web.load(URLRequest(url: url))
            }
        }
    }

    /// The viewport the page reads after it settled; nil when it didn't answer.
    func settle() async -> [Int]? {
        guard
            let text = try? await web.callAsyncJavaScript(BrowserSizeCapture.settleScript, arguments: [:], in: nil, contentWorld: BrowserSizeCapture.world)
                as? String
        else { return nil }
        return (try? JSONDecoder().decode([Double].self, from: Data(text.utf8)))?.map { Int($0.rounded()) }
    }

    func close() {
        web.stopLoading()
        web.navigationDelegate = nil
        finish(nil)
        web.removeFromSuperview()
        window.orderOut(nil)
        window.close()
    }

    private func finish(_ problem: String?) {
        loading?.resume(returning: problem)
        loading = nil
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) { finish(nil) }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) { failed(error) }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) { failed(error) }

    /// A load another one replaced is no failure: the other one is waited for.
    private func failed(_ error: Error) {
        if (error as NSError).code == NSURLErrorCancelled { return }
        finish(error.localizedDescription)
    }

    /// Only what can be shown: never a download.
    func webView(
        _ webView: WKWebView, decidePolicyFor navigationResponse: WKNavigationResponse,
        decisionHandler: @escaping @MainActor @Sendable (WKNavigationResponsePolicy) -> Void
    ) {
        decisionHandler(navigationResponse.canShowMIMEType ? .allow : .cancel)
    }
}
