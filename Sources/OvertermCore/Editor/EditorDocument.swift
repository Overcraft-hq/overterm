import Foundation

/// The file open in the editor pane: its text, whether it has unsaved
/// edits, and why it can't be shown when it can't.
@MainActor
package final class EditorDocument: ObservableObject {
    @Published package private(set) var url: URL?
    @Published package private(set) var isDirty = false
    /// Set instead of text for binary, huge or unreadable files.
    @Published package private(set) var unavailable: String?
    /// The text as loaded or last saved. The text view owns the live text.
    package private(set) var text = ""
    /// On-disk modification date at load/save, to notice outside changes.
    private var loadedModification: Date?
    /// Why this file is never saved, when it isn't: Overterm's copy of a
    /// cluster object (`KubeManifestEdits`) — a value retyped in it stays in
    /// memory, never in the file. Nothing writes it, and its edits ask
    /// nothing on close.
    package var unsaveable: String?
    /// Text that lives in memory only, under a name no file has: a cluster
    /// object's YAML (`KubeResourceBuffer`). Nothing reads or writes the
    /// disk for it, and `unsaveable` says why a save is refused.
    package private(set) var isVirtual = false
    /// A file the last session had open, named but not read yet (EDIT-G2):
    /// read when its tab is first shown. Until then nothing saves it —
    /// `unavailable` refuses, so an unread buffer never writes over the file.
    package private(set) var isPending = false
    /// How the file's bytes were read (EDIT-G9): UTF-8, UTF-16 with its
    /// byte-order mark — saved back the same way —, or Latin-1 when it is
    /// neither, then read only.
    @Published package private(set) var encoding: FileTextEncoding = .utf8
    /// Why this file is never saved as it was read: Latin-1 is a guess, and
    /// writing the text back in another encoding would change every byte
    /// past ASCII without asking.
    package var encodingRefusal: String? {
        encoding == .latin1 ? "Read as Latin-1 because it isn't UTF-8 — read only, so it is never written in another encoding" : nil
    }

    /// Refused: `unsaveable` says why.
    package struct Unsaveable: LocalizedError {
        package let reason: String
        package var errorDescription: String? { reason }

        package init(reason: String) { self.reason = reason }
    }

    /// Bigger than this is a log or a dump, not something to edit here.
    package static let maxBytes = 5 * 1024 * 1024

    package init() {}

    /// What an image's or a PDF's document says instead of text.
    package static let previewOnly = "Shown as a preview — nothing here to edit."

    /// An image or a PDF: only a preview, so nothing to save (EDIT-N4).
    package var isPreviewOnly: Bool { unavailable == Self.previewOnly }

    /// What the last `load` found the file to be besides text, if anything:
    /// its name's kind (`FileViewKind.of`), or a document only its first
    /// bytes tell from text (a Keynote `.key` against a PEM key).
    package private(set) var viewKind: FileViewKind?

    package var name: String { url?.lastPathComponent ?? "" }

    /// The file was renamed (the sidebar's Rename…): the same file, so its
    /// text and edits stay, under its new name.
    package func moved(to newURL: URL) {
        url = newURL
    }

    /// `url` named, not read (`isPending`).
    package func loadPending(_ url: URL) {
        self.url = url
        isPending = true
        isVirtual = false
        viewKind = nil
        isDirty = false
        unavailable = "Not read yet."
        text = ""
        loadedModification = nil
    }

    package func load(_ url: URL) {
        self.url = url
        isPending = false
        isDirty = false
        unavailable = nil
        text = ""
        encoding = .utf8
        viewKind = FileViewKind.of(url.lastPathComponent)
        do {
            // Through a symlink to what it points at: attributesOfItem
            // describes the link itself.
            let attributes = try FileManager.default.attributesOfItem(atPath: url.resolvingSymlinksInPath().path)
            let type = attributes[.type] as? FileAttributeType
            // A document saved as a package (RTFD, an older Pages or Keynote
            // file) is a folder: Quick Look reads it, nothing else does.
            if type == .typeDirectory, FileViewKind.of(url.lastPathComponent, head: nil) == .document {
                viewKind = .document
                unavailable = Self.previewOnly
                loadedModification = attributes[.modificationDate] as? Date
                return
            }
            // A FIFO or a device would block the main thread on read — for a
            // FIFO, until something writes to it.
            guard type == .typeRegular else {
                unavailable = "Not a regular file."
                return
            }
            // A name a text file has too (`.key`): its first bytes say.
            if viewKind == nil, FileViewKind.ambiguousDocuments.contains(url.pathExtension.lowercased()) {
                viewKind = FileViewKind.of(url.lastPathComponent, head: Self.head(of: url))
            }
            if let kind = viewKind, kind.isSettledByBytes { viewKind = kind.settled(by: Self.head(of: url)) }
            // An image, a PDF or a document is only ever a preview (EDIT-N4):
            // its bytes are the preview's to read, off the main thread —
            // never a text buffer, never saved. Its date kept: a rewrite
            // reloads it.
            if viewKind?.isText == false {
                unavailable = Self.previewOnly
                loadedModification = attributes[.modificationDate] as? Date
                return
            }
            if let size = attributes[.size] as? Int, size > Self.maxBytes {
                unavailable = "Too large to edit here (\(ByteCountFormatter.string(fromByteCount: Int64(size), countStyle: .file)))."
                // A data file's first part still shows as rows: followed as one.
                if FileViewKind.of(url.lastPathComponent) != nil { loadedModification = attributes[.modificationDate] as? Date }
                return
            }
            let data = try Data(contentsOf: url)
            guard let decoded = FileTextEncoding.decode(data) else {
                unavailable = "Binary file."
                return
            }
            text = decoded.0
            encoding = decoded.1
            loadedModification = attributes[.modificationDate] as? Date
        } catch {
            unavailable = error.localizedDescription
        }
    }

    /// The file's first bytes: enough to tell a zip or a NUL from text.
    private static func head(of url: URL) -> Data {
        guard let handle = FileHandle(forReadingAtPath: url.resolvingSymlinksInPath().path) else { return Data() }
        defer { try? handle.close() }
        return (try? handle.read(upToCount: 4096)) ?? Data()
    }

    /// `text`, in memory, under `url` — never read from it, never written.
    package func loadVirtual(_ url: URL, text: String) {
        self.url = url
        encoding = .utf8
        isVirtual = true
        viewKind = nil
        isDirty = false
        unavailable = nil
        self.text = text
        loadedModification = nil
    }

    /// A virtual document's text as its source has it now: no edits of its own.
    package func replaceVirtual(_ text: String) {
        guard isVirtual else { return }
        self.text = text
        isDirty = false
    }

    package func markEdited() {
        // A virtual document's edits are its source's to say (`setVirtualEdited`):
        // undone back to it, it has none, whichever editor typed.
        guard url != nil, unavailable == nil, !isVirtual else { return }
        isDirty = true
    }

    /// A virtual document's edits, as its source says: a cluster object's
    /// text against what the cluster had — the same for every editor showing it.
    package func setVirtualEdited(_ edited: Bool) {
        guard isVirtual, isDirty != edited else { return }
        isDirty = edited
    }

    /// The file changed on disk while it had unsaved edits here: saving would
    /// silently throw away what changed it (usually an agent).
    package struct ChangedOnDisk: LocalizedError {
        package let name: String
        package var errorDescription: String? { "“\(name)” changed on disk since you opened it." }
    }

    /// Writes `newText`. Refuses with `ChangedOnDisk` when the file changed
    /// meanwhile, unless `overwriting`. Written through a symlink to its
    /// target — an atomic write to the link would replace it with a file.
    package func save(_ newText: String, overwriting: Bool = false) throws {
        guard let url, unavailable == nil else { return }
        if let unsaveable { throw Unsaveable(reason: unsaveable) }
        guard let data = encoding.encode(newText) else {
            throw Unsaveable(reason: encodingRefusal ?? "This text can't be written as \(encoding.name)")
        }
        if changedOnDisk, !overwriting { throw ChangedOnDisk(name: name) }
        let target = url.resolvingSymlinksInPath()
        try data.write(to: target, options: .atomic)
        text = newText
        isDirty = false
        loadedModification = Self.modification(of: url)
    }

    /// Save As… (EDIT-G8): `newText` written to `newURL`, in the encoding
    /// it was read in, and `newURL` this document's file from now on. Never
    /// for text that is no file's (a cluster object's YAML, a pane's
    /// output) nor one read as Latin-1. A link at `newURL` stays a link:
    /// its target is written, as Save writes one.
    package func save(_ newText: String, as newURL: URL) throws {
        if let refusal = saveAsRefusal { throw Unsaveable(reason: refusal) }
        guard let data = encoding.encode(newText) else { throw Unsaveable(reason: "This text can't be written as \(encoding.name)") }
        try data.write(to: newURL.resolvingSymlinksInPath(), options: .atomic)
        url = newURL
        text = newText
        isDirty = false
        loadedModification = Self.modification(of: newURL)
    }

    /// Why Save As… is refused here, if it is.
    package var saveAsRefusal: String? {
        if let unsaveable { return unsaveable }
        if isVirtual || isPending || url == nil || unavailable != nil { return "Nothing here to save" }
        return encodingRefusal
    }

    /// The file changed on disk since it was loaded or saved (an agent
    /// edited it).
    package var changedOnDisk: Bool {
        guard let url, let loadedModification, let current = Self.modification(of: url) else { return false }
        return current > loadedModification
    }

    /// The file's modification date on disk now (nil: none, or virtual):
    /// what Keep Mine remembers having seen.
    package var diskModification: Date? {
        guard let url, !isVirtual else { return nil }
        return Self.modification(of: url)
    }

    private static func modification(of url: URL) -> Date? {
        (try? FileManager.default.attributesOfItem(atPath: url.resolvingSymlinksInPath().path))?[.modificationDate] as? Date
    }

    package func close() {
        encoding = .utf8
        isVirtual = false
        isPending = false
        url = nil
        isDirty = false
        unavailable = nil
        text = ""
        loadedModification = nil
    }
}

