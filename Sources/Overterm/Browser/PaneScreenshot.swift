import AppKit
import GhosttyKit

/// A screenshot taken with a pane's camera button — the browser's page as
/// it shows, the simulator's screen: the PNG goes to the clipboard and
/// stays as a file the user can drag out, in this run's own folder
/// (`AppEnvironment.screenshotsDirectory`), removed when the app quits.
///
/// Both are masked by default (⌥-click for the picture as it shows), their
/// thumbnails saying how many regions: the browser's by the page's own
/// places (`ScreenshotMask`), the simulator's by what OCR reads in its
/// pixels (`ScreenshotOCR`).
package enum PaneScreenshot {
    /// "Browser 2026-12-06 at 14.03.22.png" — macOS's own screenshots'
    /// shape, with the pane's name in front. Pure.
    package static func fileName(_ source: String, at date: Date, timeZone: TimeZone = .current) -> String {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = timeZone
        formatter.dateFormat = "yyyy-MM-dd 'at' HH.mm.ss"
        let name = source.components(separatedBy: CharacterSet(charactersIn: "/:\\\n\r\t")).joined(separator: " ")
            .trimmingCharacters(in: .whitespaces)
        return "\(name.isEmpty ? "Screenshot" : name) \(formatter.string(from: date)).png"
    }

    /// Writes `png` into `folder` under `fileName`, numbered when two land
    /// in the same second.
    package static func save(
        _ png: Data, source: String, at date: Date = Date(), in folder: URL = AppEnvironment.screenshotsDirectory
    ) throws -> URL {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let base = fileName(source, at: date)
        var file = folder.appendingPathComponent(base)
        var number = 2
        while FileManager.default.fileExists(atPath: file.path), number < 1000 {
            file = folder.appendingPathComponent(base.replacingOccurrences(of: ".png", with: " \(number).png"))
            number += 1
        }
        try png.write(to: file, options: .atomic)
        return file
    }

    /// The picture on the clipboard: as an image, for pasting into a chat
    /// or a document, and as the file, for pasting into Finder.
    package static func copy(_ png: Data, file: URL, to pasteboard: NSPasteboard = .general) {
        pasteboard.clearContents()
        let item = NSPasteboardItem()
        item.setData(png, forType: .png)
        item.setString(file.absoluteString, forType: .fileURL)
        pasteboard.writeObjects([item])
    }

    /// Saves, copies and shows the thumbnail in `pane`'s corner: what both
    /// camera buttons do with the picture they took.
    @MainActor
    @discardableResult
    package static func keep(_ png: Data, source: String, showingIn pane: NSView?, caption: String? = nil) -> URL? {
        guard let file = try? save(png, source: source) else { return nil }
        // An isolated run's clipboard is its own (`GhosttyRuntime.pasteboard`).
        copy(png, file: file, to: GhosttyRuntime.pasteboard(GHOSTTY_CLIPBOARD_STANDARD) ?? .general)
        if let pane, let image = NSImage(data: png) { ScreenshotThumbnailView.show(image, file: file, in: pane, caption: caption) }
        return file
    }

    /// This run's screenshots, at quit.
    package static func removeAll() {
        try? FileManager.default.removeItem(at: AppEnvironment.screenshotsDirectory)
    }
}

