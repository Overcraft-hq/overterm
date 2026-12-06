import AppKit
import Combine
import UniformTypeIdentifiers
import WebKit

/// A download's file name and place, and the marks it carries (browser
/// plan, Stage 2). Pure.
package enum BrowserDownloadNaming {
    package static let nameLimit = 200

    /// The name a server suggested, made safe to write: its last path part
    /// only, no control characters, no leading dot (a hidden file) or
    /// space, at most `nameLimit` characters with its extension kept; the
    /// address's last part, else "download", when nothing is left.
    package static func safeName(_ suggested: String, fallback url: URL? = nil) -> String {
        func clean(_ raw: String) -> String {
            let last = raw.split(whereSeparator: { $0 == "/" || $0 == "\\" || $0 == ":" }).last.map(String.init) ?? ""
            var name = String(last.unicodeScalars.filter { !CharacterSet.controlCharacters.contains($0) && $0 != "\u{202E}" })
            while let first = name.first, first == "." || first == " " || first == "-" { name.removeFirst() }
            name = name.trimmingCharacters(in: .whitespaces)
            guard name.count > nameLimit else { return name }
            let ext = (name as NSString).pathExtension
            let keep = ext.isEmpty || ext.count > 16 ? "" : "." + ext
            return String(name.prefix(nameLimit - keep.count)) + keep
        }
        let name = clean(suggested)
        if !name.isEmpty { return name }
        if let url, let fromURL = Optional(clean(url.lastPathComponent)), !fromURL.isEmpty, fromURL != "/" { return fromURL }
        return "download"
    }

    /// `name` in `folder`, or Finder's way past a file already there:
    /// "report 2.pdf", "report 3.pdf"…
    package static func unique(_ name: String, in folder: URL, exists: (URL) -> Bool) -> URL {
        let first = folder.appendingPathComponent(name)
        guard exists(first) else { return first }
        let ext = (name as NSString).pathExtension
        let base = ext.isEmpty ? name : String(name.dropLast(ext.count + 1))
        for n in 2..<10_000 {
            let candidate = folder.appendingPathComponent(ext.isEmpty ? "\(base) \(n)" : "\(base) \(n).\(ext)")
            if !exists(candidate) { return candidate }
        }
        return folder.appendingPathComponent("\(base) \(UUID().uuidString.prefix(8))" + (ext.isEmpty ? "" : ".\(ext)"))
    }

    /// A response the server says is a file to keep: `Content-Disposition: attachment`.
    package static func isAttachment(_ headers: [AnyHashable: Any]) -> Bool {
        for (key, value) in headers {
            guard (key as? String)?.lowercased() == "content-disposition", let value = value as? String else { continue }
            return value.trimmingCharacters(in: .whitespaces).lowercased().hasPrefix("attachment")
        }
        return false
    }

    /// The quarantine a web download is marked with, as Safari marks one:
    /// Gatekeeper asks before anything in it runs.
    package static func quarantine(source: URL?, page: URL?, agentName: String = "Overterm") -> [String: Any] {
        var properties: [String: Any] = [
            kLSQuarantineAgentNameKey as String: agentName,
            kLSQuarantineAgentBundleIdentifierKey as String: AppEnvironment.bundleIdentifier,
            kLSQuarantineTypeKey as String: kLSQuarantineTypeWebDownload as String,
            kLSQuarantineTimeStampKey as String: Date(),
        ]
        // A data: or blob: address can be the whole file: never kept in the mark.
        if let source, ["http", "https"].contains(source.scheme?.lowercased() ?? "") { properties[kLSQuarantineDataURLKey as String] = source }
        if let page, ["http", "https"].contains(page.scheme?.lowercased() ?? "") { properties[kLSQuarantineOriginURLKey as String] = page }
        return properties
    }
}