/// How a file's bytes are read and written again (EDIT-G9). Pure.
package enum FileTextEncoding: Sendable, Equatable {
    case utf8
    /// With the byte-order mark the file began with, written back with it.
    case utf16LittleEndian, utf16BigEndian
    /// Neither: every byte a character, so it always reads — and is never
    /// written (`EditorDocument.encodingRefusal`).
    case latin1

    /// What the status bar says.
    package var name: String {
        switch self {
        case .utf8: "UTF-8"
        case .utf16LittleEndian: "UTF-16 LE"
        case .utf16BigEndian: "UTF-16 BE"
        case .latin1: "Latin-1"
        }
    }

    /// The text and how it was read; nil for a binary file. UTF-16 only
    /// with its byte-order mark: without one its NULs say binary, as they
    /// do to git — a NUL in the first 8 KB.
    package static func decode(_ data: Data) -> (String, FileTextEncoding)? {
        let mark = [UInt8](data.prefix(2))
        if mark == [0xFF, 0xFE], let text = String(data: Data(data.dropFirst(2)), encoding: .utf16LittleEndian) {
            return (text, .utf16LittleEndian)
        }
        if mark == [0xFE, 0xFF], let text = String(data: Data(data.dropFirst(2)), encoding: .utf16BigEndian) {
            return (text, .utf16BigEndian)
        }
        if data.prefix(8192).contains(0) { return nil }
        if let text = String(data: data, encoding: .utf8) { return (text, .utf8) }
        guard let text = String(data: data, encoding: .isoLatin1) else { return nil }
        return (text, .latin1)
    }

    /// `text`'s bytes as the file had them; nil for Latin-1, never written.
    package func encode(_ text: String) -> Data? {
        switch self {
        case .utf8: return Data(text.utf8)
        case .utf16LittleEndian:
            guard let body = text.data(using: .utf16LittleEndian) else { return nil }
            return Data([0xFF, 0xFE]) + body
        case .utf16BigEndian:
            guard let body = text.data(using: .utf16BigEndian) else { return nil }
            return Data([0xFE, 0xFF]) + body
        case .latin1: return nil
        }
    }
}

