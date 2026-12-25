import AppKit
import ImageIO
import OvertermModelKit
import PDFKit
import QuickLookThumbnailing
import QuickLookUI
import SwiftUI

/// A file's preview in the editor (EDIT-N4): an image or a PDF, read only
/// as one, an office or iWork document as Quick Look draws it, or a data
/// file's rows. Read off the main thread, bounded, read
/// again only when what it shows changed — the file on disk, or the text
/// it was made from. It never writes; the text, when there is one, stays
/// the buffer's.
@MainActor
package final class EditorFileModel: ObservableObject {
    package enum Phase {
        case reading
        /// `pixels`: the image's own size; drawn smaller when it is huge.
        case image(NSImage, pixels: CGSize, bytes: Int64)
        case pdf(PDFDocument, bytes: Int64)
        /// `readInPart`: only the file's first bytes were read.
        case table(FileTable, readInPart: Bool)
        /// Quick Look draws it; `modification` tells a rewrite from the last.
        case document(URL, modification: Date?)
        /// A 3D file: how it is looked at is kept while the file is written again.
        case model(ModelPreview)
        /// Quick Look has nothing for it: said as any binary file is.
        case unpreviewable
        case failed(String)
    }

    @Published package private(set) var phase = Phase.reading
    package let kind: FileViewKind
    /// The buffer has edits the file doesn't: a 3D file's preview says so.
    @Published package var unsaved = false
    /// What the phase was read from: read again when it changes.
    private var shown: Key?
    private var generation = 0
    /// A 3D file being read, its helper with it: ended with the tab.
    private var reading: Task<Void, Never>?

    private struct Key: Equatable {
        var url: URL
        var modification: Date?
        var version: Int?
    }

    package init(kind: FileViewKind) { self.kind = kind }

    deinit { reading?.cancel() }

    /// Its tab closed: nothing more is read, and a 3D file's scene is let go.
    package func close() {
        reading?.cancel()
        generation += 1
        if case .model = phase { phase = .reading }
    }

    /// The file changed on disk: read again the next time it shows.
    package func invalidate() { shown = nil }

    /// The preview of `url` — of `text` when the buffer holds it (`version`
    /// its edit count, so edits show; nil, the file is read), asked only
    /// when something changed.
    package func show(_ url: URL, version: Int?, text: () -> String?) {
        let key = Key(url: url, modification: Self.modification(of: url), version: version)
        guard key != shown else { return }
        shown = key
        generation += 1
        let generation = generation
        let kind = kind
        if case .model(let format, _) = kind { return readModel(url, format: format, generation: generation) }
        let text = text()
        // Rows read again keep showing until the new ones come: no flash.
        // A document keeps Quick Look's view, refreshed in place.
        switch phase {
        case .table, .document: break
        default: phase = .reading
        }
        Task.detached(priority: .userInitiated) {
            let read: Read
            if kind == .document {
                read = await Self.readDocument(url)
            } else {
                read = Self.read(url, kind: kind, text: text)
            }
            await MainActor.run { [weak self] in
                guard let self, self.generation == generation else { return }
                self.phase = read.phase()
            }
        }
    }

    /// A 3D file read by the helper. What shows stays while it is read again,
    /// and when it can't be — half written, mid-export — with a line saying so.
    private func readModel(_ url: URL, format: ModelFormat, generation: Int) {
        reading?.cancel()
        if case .model = phase {} else { phase = .reading }
        reading = Task { [weak self] in
            let answer = await ModelPreview.read(url, format: format)
            guard let self, !Task.isCancelled, self.generation == generation else { return }
            switch answer {
            case .success(let read):
                if case .model(let preview) = self.phase {
                    preview.replace(read.scene, bytes: read.bytes)
                } else {
                    self.phase = .model(ModelPreview(scene: read.scene, bytes: read.bytes))
                }
            case .failure(let error):
                guard case .model(let preview) = self.phase else { return self.phase = .failed(error.sentence) }
                // Still being written, usually: said only if nothing newer comes.
                try? await Task.sleep(for: .milliseconds(800))
                guard !Task.isCancelled, self.generation == generation else { return }
                preview.stale = "The file as it is now can't be shown: \(error.sentence) This is the last version that could."
            }
        }
    }

    /// What a check reads: the phase in a few words.
    package var summary: String {
        switch phase {
        case .reading: "reading"
        case .image(_, let pixels, _): "image \(Int(pixels.width))×\(Int(pixels.height))"
        case .pdf(let document, _): "pdf \(document.pageCount) pages"
        case .table(let table, _): "table \(table.rows.count) rows \(table.columns.count) columns"
        case .document: "document"
        case .model(let preview): preview.summary
        case .unpreviewable: "unpreviewable"
        case .failed(let why): "failed: \(why)"
        }
    }

    /// What the line under the preview says; nil while there is none.
    package var footer: String? {
        switch phase {
        case .reading, .failed, .unpreviewable: nil
        case .document: "Quick Look preview — read only"
        case .model(let preview): preview.status
        case .image(_, let pixels, let bytes): "\(Int(pixels.width)) × \(Int(pixels.height)) px — \(FileViewKind.byteSize(bytes))"
        case .pdf(let document, let bytes): "\(document.pageCount) \(document.pageCount == 1 ? "page" : "pages") — \(FileViewKind.byteSize(bytes))"
        case .table(let table, let readInPart): table.columns.isEmpty ? nil : FileViewKind.rowsSentence(table, readInPart: readInPart)
        }
    }

    private nonisolated static func modification(of url: URL) -> Date? {
        (try? FileManager.default.attributesOfItem(atPath: url.resolvingSymlinksInPath().path))?[.modificationDate] as? Date
    }

    /// What was read, off the main thread: AppKit's objects are made from it
    /// on the main one.
    private enum Read: @unchecked Sendable {
        case image(CGImage, pixels: CGSize, bytes: Int64)
        case svg(Data)
        case pdf(Data)
        case table(FileTable, readInPart: Bool)
        case document(URL, modification: Date?)
        case unpreviewable
        case failed(String)

        @MainActor func phase() -> Phase {
            switch self {
            case .image(let image, let pixels, let bytes):
                // Points as pixels: a screenshot shows at its size, never blown up.
                let scale = max(pixels.width, pixels.height) > 0 ? CGFloat(image.width) / max(pixels.width, 1) : 1
                let size = NSSize(width: CGFloat(image.width) / scale, height: CGFloat(image.height) / scale)
                return .image(NSImage(cgImage: image, size: size), pixels: pixels, bytes: bytes)
            case .svg(let data):
                guard let image = NSImage(data: data), image.size.width > 0 else { return .failed("This SVG can't be drawn.") }
                return .image(image, pixels: image.size, bytes: Int64(data.count))
            case .pdf(let data):
                guard let document = PDFDocument(data: data) else { return .failed("This PDF can't be read.") }
                return .pdf(document, bytes: Int64(data.count))
            case .table(let table, let readInPart): return .table(table, readInPart: readInPart)
            case .document(let url, let modification): return .document(url, modification: modification)
            case .unpreviewable: return .unpreviewable
            case .failed(let why): return .failed(why)
            }
        }
    }

    private nonisolated static func read(_ url: URL, kind: FileViewKind, text: String?) -> Read {
        if case .table(let separator) = kind, let text {
            return .table(FileTable.parse(text, separator: separator, cut: false, limit: FileViewKind.rowLimit), readInPart: false)
        }
        let path = url.resolvingSymlinksInPath().path
        guard let attributes = try? FileManager.default.attributesOfItem(atPath: path) else { return .failed("The file can't be read.") }
        guard attributes[.type] as? FileAttributeType == .typeRegular else { return .failed("Not a regular file.") }
        let size = (attributes[.size] as? Int64) ?? Int64((attributes[.size] as? Int) ?? 0)
        switch kind {
        case .table(let separator):
            // Bigger than the editor reads as text: its first part, as rows.
            guard let handle = FileHandle(forReadingAtPath: path) else { return .failed("The file can't be read.") }
            defer { try? handle.close() }
            let data = (try? handle.read(upToCount: FileViewKind.tableBytes)) ?? Data()
            let cut = size > Int64(data.count)
            let table = FileTable.parse(String(decoding: data, as: UTF8.self), separator: separator, cut: cut, limit: FileViewKind.rowLimit)
            return .table(table, readInPart: cut)
        case .document:
            return .document(url, modification: attributes[.modificationDate] as? Date)
        // Read by `readModel`, never here.
        case .model: return .unpreviewable
        case .image, .pdf, .svg:
            guard size <= Int64(FileViewKind.fileBytes) else {
                return .failed("Too large to preview here (\(FileViewKind.byteSize(size))).")
            }
            if kind == .svg || kind == .pdf {
                guard let data = try? Data(contentsOf: URL(fileURLWithPath: path)) else { return .failed("The file can't be read.") }
                return kind == .svg ? .svg(data) : .pdf(data)
            }
            return image(at: URL(fileURLWithPath: path), bytes: size)
        }
    }

    /// A document Quick Look is to draw: there, not too large, and one it
    /// has a preview for — its thumbnail asked first, since `QLPreviewView`
    /// says nothing when it can only show the file's icon.
    private nonisolated static func readDocument(_ url: URL) async -> Read {
        let path = url.resolvingSymlinksInPath().path
        guard let attributes = try? FileManager.default.attributesOfItem(atPath: path) else { return .failed("The file can't be read.") }
        let type = attributes[.type] as? FileAttributeType
        guard type == .typeRegular || type == .typeDirectory else { return .failed("Not a regular file.") }
        let size = (attributes[.size] as? Int64) ?? Int64((attributes[.size] as? Int) ?? 0)
        if type == .typeRegular, size > Int64(FileViewKind.fileBytes) {
            return .failed("Too large to preview here (\(FileViewKind.byteSize(size))).")
        }
        guard await quickLookDraws(url) else { return .unpreviewable }
        return .document(url, modification: attributes[.modificationDate] as? Date)
    }

    /// Whether Quick Look has a real thumbnail for `url` — not its icon.
    /// Built here, nonisolated: the generator answers on its own queue.
    /// No answer in 5 s is taken as yes; the preview then says for itself.
    private nonisolated static func quickLookDraws(_ url: URL) async -> Bool {
        let request = QLThumbnailGenerator.Request(
            fileAt: url, size: CGSize(width: 64, height: 64), scale: 1, representationTypes: .thumbnail)
        let answer = OnceAnswer()
        return await withCheckedContinuation { (continuation: CheckedContinuation<Bool, Never>) in
            answer.set(continuation)
            QLThumbnailGenerator.shared.generateBestRepresentation(for: request) { representation, _ in
                answer.resume(representation != nil)
            }
            DispatchQueue.global(qos: .userInitiated).asyncAfter(deadline: .now() + 5) { answer.resume(true) }
        }
    }

    /// The image decoded at most `imagePixels` on its longer side.
    private nonisolated static func image(at url: URL, bytes: Int64) -> Read {
        guard let source = CGImageSourceCreateWithURL(url as CFURL, [kCGImageSourceShouldCache: false] as CFDictionary),
            CGImageSourceGetCount(source) > 0
        else { return .failed("This image can't be shown.") }
        let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any]
        let width = (properties?[kCGImagePropertyPixelWidth] as? NSNumber)?.doubleValue ?? 0
        let height = (properties?[kCGImagePropertyPixelHeight] as? NSNumber)?.doubleValue ?? 0
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceShouldCacheImmediately: true,
            kCGImageSourceThumbnailMaxPixelSize: min(FileViewKind.imagePixels, Int(max(width, height, 1))),
        ]
        guard let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) else {
            return .failed("This image can't be shown.")
        }
        // The orientation applied: the sizes said are as it shows.
        let rotated = image.width > image.height && width < height || image.width < image.height && width > height
        let pixels = rotated ? CGSize(width: height, height: width) : CGSize(width: width, height: height)
        return .image(image, pixels: pixels.width > 0 ? pixels : CGSize(width: image.width, height: image.height), bytes: bytes)
    }
}