/// The browser's downloads this run (browser plan, Stage 2): `WKDownload`'s
/// delegate. A file goes to the Downloads folder (`AppEnvironment.
/// downloadsDirectory`; Settings ▸ Browser can ask where each time), under a
/// name made safe and unique, is marked quarantined as Safari marks one,
/// and is never opened. One an agent's step started is asked first, on the
/// page's own sheet. Progress shows in the browser's bar and on the file in
/// Finder; Show in Finder reveals it. Memory only: no list kept on disk.
@MainActor
package final class BrowserDownloads: NSObject, ObservableObject, WKDownloadDelegate {
    package static let shared = BrowserDownloads()

    package enum State: Equatable, Sendable {
        case starting, going, done, failed(String), cancelled
    }

    package struct Item: Identifiable, Equatable, Sendable {
        package let id: Int
        package var name: String
        package var destination: URL?
        package var source: URL?
        package var fraction: Double = 0
        package var state: State = .starting
        package var fromAgent: Bool
    }

    @Published package private(set) var items: [Item] = []
    /// Kept to show: the newest few.
    package static let kept = 5

    private struct Running {
        let id: Int
        let download: WKDownload
        weak var page: BrowserSession?
        var watcher: KeyValueWatcher?
        var finder: Progress?
        let pageURL: URL?
    }

    private var running: [ObjectIdentifier: Running] = [:]
    private var nextID = 0

    package func begin(_ download: WKDownload, page: BrowserSession, fromAgent: Bool) {
        nextID += 1
        let id = nextID
        let source = download.originalRequest?.url
        items.append(Item(id: id, name: BrowserDownloadNaming.safeName("", fallback: source), source: source, fromAgent: fromAgent))
        if items.count > Self.kept { items.removeFirst(items.count - Self.kept) }
        download.delegate = self
        let key = ObjectIdentifier(download)
        let watcher = KeyValueWatcher(download.progress, ["fractionCompleted"]) { [weak self, weak download] in
            MainActor.assumeIsolated {
                guard let self, let download else { return }
                self.progressed(download)
            }
        }
        running[key] = Running(id: id, download: download, page: page, watcher: watcher, finder: nil, pageURL: page.url)
        page.log("info", "Download started: \(source.map(AgentHosts.shown) ?? "a file")")
    }

    private func progressed(_ download: WKDownload) {
        guard let entry = running[ObjectIdentifier(download)] else { return }
        let fraction = download.progress.fractionCompleted
        entry.finder?.completedUnitCount = Int64(fraction * 1000)
        update(entry.id) { if $0.state == .going || $0.state == .starting { $0.fraction = fraction } }
    }

    private func update(_ id: Int, _ change: (inout Item) -> Void) {
        guard let index = items.firstIndex(where: { $0.id == id }) else { return }
        change(&items[index])
    }

    package func item(_ id: Int) -> Item? { items.first { $0.id == id } }

    // MARK: WKDownloadDelegate

    package func download(
        _ download: WKDownload, decideDestinationUsing response: URLResponse, suggestedFilename: String,
        completionHandler: @escaping @MainActor @Sendable (URL?) -> Void
    ) {
        guard let entry = running[ObjectIdentifier(download)] else { return completionHandler(nil) }
        let name = BrowserDownloadNaming.safeName(suggestedFilename, fallback: response.url ?? download.originalRequest?.url)
        update(entry.id) { $0.name = name }
        let place: @MainActor () -> Void = { [weak self] in
            guard let self else { return completionHandler(nil) }
            if Settings.shared.browserDownloadsAsk, let window = entry.page?.webView.window, !BrowserParking.shared.holds(entry.page!.webView) {
                let panel = NSSavePanel()
                panel.nameFieldStringValue = name
                panel.directoryURL = AppEnvironment.downloadsDirectory
                panel.beginSheetModal(for: window) { response in
                    MainActor.assumeIsolated {
                        guard response == .OK, let url = panel.url else {
                            self.update(entry.id) { $0.state = .cancelled }
                            return completionHandler(nil)
                        }
                        try? FileManager.default.removeItem(at: url)
                        self.start(entry, at: url, completionHandler)
                    }
                }
                return
            }
            let folder = AppEnvironment.downloadsDirectory
            try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            let url = BrowserDownloadNaming.unique(name, in: folder) { FileManager.default.fileExists(atPath: $0.path) }
            self.start(entry, at: url, completionHandler)
        }
        // An agent's step started it: the person says whether it goes on.
        guard item(entry.id)?.fromAgent == true, let page = entry.page else { return place() }
        let host = (response.url ?? page.url).flatMap { AgentHosts.host(of: $0) } ?? ""
        page.ask(BrowserPageDialog(kind: .agentDownload(name: name), host: host)) {
            [weak self] answer in
            guard answer.accepted else {
                self?.update(entry.id) { $0.state = .cancelled }
                return completionHandler(nil)
            }
            place()
        }
    }

    private func start(_ entry: Running, at url: URL, _ completionHandler: @MainActor @Sendable (URL?) -> Void) {
        update(entry.id) {
            $0.destination = url
            $0.name = url.lastPathComponent
            $0.state = .going
        }
        // The file's own progress in Finder, as Safari's shows.
        let finder = Progress(totalUnitCount: 1000)
        finder.kind = .file
        finder.fileOperationKind = .downloading
        finder.fileURL = url
        finder.cancellationHandler = { [weak download = entry.download] in
            DispatchQueue.main.async { download?.cancel(nil) }
        }
        if !AppEnvironment.isIsolated { finder.publish() }
        running[ObjectIdentifier(entry.download)]?.finder = finder
        completionHandler(url)
    }

    package func downloadDidFinish(_ download: WKDownload) {
        guard let entry = running.removeValue(forKey: ObjectIdentifier(download)) else { return }
        entry.finder?.completedUnitCount = 1000
        entry.finder?.unpublish()
        let item = self.item(entry.id)
        if var url = item?.destination {
            var values = URLResourceValues()
            values.quarantineProperties = BrowserDownloadNaming.quarantine(source: item?.source, page: entry.pageURL)
            try? url.setResourceValues(values)
            if !AppEnvironment.isIsolated {
                // The Dock's Downloads stack bounces, as for Safari's.
                DistributedNotificationCenter.default().post(name: Notification.Name("com.apple.DownloadFileFinished"), object: url.path)
            }
        }
        update(entry.id) {
            $0.state = .done
            $0.fraction = 1
        }
        entry.page?.log("info", "Downloaded \(item?.name ?? "a file") to \(item?.destination?.deletingLastPathComponent().lastPathComponent ?? "Downloads")")
    }

    package func download(_ download: WKDownload, didFailWithError error: Error, resumeData: Data?) {
        guard let entry = running.removeValue(forKey: ObjectIdentifier(download)) else { return }
        entry.finder?.unpublish()
        let cancelled = (error as NSError).code == NSURLErrorCancelled
        update(entry.id) {
            if $0.state != .cancelled { $0.state = cancelled ? .cancelled : .failed(error.localizedDescription) }
        }
        if !cancelled { entry.page?.log("error", "Download failed: \(error.localizedDescription)") }
    }

    // MARK: Verbs

    package func cancel(_ id: Int) {
        guard let entry = running.values.first(where: { $0.id == id }) else { return }
        update(id) { $0.state = .cancelled }
        entry.download.cancel(nil)
    }

    package func reveal(_ id: Int) {
        guard let url = item(id)?.destination, FileManager.default.fileExists(atPath: url.path) else { return }
        NSWorkspace.shared.activateFileViewerSelecting([url])
    }

    package func dismiss(_ id: Int) {
        if running.values.contains(where: { $0.id == id }) { cancel(id) }
        // Closed: it and every one already over leave the bar.
        let going = Set(running.values.map(\.id))
        items.removeAll { $0.id == id || !going.contains($0.id) }
    }
}