/// The picture just taken, small in the pane's bottom corner for a few
/// seconds: drag it out to Finder, a chat or an editor (the file is
/// dragged), click it to open it in its app.
@MainActor
package final class ScreenshotThumbnailView: NSView, NSDraggingSource {
    package let file: URL
    private let image: NSImage
    private var dismissal: DispatchWorkItem?
    package static let lifetime: TimeInterval = 8

    /// Shows one in `pane`, in place of the one already there.
    @discardableResult
    package static func show(_ image: NSImage, file: URL, in pane: NSView, caption: String? = nil) -> ScreenshotThumbnailView {
        pane.subviews.compactMap { $0 as? ScreenshotThumbnailView }.forEach { $0.removeFromSuperview() }
        let size = image.size
        let longest: CGFloat = 120
        let scale = size.width > 0 && size.height > 0 ? min(longest / size.width, longest / size.height) : 1
        // A captioned one is never narrower than its caption can wrap in
        // (a phone's portrait screen): the picture letterboxed.
        let width = max(caption == nil ? 40 : longest, (size.width * scale).rounded())
        let thumbnail = ScreenshotThumbnailView(image: image, file: file, caption: caption, width: width)
        thumbnail.translatesAutoresizingMaskIntoConstraints = false
        pane.addSubview(thumbnail, positioned: .above, relativeTo: nil)
        NSLayoutConstraint.activate([
            thumbnail.trailingAnchor.constraint(equalTo: pane.trailingAnchor, constant: -12),
            thumbnail.bottomAnchor.constraint(equalTo: pane.bottomAnchor, constant: -12),
            thumbnail.widthAnchor.constraint(equalToConstant: width),
            thumbnail.heightAnchor.constraint(equalToConstant: max(40, (size.height * scale).rounded())),
        ])
        thumbnail.scheduleDismissal()
        return thumbnail
    }

    /// What it says over its foot: how many regions were hidden, or "Not masked".
    package let caption: String?

    private init(image: NSImage, file: URL, caption: String?, width: CGFloat) {
        self.image = image
        self.file = file
        self.caption = caption
        super.init(frame: .zero)
        wantsLayer = true
        layer?.contents = image
        layer?.contentsGravity = .resizeAspect
        layer?.backgroundColor = NSColor.black.cgColor
        layer?.cornerRadius = 6
        layer?.masksToBounds = true
        layer?.borderWidth = 1
        layer?.borderColor = NSColor.white.withAlphaComponent(0.6).cgColor
        identifier = NSUserInterfaceItemIdentifier("paneScreenshotThumbnail")
        toolTip = "Drag the screenshot out, or click to open it — it is on the clipboard too"
        setAccessibilityElement(true)
        setAccessibilityRole(.image)
        setAccessibilityLabel("Screenshot \(file.lastPathComponent)" + (caption.map { ", \($0)" } ?? ""))
        if let caption {
            let label = NSTextField(wrappingLabelWithString: caption)
            label.font = .systemFont(ofSize: 10, weight: .medium)
            label.textColor = .white
            label.alignment = .center
            label.maximumNumberOfLines = 3
            label.preferredMaxLayoutWidth = width
            label.drawsBackground = true
            label.backgroundColor = NSColor.black.withAlphaComponent(0.7)
            label.translatesAutoresizingMaskIntoConstraints = false
            label.setAccessibilityIdentifier("paneScreenshotCaption")
            addSubview(label)
            NSLayoutConstraint.activate([
                label.leadingAnchor.constraint(equalTo: leadingAnchor),
                label.trailingAnchor.constraint(equalTo: trailingAnchor),
                label.bottomAnchor.constraint(equalTo: bottomAnchor),
            ])
        }
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self))
    }

    package required init?(coder: NSCoder) {
        fatalError("init(coder:) is not supported")
    }

    private func scheduleDismissal() {
        dismissal?.cancel()
        let work = DispatchWorkItem { [weak self] in self?.removeFromSuperview() }
        dismissal = work
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.lifetime, execute: work)
    }

    // Kept while the pointer is on it: it is about to be dragged.
    package override func mouseEntered(with event: NSEvent) { dismissal?.cancel() }
    package override func mouseExited(with event: NSEvent) { scheduleDismissal() }

    package override func mouseDown(with event: NSEvent) {}

    package override func mouseDragged(with event: NSEvent) {
        dismissal?.cancel()
        let item = NSDraggingItem(pasteboardWriter: file as NSURL)
        item.setDraggingFrame(bounds, contents: image)
        beginDraggingSession(with: [item], event: event, source: self)
    }

    package override func mouseUp(with event: NSEvent) {
        guard event.clickCount >= 1, bounds.contains(convert(event.locationInWindow, from: nil)) else { return }
        NSWorkspace.shared.open(file)
    }

    package func draggingSession(_ session: NSDraggingSession, sourceOperationMaskFor context: NSDraggingContext) -> NSDragOperation {
        // A copy: the file stays here until quit, whoever takes it.
        .copy
    }

    package func draggingSession(_ session: NSDraggingSession, endedAt screenPoint: NSPoint, operation: NSDragOperation) {
        if operation != [] { removeFromSuperview() } else { scheduleDismissal() }
    }
}
