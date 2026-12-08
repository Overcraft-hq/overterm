import Foundation

/// A Bruno collection on disk: a folder with `bruno.json`, its requests
/// (`*.bru`) in folders of their own (`folder.bru` naming and ordering
/// one), `collection.bru` for what every request shares, and
/// `environments/*.bru`.
package struct BrunoCollection: Equatable, Sendable {
    package let root: URL
    package let name: String
    /// Folder names `bruno.json` says to skip, beside the usual ones.
    package let ignore: Set<String>
    /// The collection itself as a folder: its requests and folders.
    package var tree: APIItem
    package var environments: [APIEnvironmentRef]
    /// `scripts.flow` in bruno.json: "sandwich" (the default) runs the
    /// collection's script around the folder's around the request's.
    package var scriptFlow: String

    package static let configName = "bruno.json"

    /// My Requests: Overterm's own, not the checkout's (APIWorkspace).
    package var isPersonal = false
    /// bruno.json's `protobuf`: the .proto files gRPC requests read, and the
    /// folders their imports are found in — relative to the root.
    package var protoFiles: [String] = []
    package var protoImportPaths: [String] = []
    /// bruno.json's `clientCertificates`, when `enabled`: mTLS identities by
    /// domain, as Bruno keeps them — paths only; Overterm never writes them.
    package var clientCertificates: [BrunoClientCertificate] = []

    /// Reads the collection at `root`; nil when it has no bruno.json.
    package static func load(_ root: URL) -> BrunoCollection? {
        let config = root.appendingPathComponent(configName)
        guard let data = try? Data(contentsOf: config) else { return nil }
        let json = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] ?? [:]
        let ignore = Set((json["ignore"] as? [String]) ?? []).union(["node_modules", ".git"])
        let name = json["name"] as? String ?? root.lastPathComponent
        let flow = ((json["scripts"] as? [String: Any])?["flow"] as? String) ?? "sandwich"
        let tree = folder(root, root: root, ignore: ignore, name: name)
        let environments = environmentFiles(root)
        var collection = BrunoCollection(root: root, name: name, ignore: ignore, tree: tree, environments: environments, scriptFlow: flow)
        let protobuf = json["protobuf"] as? [String: Any] ?? [:]
        collection.protoFiles = (protobuf["protoFiles"] as? [[String: Any]] ?? []).compactMap { $0["path"] as? String }
        collection.protoImportPaths = (protobuf["importPaths"] as? [[String: Any]] ?? []).filter { $0["enabled"] as? Bool != false }
            .compactMap { $0["path"] as? String }
        collection.clientCertificates = BrunoClientCertificate.list(json["clientCertificates"])
        return collection
    }

    /// The collections under `checkout`: bruno.json at most `depth` folders
    /// down, never inside another collection, node_modules or a dot folder.
    /// Six down: a monorepo's docs app keeps one at frontend/apps/docs/api/bruno.
    package static func find(in checkout: URL, depth: Int = 6) -> [URL] {
        var found: [URL] = []
        func walk(_ folder: URL, _ level: Int) {
            if FileManager.default.fileExists(atPath: folder.appendingPathComponent(configName).path) {
                found.append(folder)
                return
            }
            guard level < depth,
                let children = try? FileManager.default.contentsOfDirectory(
                    at: folder, includingPropertiesForKeys: [.isDirectoryKey], options: [.skipsHiddenFiles])
            else { return }
            for child in children.sorted(by: { $0.lastPathComponent < $1.lastPathComponent })
            where (try? child.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true
                && !skipped.contains(child.lastPathComponent)
            {
                walk(child, level + 1)
                if found.count >= 20 { return }
            }
        }
        walk(checkout.standardizedFileURL, 0)
        return found
    }

    /// Dependencies, builds and caches: never a collection, often huge.
    package static let skipped: Set<String> = [
        "node_modules", "build", "dist", "target", "vendor", "Pods", "DerivedData", "coverage", "out", "tmp", "venv", "__pycache__",
    ]

    // MARK: The tree

    private static func folder(_ url: URL, root: URL, ignore: Set<String>, name: String? = nil) -> APIItem {
        let isRoot = url.standardizedFileURL == root.standardizedFileURL
        let folderFile = isRoot ? "collection.bru" : "folder.bru"
        let meta = (try? String(contentsOf: url.appendingPathComponent(folderFile), encoding: .utf8)).map(BruFile.init(parsing:))
        var folders: [APIItem] = []
        var requests: [APIItem] = []
        let children =
            (try? FileManager.default.contentsOfDirectory(
                at: url, includingPropertiesForKeys: [.isDirectoryKey], options: [.skipsHiddenFiles])) ?? []
        for child in children {
            let childName = child.lastPathComponent
            if (try? child.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true {
                guard !ignore.contains(childName), !(isRoot && childName == "environments") else { continue }
                folders.append(folder(child, root: root, ignore: ignore))
            } else if child.pathExtension == "bru", childName != "folder.bru", childName != "collection.bru" {
                guard let text = try? String(contentsOf: child, encoding: .utf8) else { continue }
                let file = BruFile(parsing: text)
                guard file.isRequest else { continue }
                requests.append(
                    APIItem(
                        url: child, name: file.name.isEmpty ? child.deletingPathExtension().lastPathComponent : file.name,
                        method: file.isGRPC ? "GRPC" : file.isWebSocket ? "WS" : file.method, seq: file.seq, children: nil, hasDocs: file.docs?.isEmpty == false))
            }
        }
        // Bruno's sidebar: folders first, each list by seq, then name.
        let ordered = sorted(folders) + sorted(requests)
        let title = meta.map(\.name).flatMap { $0.isEmpty ? nil : $0 } ?? name ?? url.lastPathComponent
        return APIItem(url: url, name: title, method: nil, seq: meta?.seq, children: ordered, hasDocs: meta?.docs?.isEmpty == false)
    }

    /// The tree's order of one list: by seq, then name.
    package static func sorted(_ items: [APIItem]) -> [APIItem] {
        items.sorted {
            switch ($0.seq, $1.seq) {
            case let (a?, b?) where a != b: a < b
            case (_?, nil): true
            case (nil, _?): false
            default: $0.name.localizedStandardCompare($1.name) == .orderedAscending
            }
        }
    }

    private static func environmentFiles(_ root: URL) -> [APIEnvironmentRef] {
        let folder = root.appendingPathComponent("environments", isDirectory: true)
        let files = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? []
        return
            files
            .filter { $0.pathExtension == "bru" }
            .map { APIEnvironmentRef(name: $0.deletingPathExtension().lastPathComponent, url: $0) }
            .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    // MARK: Lookups

    /// Every request, in the order the runner takes them: depth first, as listed.
    package var requests: [APIItem] { tree.allRequests }

    package func item(at url: URL) -> APIItem? { tree.find(url.standardizedFileURL) }

    /// The folders from the collection down to the one holding `url`,
    /// outermost first, the collection's own folder not among them.
    package func folders(containing url: URL) -> [URL] {
        let rootPath = root.standardizedFileURL.path
        var folders: [URL] = []
        var folder = url.standardizedFileURL.deletingLastPathComponent()
        // Bounded, and stopped at the root: never a walk up past "/".
        for _ in 0..<64 {
            guard folder.path.hasPrefix(rootPath + "/"), folder.pathComponents.count > 1 else { break }
            folders.insert(folder, at: 0)
            folder = folder.deletingLastPathComponent()
        }
        return folders
    }

    /// `collection.bru`, if it has one.
    package var collectionFile: BruFile? {
        (try? String(contentsOf: root.appendingPathComponent("collection.bru"), encoding: .utf8)).map(BruFile.init(parsing:))
    }

    package static func folderFile(_ folder: URL) -> BruFile? {
        (try? String(contentsOf: folder.appendingPathComponent("folder.bru"), encoding: .utf8)).map(BruFile.init(parsing:))
    }

    /// The `.env` beside bruno.json, which `{{process.env.NAME}}` reads first.
    package var dotEnv: [String: String] {
        (try? String(contentsOf: root.appendingPathComponent(".env"), encoding: .utf8)).map(DotEnv.parse) ?? [:]
    }
}

/// One of bruno.json's `clientCertificates.certs`: the identity a request
/// to `domain` presents — a PEM certificate and key (`type: cert`) or a
/// PKCS#12 bundle (`pfx`), by paths relative to the collection's root.
/// `passphrase` is as written, usually `{{a secret}}`: the value is the
/// environment's secret, in the keychain, never in the file.
package struct BrunoClientCertificate: Equatable, Sendable {
    package var domain: String
    package var type: String
    package var certFilePath = ""
    package var keyFilePath = ""
    package var pfxFilePath = ""
    package var passphrase = ""

    package init(domain: String, type: String, certFilePath: String = "", keyFilePath: String = "", pfxFilePath: String = "", passphrase: String = "") {
        self.domain = domain
        self.type = type
        self.certFilePath = certFilePath
        self.keyFilePath = keyFilePath
        self.pfxFilePath = pfxFilePath
        self.passphrase = passphrase
    }

    package var isPKCS12: Bool { type.lowercased() == "pfx" }

    /// `{"enabled": true, "certs": [...]}` read as Bruno reads it; none when
    /// switched off or not there.
    package static func list(_ value: Any?) -> [BrunoClientCertificate] {
        guard let config = value as? [String: Any], config["enabled"] as? Bool != false else { return [] }
        return (config["certs"] as? [[String: Any]] ?? []).compactMap { entry in
            guard let domain = entry["domain"] as? String, !domain.trimmingCharacters(in: .whitespaces).isEmpty else { return nil }
            return BrunoClientCertificate(
                domain: domain, type: entry["type"] as? String ?? "cert", certFilePath: entry["certFilePath"] as? String ?? "",
                keyFilePath: entry["keyFilePath"] as? String ?? "", pfxFilePath: entry["pfxFilePath"] as? String ?? "",
                passphrase: entry["passphrase"] as? String ?? "")
        }
    }

    /// Whether it is for `host` (with `port`): Bruno's domain, `*` any run
    /// of characters, against the host or host:port — the whole of it.
    package func matches(host: String, port: Int, domain written: String? = nil) -> Bool {
        let pattern = (written ?? domain).trimmingCharacters(in: .whitespaces).lowercased()
        guard !pattern.isEmpty else { return false }
        let expression = "^" + NSRegularExpression.escapedPattern(for: pattern).replacingOccurrences(of: "\\*", with: ".*") + "$"
        guard let regex = try? NSRegularExpression(pattern: expression) else { return false }
        return [host.lowercased(), "\(host.lowercased()):\(port)"].contains { candidate in
            regex.firstMatch(in: candidate, range: NSRange(candidate.startIndex..., in: candidate)) != nil
        }
    }
}

/// A folder or a request in a collection's tree.
package struct APIItem: Identifiable, Equatable, Hashable, Sendable {
    package let url: URL
    package var name: String
    /// A request's method, upper case; nil for a folder.
    package var method: String?
    package var seq: Int?
    /// A folder's contents; nil for a request.
    package var children: [APIItem]?
    /// Its `docs` block (a folder's, in folder.bru) says something.
    package var hasDocs = false

    package init(url: URL, name: String, method: String? = nil, seq: Int? = nil, children: [APIItem]? = nil, hasDocs: Bool = false) {
        self.url = url
        self.name = name
        self.method = method
        self.seq = seq
        self.children = children
        self.hasDocs = hasDocs
    }

    package var id: String { url.path }
    package var isFolder: Bool { children != nil }

    package var allRequests: [APIItem] {
        guard let children else { return [self] }
        return children.flatMap(\.allRequests)
    }

    package func find(_ target: URL) -> APIItem? {
        if url.standardizedFileURL == target { return self }
        for child in children ?? [] {
            if let found = child.find(target) { return found }
        }
        return nil
    }

    /// Requests whose name or path holds `query`, folders kept around them.
    package func filtered(_ query: String) -> APIItem? {
        guard !query.isEmpty else { return self }
        guard let children else {
            return name.localizedCaseInsensitiveContains(query) || url.lastPathComponent.localizedCaseInsensitiveContains(query) ? self : nil
        }
        let kept = children.compactMap { $0.filtered(query) }
        if kept.isEmpty && !name.localizedCaseInsensitiveContains(query) { return nil }
        var copy = self
        copy.children = kept.isEmpty ? children : kept
        return copy
    }
}

package struct APIEnvironmentRef: Identifiable, Equatable, Hashable, Sendable {
    package let name: String
    package let url: URL
    package var id: String { url.path }
}

/// `.env`: `NAME=value` lines, `export` allowed, `#` comments, quotes taken off.
package enum DotEnv {
    package static func parse(_ text: String) -> [String: String] {
        var values: [String: String] = [:]
        for raw in text.components(separatedBy: .newlines) {
            var line = raw.trimmingCharacters(in: .whitespaces)
            guard !line.isEmpty, !line.hasPrefix("#") else { continue }
            if line.hasPrefix("export ") { line = String(line.dropFirst(7)).trimmingCharacters(in: .whitespaces) }
            guard let equals = line.firstIndex(of: "=") else { continue }
            let key = line[..<equals].trimmingCharacters(in: .whitespaces)
            var value = line[line.index(after: equals)...].trimmingCharacters(in: .whitespaces)
            if let quote = value.first, quote == "\"" || quote == "'", value.count >= 2, value.last == quote {
                value = String(value.dropFirst().dropLast())
                if quote == "\"" { value = value.replacingOccurrences(of: "\\n", with: "\n") }
            } else if let comment = value.range(of: " #") {
                value = value[..<comment.lowerBound].trimmingCharacters(in: .whitespaces)
            }
            guard !key.isEmpty else { continue }
            values[key] = value
        }
        return values
    }
}
