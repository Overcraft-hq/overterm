import Foundation

/// Update from OpenAPI (API-G13): an OpenAPI document read again against
/// the collection it was imported into. An operation the collection has no
/// request for is added; one whose request differs from it is said, never
/// written over; a request the document no longer has is said too. The
/// collection's files are only ever added to. Pure but for `write`.
package enum OpenAPIUpdate {
    package struct Existing: Equatable {
        package var url: URL
        package var file: BruFile

        package init(url: URL, file: BruFile) {
            self.url = url
            self.file = file
        }
    }

    package struct Added: Equatable {
        /// The importer's folders it sits in (a tag), outermost first.
        package var folders: [String]
        package var request: APIImport.Request
    }

    package struct Plan: Equatable {
        package var added: [Added] = []
        /// "GET /users/{} (List users) — query parameters": how a request
        /// differs from its operation, left as it is.
        package var differing: [String] = []
        /// The collection's requests no operation matches.
        package var unmatched: [String] = []
        package var matched = 0
    }

    /// What a request and an operation are matched by: the method and the
    /// path — its base (`{{baseUrl}}`, a scheme and host), query and
    /// fragment left out, each parameter (`{{id}}`, `:id`, `{id}`) a `{}`.
    package static func key(method: String, url: String) -> String {
        var path = url.trimmingCharacters(in: .whitespaces)
        if path.hasPrefix("{{"), let close = path.range(of: "}}") {
            path = String(path[close.upperBound...])
        } else if let scheme = path.range(of: "://") {
            let rest = path[scheme.upperBound...]
            path = rest.firstIndex(of: "/").map { String(rest[$0...]) } ?? "/"
        }
        if let cut = path.firstIndex(where: { $0 == "?" || $0 == "#" }) { path = String(path[..<cut]) }
        let segments = path.split(separator: "/").map { segment -> String in
            let text = String(segment)
            let parameter = text.hasPrefix(":") || (text.hasPrefix("{") && text.hasSuffix("}"))
            return parameter ? "{}" : text
        }
        return method.uppercased() + " /" + segments.joined(separator: "/")
    }

    package static func plan(_ imported: APIImport, against existing: [Existing]) -> Plan {
        var plan = Plan()
        var byKey: [String: Existing] = [:]
        for request in existing where byKey[key(method: request.file.method, url: request.file.url)] == nil {
            byKey[key(method: request.file.method, url: request.file.url)] = request
        }
        var seen: Set<String> = []
        func walk(_ folder: APIImport.Folder, _ path: [String]) {
            for request in folder.requests {
                let found = key(method: request.file.method, url: request.file.url)
                guard !seen.contains(found) else { continue }
                seen.insert(found)
                if let have = byKey[found] {
                    plan.matched += 1
                    let changed = differences(document: request.file, collection: have.file)
                    if !changed.isEmpty {
                        plan.differing.append("\(found) (\(have.file.name)) — \(changed.joined(separator: ", "))")
                    }
                } else {
                    plan.added.append(Added(folders: path, request: request))
                }
            }
            for child in folder.folders { walk(child, path + [child.name]) }
        }
        walk(imported.root, [])
        plan.unmatched = existing.filter { !seen.contains(key(method: $0.file.method, url: $0.file.url)) }.map {
            "\($0.file.method) \($0.file.name)"
        }
        return plan
    }

    /// How the collection's request differs from the document's operation:
    /// the query parameters it names, its body's kind, the headers it sets.
    package static func differences(document: BruFile, collection: BruFile) -> [String] {
        func names(_ pairs: [BruPair]) -> Set<String> { Set(pairs.map { $0.key.lowercased() }) }
        var found: [String] = []
        if names(document.queryParams) != names(collection.queryParams) { found.append("query parameters") }
        if document.bodyMode != collection.bodyMode { found.append("body") }
        if !names(document.headers).subtracting(names(collection.headers)).isEmpty { found.append("headers") }
        return found
    }

    /// Writes the plan's new requests into `folder` (made, with its
    /// folder.bru, when it isn't there), each in its tag's folder after
    /// what is there; nothing there is changed. The files written.
    package static func write(_ plan: Plan, into folder: URL, named name: String) throws -> [URL] {
        let manager = FileManager.default
        func ensure(_ url: URL, name: String) throws {
            guard !manager.fileExists(atPath: url.path) else { return }
            try manager.createDirectory(at: url, withIntermediateDirectories: true)
            var meta = BruFile()
            meta.name = name
            try meta.text.write(to: url.appendingPathComponent("folder.bru"), atomically: true, encoding: .utf8)
        }
        guard !plan.added.isEmpty else { return [] }
        try ensure(folder, name: name)
        var written: [URL] = []
        for added in plan.added {
            var target = folder
            for part in added.folders {
                target = target.appendingPathComponent(APIWorkspace.fileName(part), isDirectory: true)
                try ensure(target, name: part)
            }
            let siblings = ((try? manager.contentsOfDirectory(at: target, includingPropertiesForKeys: nil)) ?? [])
                .filter { $0.pathExtension == "bru" && $0.lastPathComponent != "folder.bru" }
            let last = siblings.compactMap { (try? String(contentsOf: $0, encoding: .utf8)).flatMap { BruFile(parsing: $0).seq } }.max() ?? 0
            var file = added.request.file
            file.seq = last + 1
            let base = file.name.isEmpty ? "Request" : file.name
            let url = APIImport.unique(target.appendingPathComponent(APIWorkspace.fileName(base) + ".bru"), isFolder: false)
            try file.text.write(to: url, atomically: true, encoding: .utf8)
            written.append(url)
        }
        return written
    }

    /// What the update says, a line a thing, in the import's strip.
    package static func notes(_ plan: Plan, folder: String) -> [String] {
        var notes = [
            plan.added.isEmpty
                ? "Nothing new in the document: its \(plan.matched) operation\(plan.matched == 1 ? " is" : "s are") in the collection."
                : "\(plan.added.count) new request\(plan.added.count == 1 ? "" : "s") added to “\(folder)”; the \(plan.matched) already there left as they are."
        ]
        notes += plan.differing.map { "Differs from the document, left as it is: \($0)" }
        notes += plan.unmatched.map { "In the collection, not in the document: \($0)" }
        return notes
    }
}