/// A continuation resumed once, by whichever answers first.
private final class OnceAnswer: @unchecked Sendable {
    private let lock = NSLock()
    private var continuation: CheckedContinuation<Bool, Never>?

    func set(_ continuation: CheckedContinuation<Bool, Never>) {
        lock.lock()
        self.continuation = continuation
        lock.unlock()
    }

    func resume(_ value: Bool) {
        lock.lock()
        let continuation = self.continuation
        self.continuation = nil
        lock.unlock()
        continuation?.resume(returning: value)
    }
}

/// What a document's preview offers beside it: where else it opens.
struct EditorFileActions {
    var openTitle: String
    var open: () -> Void
    var reveal: () -> Void
}

/// The preview drawn: the image fitted to the pane (never enlarged), the
/// PDF in PDFKit's view, a document in Quick Look's, the rows in the
/// database client's grid.
struct EditorFileView: View {
    @ObservedObject var model: EditorFileModel
    @ObservedObject var theme: ChromeTheme
    let name: String
    let actions: EditorFileActions
    let grid: (FileTable) -> AnyView?

    var body: some View {
        VStack(spacing: 0) {
            switch model.phase {
            case .reading:
                note("Reading…")
            case .failed(let why):
                note(why)
            case .image(let image, _, _):
                GeometryReader { geometry in
                    Image(nsImage: image).resizable().interpolation(.high).aspectRatio(contentMode: .fit)
                        .frame(
                            maxWidth: min(image.size.width, max(geometry.size.width - 24, 1)),
                            maxHeight: min(image.size.height, max(geometry.size.height - 24, 1))
                        )
                        .frame(width: geometry.size.width, height: geometry.size.height)
                }
                .accessibilityElement()
                .accessibilityLabel(Text(verbatim: "Image \(name)"))
                if let text = model.footer { footer(text) }
            case .pdf(let document, _):
                EditorPDFView(document: document)
                if let text = model.footer { footer(text) }
            case .document(let url, let modification):
                EditorQuickLookView(url: url, modification: modification)
                HStack(spacing: 8) {
                    if let text = model.footer { footer(text) }
                    Spacer(minLength: 0)
                    Button(actions.openTitle, action: actions.open).accessibilityIdentifier("editor.document.open")
                    Button("Reveal in Finder", action: actions.reveal).accessibilityIdentifier("editor.document.reveal")
                }
                .controlSize(.small)
                .padding(.trailing, 12)
            case .model(let preview):
                ModelPreviewView(
                    preview: preview, theme: theme, name: name, unsaved: model.unsaved ? "Your unsaved edits aren't drawn: this is the file as it was saved." : nil)
            case .unpreviewable:
                // Today's "Binary file." and its two ways out.
                VStack(spacing: 12) {
                    Text(verbatim: "Binary file.").font(.system(size: ChromeMetrics.text(13))).foregroundStyle(theme.text.opacity(0.6))
                    HStack(spacing: 8) {
                        Button(actions.openTitle, action: actions.open)
                        Button("Reveal in Finder", action: actions.reveal)
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .accessibilityIdentifier("editorDocumentUnpreviewable")
            case .table(let table, _):
                if table.columns.isEmpty {
                    note("No rows in this file.")
                } else if let view = grid(table) {
                    view
                } else {
                    ScrollView([.vertical, .horizontal]) {
                        Text(verbatim: ([table.columns] + table.rows.map { $0.map { $0 ?? "" } }).map { $0.joined(separator: "\t") }.joined(separator: "\n"))
                            .font(.system(size: ChromeMetrics.text(11.5), design: .monospaced)).foregroundStyle(theme.text)
                            .textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading).padding(12)
                    }
                }
                if let text = model.footer { footer(text) }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(theme.term)
    }

    private func footer(_ text: String) -> some View {
        Text(verbatim: text).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 12).padding(.vertical, 4)
            .accessibilityIdentifier("editorFilePreviewFooter")
    }

    private func note(_ text: String) -> some View {
        VStack {
            Text(verbatim: text).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.dimText).multilineTextAlignment(.center)
                .padding(.top, 40)
            Spacer()
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

private struct EditorPDFView: NSViewRepresentable {
    let document: PDFDocument

    func makeNSView(context: Context) -> PDFView {
        let view = PDFView()
        view.autoScales = true
        view.backgroundColor = .clear
        view.setAccessibilityIdentifier("editorPDF")
        return view
    }

    func updateNSView(_ view: PDFView, context: Context) {
        if view.document !== document { view.document = document }
    }
}

/// Quick Look's view of a document: Word, Excel (each sheet), PowerPoint,
/// iWork, scrollable and selectable — never edited. Closed when SwiftUI
/// takes it down (another file, the tab closed: `closeFileView`).
private struct EditorQuickLookView: NSViewRepresentable {
    let url: URL
    let modification: Date?

    final class Coordinator {
        var url: URL?
        var modification: Date?
    }

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeNSView(context: Context) -> QLPreviewView {
        let view = QLPreviewView(frame: .zero, style: .normal)!
        view.autostarts = true
        view.shouldCloseWithWindow = true
        view.setAccessibilityIdentifier("editorQuickLook")
        return view
    }

    func updateNSView(_ view: QLPreviewView, context: Context) {
        let shown = context.coordinator
        guard shown.url != url || shown.modification != modification else { return }
        let rewritten = shown.url == url
        shown.url = url
        shown.modification = modification
        // A new item each time: the view keeps what it read of the old one.
        view.previewItem = url as NSURL
        if rewritten { view.refreshPreviewItem() }
    }

    static func dismantleNSView(_ view: QLPreviewView, coordinator: Coordinator) {
        view.close()
    }
}

extension EditorViewController {
    /// The preview's view taken down — Quick Look's closed with it — when
    /// `buffer`, the one it shows, closes.
    func closeFileView(of buffer: EditorBuffer) {
        guard let model = buffer.filePart else { return }
        defer { model.close() }
        guard fileHostModel === model else { return }
        fileHostModel = nil
        fileHost.rootView = AnyView(EmptyView())
    }

    /// `buffer`'s preview in the text's place when it has one and it shows
    /// (EDIT-N4): true when it took the editor's body. The eye only where
    /// the file is text too; an image's or a PDF's is all there is.
    func showFileView(of buffer: EditorBuffer) -> Bool {
        guard let kind = buffer.fileKind, let url = buffer.url, !buffer.document.isPending, !buffer.document.isVirtual else { return false }
        let document = buffer.document
        // A file that couldn't be read for another reason (not a regular
        // file, no permission) says so as any file does.
        let previewable = document.unavailable == nil || document.isPreviewOnly || kind.isText && document.unavailable?.hasPrefix("Too large") == true
        guard previewable else { return false }
        let toggles = buffer.togglesFileView
        let showing = !toggles || buffer.showsPreview
        header.setPreview(available: toggles, showing: showing, kind: kind.previewKind)
        header.setNoteMode(nil)
        preview.isHidden = true
        Self.notes?.hideReader(in: self)
        fileHost.isHidden = !showing
        scrollView.isHidden = showing || document.unavailable != nil
        unshownView.isHidden = showing || document.unavailable == nil
        guard showing else { return true }
        let model = buffer.filePart ?? EditorFileModel(kind: kind)
        let fresh = buffer.filePart == nil || fileHostModel !== model
        buffer.filePart = model
        // A 3D file is drawn as saved: what is beside it, and a reader of its
        // own, go by the file. Edits not saved are said to be missing.
        var held = document.unavailable == nil
        if case .model = kind { held = false }
        model.unsaved = document.isDirty
        model.show(url, version: held ? buffer.version : nil) { held ? buffer.storage.string : nil }
        if fresh {
            fileHostModel = model
            let name = buffer.name
            let file = fileURL(of: buffer)
            let actions = EditorFileActions(
                openTitle: file.map { OpenWith.openTitle(opener.unshownApp(for: $0)) } ?? OpenWith.openTitle(nil),
                open: { [weak self] in self?.openUnshownFile() },
                reveal: { [weak self] in self?.revealUnshownFile() })
            fileHost.rootView = AnyView(
                EditorFileView(model: model, theme: chrome, name: name, actions: actions) { [weak self] table in
                    guard let self else { return nil }
                    return Self.hooks.fileTable.firstAnswer { $0(self, table, (name as NSString).deletingPathExtension) }
                })
        }
        return true
    }
}

extension EditorViewController: NSMenuItemValidation {
    /// File ▸ Save and Save As… greyed for what can't be saved: an image's
    /// or a PDF's preview has no text to write (EDIT-N4).
    package func validateMenuItem(_ menuItem: NSMenuItem) -> Bool {
        switch menuItem.action {
        case #selector(saveDocument(_:)): return active.map { !$0.document.isPreviewOnly } ?? false
        case #selector(saveDocumentAs(_:)): return canSaveAs
        default: return true
        }
    }
}
