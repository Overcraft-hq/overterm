import Foundation

/// The Language Server Protocol's shapes, as the editor wants them: what a
/// server may answer in several forms (a list or a CompletionList,
/// Locations or LocationLinks, three kinds of hover contents, nested or flat
/// symbols) comes out in one. Decoding is lenient — servers vary, and one
/// odd item drops that item, not the answer.
///
/// Positions are UTF-16 code units, which is what NSString and NSTextView
/// index by: an offset into the text view's string is an LSP character as is.
/// The client offers only "utf-16", so no server picks another.
package enum LSP {
    package struct Position: Codable, Hashable, Sendable, Comparable {
        package var line: Int
        /// UTF-16 units from the start of the line.
        package var character: Int

        package init(line: Int, character: Int) {
            self.line = line
            self.character = character
        }

        package static func < (a: Position, b: Position) -> Bool {
            a.line != b.line ? a.line < b.line : a.character < b.character
        }
    }

    package struct Range: Codable, Hashable, Sendable {
        package var start: Position
        package var end: Position

        package init(start: Position, end: Position) {
            self.start = start
            self.end = end
        }
    }

    /// A place in a file. Decodes a Location and a LocationLink alike (the
    /// link's selection range — the name, not the whole declaration).
    package struct Location: Decodable, Hashable, Sendable {
        package var url: URL
        package var range: Range

        package init(url: URL, range: Range) {
            self.url = url
            self.range = range
        }

        private enum Keys: String, CodingKey { case uri, range, targetUri, targetRange, targetSelectionRange }

        package init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: Keys.self)
            if let target = try container.decodeIfPresent(String.self, forKey: .targetUri) {
                url = try LSP.decodeURL(target, codingPath: decoder.codingPath)
                range =
                    try container.decodeIfPresent(Range.self, forKey: .targetSelectionRange)
                    ?? container.decode(Range.self, forKey: .targetRange)
            } else {
                url = try LSP.decodeURL(container.decode(String.self, forKey: .uri), codingPath: decoder.codingPath)
                range = try container.decode(Range.self, forKey: .range)
            }
        }
    }

    package struct TextEdit: Codable, Hashable, Sendable {
        package var range: Range
        package var newText: String

        package init(range: Range, newText: String) {
            self.range = range
            self.newText = newText
        }
    }

    package struct Diagnostic: Decodable, Hashable, Sendable {
        package enum Severity: Int, Sendable { case error = 1, warning, information, hint }

        package var range: Range
        /// 1 error … 4 hint; nil when the server didn't say (treat as an error).
        package var severity: Int?
        package var message: String
        package var source: String?
        /// Servers send numbers or strings; kept as a string either way.
        package var code: String?

        package var level: Severity { severity.flatMap(Severity.init(rawValue:)) ?? .error }

        package init(range: Range, severity: Int?, message: String, source: String? = nil, code: String? = nil) {
            self.range = range
            self.severity = severity
            self.message = message
            self.source = source
            self.code = code
        }

        private enum Keys: String, CodingKey { case range, severity, message, source, code }

        package init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: Keys.self)
            range = try container.decode(Range.self, forKey: .range)
            severity = try? container.decodeIfPresent(Int.self, forKey: .severity)
            message = (try? container.decodeIfPresent(String.self, forKey: .message)) ?? ""
            source = try? container.decodeIfPresent(String.self, forKey: .source)
            code = LSP.flexibleString(container, .code)
        }
    }

    package struct CompletionItem: Decodable, Hashable, Sendable {
        package var label: String
        /// LSP's CompletionItemKind (1 text, 2 method, 3 function, 6 variable, 7 class, 14 keyword, 15 snippet…).
        package var kind: Int?
        package var detail: String?
        /// Markdown (or plain text, which reads the same).
        package var documentation: String?
        package var insertText: String?
        /// 1 plain text, 2 snippet (`$1`, `${2:name}`, `$0`).
        package var insertTextFormat: Int?
        /// What to replace and with what. An InsertReplaceEdit arrives as its
        /// insert range: the edit that doesn't eat the rest of the word.
        package var textEdit: TextEdit?
        package var additionalTextEdits: [TextEdit]
        package var sortText: String?
        package var filterText: String?

        package var isSnippet: Bool { insertTextFormat == 2 }
        /// The text the item puts in: textEdit's, else insertText, else the label.
        package var text: String { textEdit?.newText ?? insertText ?? label }

        package init(
            label: String, kind: Int? = nil, detail: String? = nil, documentation: String? = nil, insertText: String? = nil,
            insertTextFormat: Int? = nil, textEdit: TextEdit? = nil, additionalTextEdits: [TextEdit] = [], sortText: String? = nil,
            filterText: String? = nil
        ) {
            self.label = label
            self.kind = kind
            self.detail = detail
            self.documentation = documentation
            self.insertText = insertText
            self.insertTextFormat = insertTextFormat
            self.textEdit = textEdit
            self.additionalTextEdits = additionalTextEdits
            self.sortText = sortText
            self.filterText = filterText
        }

        private enum Keys: String, CodingKey {
            case label, kind, detail, documentation, insertText, insertTextFormat, textEdit, additionalTextEdits, sortText, filterText
        }
        private enum EditKeys: String, CodingKey { case range, insert, newText }

        package init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: Keys.self)
            label = try container.decode(String.self, forKey: .label)
            kind = try? container.decodeIfPresent(Int.self, forKey: .kind)
            detail = try? container.decodeIfPresent(String.self, forKey: .detail)
            documentation = try? container.decodeIfPresent(Markup.self, forKey: .documentation)?.text
            insertText = try? container.decodeIfPresent(String.self, forKey: .insertText)
            insertTextFormat = try? container.decodeIfPresent(Int.self, forKey: .insertTextFormat)
            if let edit = try? container.nestedContainer(keyedBy: EditKeys.self, forKey: .textEdit),
                let newText = try? edit.decode(String.self, forKey: .newText),
                let range = (try? edit.decode(Range.self, forKey: .range)) ?? (try? edit.decode(Range.self, forKey: .insert))
            {
                textEdit = TextEdit(range: range, newText: newText)
            }
            additionalTextEdits = (try? container.decodeIfPresent([Lenient<TextEdit>].self, forKey: .additionalTextEdits))?.compactMap(\.value) ?? []
            sortText = try? container.decodeIfPresent(String.self, forKey: .sortText)
            filterText = try? container.decodeIfPresent(String.self, forKey: .filterText)
        }
    }

    /// A completion answer. `isIncomplete`: the server cut the list short,
    /// so typing further should ask again rather than filter this one.
    package struct CompletionList: Decodable, Sendable {
        package var items: [CompletionItem]
        package var isIncomplete: Bool

        package init(items: [CompletionItem], isIncomplete: Bool) {
            self.items = items
            self.isIncomplete = isIncomplete
        }

        private enum Keys: String, CodingKey { case items, isIncomplete }

        /// null, `CompletionItem[]` or `CompletionList`.
        package init(from decoder: Decoder) throws {
            let single = try decoder.singleValueContainer()
            if single.decodeNil() {
                self.init(items: [], isIncomplete: false)
            } else if let items = try? single.decode([Lenient<CompletionItem>].self) {
                self.init(items: items.compactMap(\.value), isIncomplete: false)
            } else {
                let container = try decoder.container(keyedBy: Keys.self)
                let items = (try? container.decodeIfPresent([Lenient<CompletionItem>].self, forKey: .items)) ?? nil
                self.init(
                    items: items?.compactMap(\.value) ?? [],
                    isIncomplete: (try? container.decodeIfPresent(Bool.self, forKey: .isIncomplete)) ?? false)
            }
        }
    }

    package struct Hover: Decodable, Hashable, Sendable {
        /// Markdown; a MarkedString with a language becomes a fenced block.
        package var contents: String
        package var range: Range?

        package init(contents: String, range: Range? = nil) {
            self.contents = contents
            self.range = range
        }

        private enum Keys: String, CodingKey { case contents, range }

        package init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: Keys.self)
            if let many = try? container.decode([Markup].self, forKey: .contents) {
                contents = many.map(\.text).filter { !$0.isEmpty }.joined(separator: "\n\n")
            } else {
                contents = (try? container.decode(Markup.self, forKey: .contents))?.text ?? ""
            }
            range = try? container.decodeIfPresent(Range.self, forKey: .range)
        }
    }

    /// A document's outline, flattened: DocumentSymbols depth-first with
    /// their nesting in `depth`, SymbolInformation (which has no nesting) at 0
    /// in document order.
    package struct Symbol: Hashable, Sendable {
        package var name: String
        /// LSP's SymbolKind (5 class, 6 method, 12 function, 13 variable, 23 struct…).
        package var kind: Int
        package var detail: String?
        /// The whole declaration.
        package var range: Range
        /// The name — where to put the cursor.
        package var selectionRange: Range
        package var depth: Int

        package init(name: String, kind: Int, detail: String? = nil, range: Range, selectionRange: Range, depth: Int) {
            self.name = name
            self.kind = kind
            self.detail = detail
            self.range = range
            self.selectionRange = selectionRange
            self.depth = depth
        }
    }

    /// A call's signatures (`textDocument/signatureHelp`), as the parameter
    /// hints want them: each parameter's place in its signature's label, the
    /// one being typed and the signature that is. A parameter's label comes
    /// as a substring of the signature's or as UTF-16 offsets into it; both
    /// end up as a `Span`, and one that can't be placed has none (the
    /// signature still shows, nothing emphasized).
    package struct SignatureHelp: Decodable, Hashable, Sendable {
        /// UTF-16 offsets into a signature's label, as NSString counts.
        package struct Span: Hashable, Sendable {
            package var location: Int
            package var length: Int

            package init(location: Int, length: Int) {
                self.location = location
                self.length = length
            }
        }

        package struct Parameter: Hashable, Sendable {
            package var span: Span?
            package var documentation: String?

            package init(span: Span?, documentation: String? = nil) {
                self.span = span
                self.documentation = documentation
            }
        }

        package struct Signature: Hashable, Sendable {
            package var label: String
            package var documentation: String?
            package var parameters: [Parameter]
            /// The signature's own, over the answer's (LSP 3.16).
            package var activeParameter: Int?

            package init(label: String, documentation: String? = nil, parameters: [Parameter] = [], activeParameter: Int? = nil) {
                self.label = label
                self.documentation = documentation
                self.parameters = parameters
                self.activeParameter = activeParameter
            }
        }

        package var signatures: [Signature]
        package var activeSignature: Int
        package var activeParameter: Int?

        package init(signatures: [Signature], activeSignature: Int = 0, activeParameter: Int? = nil) {
            self.signatures = signatures
            self.activeSignature = activeSignature
            self.activeParameter = activeParameter
        }

        /// The signature to show: the server's active one, kept in range
        /// (servers send one past the end, or none).
        package var current: Signature? {
            guard !signatures.isEmpty else { return nil }
            return signatures[min(max(0, activeSignature), signatures.count - 1)]
        }

        /// The parameter being typed in `current`, when there is one.
        package var currentParameter: Parameter? {
            guard let signature = current, let index = signature.activeParameter ?? activeParameter,
                signature.parameters.indices.contains(index)
            else { return nil }
            return signature.parameters[index]
        }

        /// "2/3" over several signatures, nil for one.
        package var counter: String? {
            signatures.count > 1 ? "\(min(max(0, activeSignature), signatures.count - 1) + 1)/\(signatures.count)" : nil
        }

        private enum Keys: String, CodingKey { case signatures, activeSignature, activeParameter }

        package init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: Keys.self)
            let raw = (try? container.decodeIfPresent([Lenient<RawSignature>].self, forKey: .signatures)) ?? nil
            signatures = raw?.compactMap { $0.value?.signature } ?? []
            activeSignature = (try? container.decodeIfPresent(Int.self, forKey: .activeSignature)) ?? 0
            activeParameter = (try? container.decodeIfPresent(Int.self, forKey: .activeParameter)) ?? nil
        }

        /// A parameter's label as sent: a substring, or `[start, end)`.
        private enum RawLabel: Decodable {
            case text(String)
            case offsets(Int, Int)

            init(from decoder: Decoder) throws {
                let single = try decoder.singleValueContainer()
                if let text = try? single.decode(String.self) {
                    self = .text(text)
                } else {
                    let offsets = try single.decode([Int].self)
                    guard offsets.count == 2 else {
                        throw DecodingError.dataCorruptedError(in: single, debugDescription: "not [start, end]")
                    }
                    self = .offsets(offsets[0], offsets[1])
                }
            }
        }

        private struct RawParameter: Decodable {
            var label: RawLabel?
            var documentation: Markup?

            private enum Keys: String, CodingKey { case label, documentation }

            init(from decoder: Decoder) throws {
                let container = try decoder.container(keyedBy: Keys.self)
                label = try? container.decodeIfPresent(RawLabel.self, forKey: .label)
                documentation = try? container.decodeIfPresent(Markup.self, forKey: .documentation)
            }
        }

        private struct RawSignature: Decodable {
            var signature: Signature

            private enum Keys: String, CodingKey { case label, documentation, parameters, activeParameter }

            init(from decoder: Decoder) throws {
                let container = try decoder.container(keyedBy: Keys.self)
                let label = try container.decode(String.self, forKey: .label)
                let documentation = (try? container.decodeIfPresent(Markup.self, forKey: .documentation))?.text
                let raw = ((try? container.decodeIfPresent([Lenient<RawParameter>].self, forKey: .parameters)) ?? nil) ?? []
                signature = Signature(
                    label: label, documentation: documentation?.isEmpty == false ? documentation : nil,
                    parameters: SignatureHelp.place(raw.map(\.value), in: label),
                    activeParameter: (try? container.decodeIfPresent(Int.self, forKey: .activeParameter)) ?? nil)
            }
        }

        /// Each parameter's span in `label`. A substring is looked for after
        /// the parameter before it — `f(a: Int, b: Int)`'s second "Int" is
        /// b's —, then anywhere; offsets outside the label place nothing.
        private static func place(_ raw: [RawParameter?], in label: String) -> [Parameter] {
            let text = label as NSString
            var searchFrom = 0
            return raw.map { parameter in
                var span: Span?
                switch parameter?.label {
                case .offsets(let start, let end) where start >= 0 && end >= start && end <= text.length:
                    span = Span(location: start, length: end - start)
                case .text(let name) where !name.isEmpty:
                    let start = min(searchFrom, text.length)
                    var found = text.range(of: name, options: [], range: NSRange(location: start, length: text.length - start))
                    if found.location == NSNotFound { found = text.range(of: name) }
                    if found.location != NSNotFound { span = Span(location: found.location, length: found.length) }
                default:
                    break
                }
                if let span { searchFrom = span.location + span.length }
                let documentation = parameter?.documentation?.text
                return Parameter(span: span, documentation: documentation?.isEmpty == false ? documentation : nil)
            }
        }
    }

    // MARK: - Answers in more than one shape

    /// Definition / references: null, a Location, Location[] or LocationLink[].
    package struct Locations: Decodable, Sendable {
        package var items: [Location]

        package init(from decoder: Decoder) throws {
            let single = try decoder.singleValueContainer()
            if single.decodeNil() {
                items = []
            } else if let many = try? single.decode([Lenient<Location>].self) {
                items = many.compactMap(\.value)
            } else {
                items = [try single.decode(Location.self)]
            }
        }
    }

    /// documentSymbol: DocumentSymbol[] or SymbolInformation[] (or null).
    package struct Symbols: Decodable, Sendable {
        package var items: [Symbol]

        private struct Raw: Decodable {
            var name: String
            var kind: Int
            var detail: String?
            var range: Range?
            var selectionRange: Range?
            var children: [Lenient<Raw>]?
            var location: Location?
        }

        package init(from decoder: Decoder) throws {
            let single = try decoder.singleValueContainer()
            guard !single.decodeNil() else {
                items = []
                return
            }
            let raw = try single.decode([Lenient<Raw>].self).compactMap(\.value)
            var flat: [Symbol] = []
            var hierarchical = false
            func walk(_ symbols: [Raw], depth: Int) {
                for symbol in symbols {
                    if let range = symbol.range {
                        hierarchical = true
                        flat.append(
                            Symbol(
                                name: symbol.name, kind: symbol.kind, detail: symbol.detail, range: range,
                                selectionRange: symbol.selectionRange ?? range, depth: depth))
                        walk(symbol.children?.compactMap(\.value) ?? [], depth: depth + 1)
                    } else if let location = symbol.location {
                        flat.append(
                            Symbol(name: symbol.name, kind: symbol.kind, range: location.range, selectionRange: location.range, depth: 0))
                    }
                }
            }
            walk(raw, depth: 0)
            // SymbolInformation comes in whatever order the server keeps it.
            if !hierarchical { flat.sort { $0.range.start < $1.range.start } }
            items = flat
        }
    }

    package struct PublishDiagnostics: Decodable, Sendable {
        package var url: URL
        package var version: Int?
        package var diagnostics: [Diagnostic]

        private enum Keys: String, CodingKey { case uri, version, diagnostics }

        package init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: Keys.self)
            url = try LSP.decodeURL(container.decode(String.self, forKey: .uri), codingPath: decoder.codingPath)
            version = try? container.decodeIfPresent(Int.self, forKey: .version)
            diagnostics = (try? container.decode([Lenient<Diagnostic>].self, forKey: .diagnostics))?.compactMap(\.value) ?? []
        }
    }

    /// MarkedString (a string, or `{language, value}`) or MarkupContent
    /// (`{kind, value}`), as markdown.
    package struct Markup: Decodable {
        package var text: String

        private enum Keys: String, CodingKey { case language, value, kind }

        package init(from decoder: Decoder) throws {
            if let string = try? decoder.singleValueContainer().decode(String.self) {
                text = string
                return
            }
            let container = try decoder.container(keyedBy: Keys.self)
            let value = (try? container.decode(String.self, forKey: .value)) ?? ""
            if let language = try? container.decode(String.self, forKey: .language), !value.isEmpty {
                text = "```\(language)\n\(value)\n```"
            } else {
                text = value
            }
        }
    }

    /// Decodes to nil instead of failing, so one item a server got wrong
    /// doesn't lose the rest of an array.
    /// One of `textDocument/foldingRange`'s answers: its lines, 0-based
    /// (the client asks for whole lines; any characters are ignored).
    package struct FoldingRange: Decodable, Hashable, Sendable {
        package let startLine: Int
        package let endLine: Int
        package let kind: String?

        package init(startLine: Int, endLine: Int, kind: String? = nil) {
            self.startLine = startLine
            self.endLine = endLine
            self.kind = kind
        }
    }

    package struct Lenient<T: Decodable>: Decodable {
        package var value: T?
        package init(from decoder: Decoder) throws { value = try? T(from: decoder) }
    }

    fileprivate static func flexibleString<K: CodingKey>(_ container: KeyedDecodingContainer<K>, _ key: K) -> String? {
        if let string = try? container.decodeIfPresent(String.self, forKey: key) { return string }
        if let int = try? container.decodeIfPresent(Int.self, forKey: key) { return String(int) }
        return nil
    }

    fileprivate static func decodeURL(_ uri: String, codingPath: [CodingKey]) throws -> URL {
        guard let url = url(fromURI: uri) else {
            throw DecodingError.dataCorrupted(.init(codingPath: codingPath, debugDescription: "not a URI: \(uri)"))
        }
        return url
    }

    // MARK: - URIs

    /// A file's `file://` URI. Built by hand: URL(fileURLWithPath:) adds a
    /// trailing slash to an existing directory, and roots must not have one
    /// for some servers to match files under them.
    package static func uri(for url: URL) -> String {
        let path = url.standardizedFileURL.path
        return "file://" + (path.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? path)
    }

    /// A server's URI back as a file URL, made the way the editor makes them
    /// (percent-escapes decoded, standardized), so they compare equal.
    package static func url(fromURI uri: String) -> URL? {
        guard let parsed = URL(string: uri) else { return nil }
        guard parsed.isFileURL else { return parsed }
        return URL(fileURLWithPath: parsed.path).standardizedFileURL
    }

    // MARK: - UTF-16 positions in text

    /// Where each line starts, in UTF-16 units. LSP ends lines at \n, \r\n and \r.
    package static func lineStarts(in text: NSString) -> [Int] {
        var starts = [0]
        let length = text.length
        var index = 0
        while index < length {
            let unit = text.character(at: index)
            if unit == 0x0A {
                starts.append(index + 1)
            } else if unit == 0x0D {
                if index + 1 < length, text.character(at: index + 1) == 0x0A { index += 1 }
                starts.append(index + 1)
            }
            index += 1
        }
        return starts
    }

    /// `position` as a UTF-16 offset into `text`. A character past the line's
    /// end means its end (the spec's rule), a line past the last the text's end.
    package static func offset(of position: Position, in text: NSString, lineStarts: [Int]? = nil) -> Int {
        let starts = lineStarts ?? Self.lineStarts(in: text)
        guard position.line >= 0 else { return 0 }
        guard position.line < starts.count else { return text.length }
        let start = starts[position.line]
        var end = position.line + 1 < starts.count ? starts[position.line + 1] : text.length
        // The line's own end, before its line break.
        if end > start, text.character(at: end - 1) == 0x0A { end -= 1 }
        if end > start, text.character(at: end - 1) == 0x0D { end -= 1 }
        return start + min(max(position.character, 0), end - start)
    }

    /// The position of a UTF-16 offset into `text`.
    package static func position(ofOffset offset: Int, in text: NSString, lineStarts: [Int]? = nil) -> Position {
        let starts = lineStarts ?? Self.lineStarts(in: text)
        let offset = min(max(offset, 0), text.length)
        // The last line start at or before the offset.
        var low = 0
        var high = starts.count - 1
        while low < high {
            let mid = (low + high + 1) / 2
            if starts[mid] <= offset { low = mid } else { high = mid - 1 }
        }
        return Position(line: low, character: offset - starts[low])
    }

    /// The UTF-16 NSRange a range covers in `text`.
    package static func nsRange(of range: Range, in text: NSString, lineStarts: [Int]? = nil) -> NSRange {
        let starts = lineStarts ?? Self.lineStarts(in: text)
        let start = offset(of: range.start, in: text, lineStarts: starts)
        let end = max(start, offset(of: range.end, in: text, lineStarts: starts))
        return NSRange(location: start, length: end - start)
    }

    /// `edits` applied to `text`, as a server means them: every range refers
    /// to the text before any edit, so they go in from the end backwards.
    /// Inserts at the same place keep their order in the array.
    package static func apply(_ edits: [TextEdit], to text: String) -> String {
        let result = NSMutableString(string: text)
        let starts = lineStarts(in: result)
        let ranges = edits.enumerated().map { index, edit in (index, nsRange(of: edit.range, in: result, lineStarts: starts), edit.newText) }
        let ordered = ranges.sorted { a, b in
            a.1.location != b.1.location ? a.1.location > b.1.location : a.0 > b.0
        }
        for (_, range, newText) in ordered {
            result.replaceCharacters(in: range, with: newText)
        }
        return result as String
    }
}