extension APIWorkspace {
    /// Update from OpenAPI (API-G13): the document at `url` against the
    /// collection picked — its new operations added to the folder named
    /// after it (made if it isn't there), nothing else written; what
    /// differs said in the import's strip.
    package func updateFromOpenAPI(_ url: URL) throws -> Imported {
        let data = try Data(contentsOf: url)
        guard let document = APIImport.parseDocument(data), OpenAPIImporter.isOpenAPI(document) else {
            throw APIImport.Problem.unknown(url.lastPathComponent)
        }
        let imported = try OpenAPIImporter.make(document)
        guard let collection = collection ?? checkoutCollections.first else { throw FileError.exists("No collection") }
        let existing = collection.requests.compactMap { item -> OpenAPIUpdate.Existing? in
            (try? String(contentsOf: item.url, encoding: .utf8)).map { OpenAPIUpdate.Existing(url: item.url, file: BruFile(parsing: $0)) }
        }
        let plan = OpenAPIUpdate.plan(imported, against: existing)
        let folder = collection.root.appendingPathComponent(Self.fileName(imported.name), isDirectory: true)
        let written = try OpenAPIUpdate.write(plan, into: folder, named: imported.name)
        let notes = OpenAPIUpdate.notes(plan, folder: imported.name)
        reload()
        let updated = Imported(folder: folder, firstRequest: written.first, notes: notes)
        importNotice = ImportNotice(name: imported.name + " (an update)", summary: updated.summary)
        return updated
    }
}
