import Foundation

/// A base as the pages draw it (`Resources/notes/base.js`): its views run
/// (`BaseQuery`), the one to show first, or why it can't be read. The
/// base's own page (`base.html`, a `.base` file opened) and the reading
/// view's embeds — ```base blocks, `![[x.base]]`, `![[x.base#View]]` —
/// hand the same object to the same script. Pure.
package struct BaseRendering: Equatable, Sendable {
    /// The `.base` file's path; nil for a ```base block.
    package var path: String?
    package var tables: [BaseTable] = []
    package var selected = 0
    /// Why there are no views: the file isn't a base that can be read.
    package var problem: String?

    package init(path: String?, tables: [BaseTable] = [], selected: Int = 0, problem: String? = nil) {
        self.path = path
        self.tables = tables
        self.selected = selected
        self.problem = problem
    }

    /// `text` read as a base and every view run; `view` picks the first shown.
    package static func make(
        path: String?, text: String, view: String? = nil, index: NotesIndex, this: String?, now: Date = Date(),
        shows: @escaping (String) -> Bool = { _ in true }
    ) -> BaseRendering {
        let base: BaseFile
        do {
            base = try BaseFile.parse(text)
        } catch {
            return BaseRendering(path: path, problem: error.localizedDescription)
        }
        var rendering = BaseRendering(path: path, tables: BaseQuery.runAll(base, index: index, this: this, now: now, shows: shows))
        if let view, let picked = base.view(named: view), let at = base.views.firstIndex(of: picked) { rendering.selected = at }
        if let view, !view.isEmpty, base.views.allSatisfy({ $0.name.caseInsensitiveCompare(view) != .orderedSame }), !rendering.tables.isEmpty {
            rendering.tables[0].notices.insert("The base has no view “\(view)”: its first is shown.", at: 0)
        }
        return rendering
    }

    /// The page's object; `vaultBase` is where the vault's files load from.
    package func object(vaultBase: String) -> [String: Any] {
        [
            "path": path as Any? ?? NSNull(), "selected": selected, "problem": problem as Any? ?? NSNull(), "vault": vaultBase,
            "views": tables.map { Self.object($0, vaultBase: vaultBase) },
        ]
    }

    private static func object(_ table: BaseTable, vaultBase: String) -> [String: Any] {
        func url(_ path: String) -> String { vaultBase + NoteReaderView.encode(path) }
        func sort(_ key: BaseTable.SortKey) -> Any {
            switch key {
            case .none: NSNull()
            case .number(let n): n.isFinite ? n : NSNull()
            case .text(let t): t
            }
        }
        return [
            "name": table.name, "type": table.type, "drawnAs": table.drawnAs, "matched": table.matched,
            "error": table.error as Any? ?? NSNull(), "notices": table.notices,
            "columns": table.columns.map { ["id": $0.id, "title": $0.title] },
            "summaries": table.summaries.map { $0 as Any? ?? NSNull() },
            "cardSize": table.cardSize as Any? ?? NSNull(), "imageFit": table.imageFit as Any? ?? NSNull(),
            "imageAspectRatio": table.imageAspectRatio as Any? ?? NSNull(),
            "groups": table.groups.map { group -> [String: Any] in
                [
                    "title": group.title as Any? ?? NSNull(),
                    "rows": group.rows.map { row -> [String: Any] in
                        var object: [String: Any] = [
                            "p": row.path, "name": ((row.path as NSString).lastPathComponent as NSString).deletingPathExtension,
                            "c": row.cells.map { cell -> [String: Any] in
                                [
                                    "t": cell.parts.map { [$0.text, $0.path as Any? ?? NSNull()] as [Any] }, "s": sort(cell.sort),
                                    "st": cell.state.rawValue,
                                ]
                            },
                        ]
                        if let cover = row.cover {
                            object["cover"] = [
                                "image": cover.image.map(url) as Any? ?? NSNull(), "color": cover.color as Any? ?? NSNull(),
                                "remote": cover.remote as Any? ?? NSNull(),
                            ]
                        }
                        return object
                    },
                ]
            },
        ]
    }

    package func json(vaultBase: String, dark: Bool, colors: [String: String]) -> String {
        var object = object(vaultBase: vaultBase)
        object["dark"] = dark
        object["colors"] = colors
        let data = (try? JSONSerialization.data(withJSONObject: object, options: [.sortedKeys])) ?? Data("{}".utf8)
        return String(decoding: data, as: UTF8.self)
    }
}