/// A file's line endings, for the status bar (EDIT-G9). Pure.
package enum LineEnding: String, Sendable {
    case lf = "LF"
    case crlf = "CRLF"
    case mixed = "Mixed"

    /// nil: no line ends. The caret's every move asks, so only the first
    /// 64K UTF-16 units are read: enough to say how a file ends its lines.
    package static func of(_ text: NSString) -> LineEnding? {
        let length = min(text.length, 1 << 16)
        guard length > 0 else { return nil }
        var units = [unichar](repeating: 0, count: length)
        text.getCharacters(&units, range: NSRange(location: 0, length: length))
        var lf = false
        var crlf = false
        for index in 0..<length where units[index] == 0x0A {
            if index > 0, units[index - 1] == 0x0D { crlf = true } else { lf = true }
            if lf, crlf { return .mixed }
        }
        return crlf ? .crlf : lf ? .lf : nil
    }
}

/// Where each line starts, for the line-number gutter.
package enum LineIndex {
    /// UTF-16 offsets of every line start (the first is 0).
    package static func starts(of text: NSString) -> [Int] {
        var starts = [0]
        let length = text.length
        // In chunks: character(at:) per character is a message send each,
        // and this runs on every edit (the gutter) — 4 MB made that visible.
        let chunk = 64 * 1024
        var buffer = [unichar](repeating: 0, count: chunk)
        var base = 0
        while base < length {
            let count = min(chunk, length - base)
            buffer.withUnsafeMutableBufferPointer { pointer in
                text.getCharacters(pointer.baseAddress!, range: NSRange(location: base, length: count))
                for i in 0..<count where pointer[i] == 0x0A { starts.append(base + i + 1) }
            }
            base += count
        }
        return starts
    }

    /// 1-based line number of a UTF-16 offset.
    package static func line(of offset: Int, in starts: [Int]) -> Int {
        var low = 0
        var high = starts.count - 1
        while low < high {
            let mid = (low + high + 1) / 2
            if starts[mid] <= offset { low = mid } else { high = mid - 1 }
        }
        return low + 1
    }
}
