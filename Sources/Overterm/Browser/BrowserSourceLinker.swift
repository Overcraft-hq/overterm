import Foundation

/// Follows a stack frame to a file of the tab's checkout by
/// `BrowserSourceLink`'s rule: the script read (a page on this machine
/// only), its source map if it has one inline or on the same origin, then
/// the source found in the checkout. What it can't place is said, and the
/// Web Inspector's Sources is the way there.
package enum BrowserSourceLinker {
    package enum Outcome: Equatable, Sendable {
        /// The file, its 1-based line and column; `mapped`: through a source map.
        case file(URL, line: Int, column: Int, mapped: Bool)
        /// Not placed in the checkout: why, for the Web Inspector's Sources.
        case inspector(String)
    }

    /// Reads a script or a map: nil when it can't, or past `byteLimit`.
    package typealias Fetch = @Sendable (URL) async -> Data?

    /// The most a script is read to.
    package static let byteLimit = 16 * 1024 * 1024

    package static func resolve(
        _ frame: BrowserSourceLink.Frame, root: URL?, sourceMapHeader: String? = nil, fetch: Fetch = BrowserSourceLinker.fetch
    ) async -> Outcome {
        guard let root else { return .inspector("This tab has no checkout to look in.") }
        guard BrowserSourceLink.isFetchable(frame.url) else {
            return .inspector("\(frame.url.host ?? "The page") isn't served from this Mac, so its scripts aren't read.")
        }
        // The script: a file inside the checkout, or what this machine's server sends.
        let scriptFile: URL?
        let script: Data?
        if frame.url.isFileURL {
            scriptFile = BrowserSourceLink.resolve([frame.url.path], root: root)
            script = scriptFile.flatMap { try? Data(contentsOf: $0) }.flatMap { $0.count <= byteLimit ? $0 : nil }
            guard script != nil else { return .inspector("\(frame.url.lastPathComponent) isn't a file in this checkout.") }
        } else {
            scriptFile = nil
            script = await fetch(frame.url)
            guard script != nil else { return .inspector("\(frame.url.lastPathComponent) couldn't be read from its server.") }
        }
        let text = script.map { String(decoding: $0, as: UTF8.self) } ?? ""
        guard let reference = sourceMapHeader ?? BrowserSourceLink.sourceMappingURL(in: text) else {
            // No map: the script is the source.
            let candidates = scriptFile.map { [$0.path] } ?? BrowserSourceLink.servedCandidates(frame.url.path)
            guard let file = BrowserSourceLink.resolve(candidates, root: root) else {
                return .inspector("\(frame.url.lastPathComponent) has no source map and isn't a file in this checkout.")
            }
            return .file(file, line: frame.line, column: frame.column ?? 1, mapped: false)
        }
        guard let place = BrowserSourceLink.mapPlace(reference, script: frame.url) else {
            return .inspector("\(frame.url.lastPathComponent)'s source map is on another origin, so it isn't read.")
        }
        let mapData: Data?
        let mapURL: URL
        switch place {
        case .inline(let data):
            mapData = data
            mapURL = frame.url
        case .remote(let url):
            mapURL = url
            if url.isFileURL {
                mapData = BrowserSourceLink.resolve([url.path], root: root).flatMap { try? Data(contentsOf: $0) }
            } else {
                mapData = await fetch(url)
            }
        }
        guard let mapData, let map = BrowserSourceMap(json: mapData) else {
            return .inspector("\(frame.url.lastPathComponent)'s source map couldn't be read.")
        }
        guard let original = map.original(line: frame.line, column: frame.column) else {
            return .inspector("\(frame.url.lastPathComponent)'s source map says nothing of line \(frame.line).")
        }
        let candidates = BrowserSourceLink.candidates(for: original.source, relativeTo: mapURL)
        guard let file = BrowserSourceLink.resolve(candidates, root: root) else {
            return .inspector("The source map names \(original.source), which isn't a file in this checkout.")
        }
        return .file(file, line: original.line, column: original.column, mapped: true)
    }

    /// A script or a map from this machine's server: no cookies, no cache,
    /// three seconds, `byteLimit` at most.
    package static let fetch: Fetch = { url in
        let configuration = URLSessionConfiguration.ephemeral
        configuration.httpShouldSetCookies = false
        configuration.httpCookieAcceptPolicy = .never
        configuration.requestCachePolicy = .reloadIgnoringLocalCacheData
        configuration.timeoutIntervalForRequest = 3
        configuration.timeoutIntervalForResource = 5
        let session = URLSession(configuration: configuration)
        defer { session.finishTasksAndInvalidate() }
        guard let (data, response) = try? await session.data(from: url), (response as? HTTPURLResponse)?.statusCode ?? 200 < 400,
            data.count <= byteLimit
        else { return nil }
        return data
    }
}