/// The browser's download bar: the newest download under the page — its
/// name, progress or end, Show in Finder, and Cancel or close. Hidden when
/// there is none.
@MainActor
package final class BrowserDownloadBar: NSView {
    private let icon = NSImageView()
    private let name = NSTextField(labelWithString: "")
    private let status = NSTextField(labelWithString: "")
    private let bar = NSProgressIndicator()
    private let reveal = NSButton(title: "Show in Finder", target: nil, action: nil)
    private let close = NSButton()
    private var observer: AnyCancellable?
    package private(set) var shown: BrowserDownloads.Item?
    private var height: NSLayoutConstraint!

    package init(theme: EditorTheme, chrome: ChromeTheme) {
        super.init(frame: .zero)
        wantsLayer = true
        layer?.backgroundColor = chrome.stripNS.cgColor
        identifier = NSUserInterfaceItemIdentifier("browserDownloads")
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityLabel("Downloads")
        icon.image = NSImage(systemSymbolName: "arrow.down.circle", accessibilityDescription: nil)
        icon.contentTintColor = theme.text.withAlphaComponent(0.7)
        name.font = .systemFont(ofSize: 12, weight: .medium)
        name.textColor = theme.text
        name.lineBreakMode = .byTruncatingMiddle
        status.font = .systemFont(ofSize: 11)
        status.textColor = theme.text.withAlphaComponent(0.6)
        bar.style = .bar
        bar.isIndeterminate = false
        bar.controlSize = .small
        bar.minValue = 0
        bar.maxValue = 1
        reveal.controlSize = .small
        reveal.bezelStyle = .rounded
        reveal.target = self
        reveal.action = #selector(showInFinder)
        reveal.identifier = NSUserInterfaceItemIdentifier("browserDownloadReveal")
        EditorHeaderView.style(close, "xmark", tip: "Cancel or close", color: theme.text, target: self, action: #selector(closeItem), size: 11)
        close.identifier = NSUserInterfaceItemIdentifier("browserDownloadClose")
        for view in [icon, name, status, bar, reveal, close] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
        }
        name.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        height = heightAnchor.constraint(equalToConstant: 0)
        NSLayoutConstraint.activate([
            height,
            icon.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 10),
            icon.centerYAnchor.constraint(equalTo: centerYAnchor),
            name.leadingAnchor.constraint(equalTo: icon.trailingAnchor, constant: 6),
            name.centerYAnchor.constraint(equalTo: centerYAnchor),
            status.leadingAnchor.constraint(equalTo: name.trailingAnchor, constant: 8),
            status.centerYAnchor.constraint(equalTo: centerYAnchor),
            bar.leadingAnchor.constraint(equalTo: status.trailingAnchor, constant: 8),
            bar.centerYAnchor.constraint(equalTo: centerYAnchor),
            bar.widthAnchor.constraint(equalToConstant: 90),
            reveal.leadingAnchor.constraint(greaterThanOrEqualTo: bar.trailingAnchor, constant: 8),
            reveal.centerYAnchor.constraint(equalTo: centerYAnchor),
            close.leadingAnchor.constraint(equalTo: reveal.trailingAnchor, constant: 4),
            close.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -8),
            close.centerYAnchor.constraint(equalTo: centerYAnchor),
            close.widthAnchor.constraint(equalToConstant: 22),
        ])
        clipsToBounds = true
        isHidden = true
        observer = BrowserDownloads.shared.$items.receive(on: DispatchQueue.main).sink { [weak self] items in self?.show(items.last) }
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not supported") }

    private func show(_ item: BrowserDownloads.Item?) {
        shown = item
        isHidden = item == nil
        height.constant = item == nil ? 0 : 32
        guard let item else { return }
        name.stringValue = item.name
        bar.doubleValue = item.fraction
        bar.isHidden = item.state != .going && item.state != .starting
        reveal.isEnabled = item.state == .done
        status.stringValue =
            switch item.state {
            case .starting: item.fromAgent ? "Waiting for you" : "Starting"
            case .going: "\(Int(item.fraction * 100))%"
            case .done: "Downloaded"
            case .failed(let why): "Failed: \(why)"
            case .cancelled: "Cancelled"
            }
        setAccessibilityValue("\(item.name) — \(status.stringValue)")
    }

    @objc private func showInFinder() {
        guard let shown else { return }
        BrowserDownloads.shared.reveal(shown.id)
    }

    @objc private func closeItem() {
        guard let shown else { return }
        BrowserDownloads.shared.dismiss(shown.id)
    }
}
