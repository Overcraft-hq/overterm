import Foundation

/// A page's network log (Stage 6 of docs/design/browser/analysis.md): the
/// requests its page made, as WebKit's resource-load delegate reported them
/// (`BrowserNetworkRecorder`). Memory only, capped at `limit` requests a
/// page, dropped with the page — never in the session file, never in a log.
/// The person sees it whole; an agent reads it through
/// `BrowserNetworkText.agentList`, credentials masked, bodies never. Pure.
package struct BrowserNetworkLog: Equatable, Sendable {
    package struct Header: Equatable, Sendable {
        package let name: String
        package let value: String

        package init(_ name: String, _ value: String) {
            self.name = name
            self.value = value
        }
    }

    /// What a request was for, as WebKit's `_WKResourceLoadInfo.resourceType`
    /// says it (its raw values read on macOS 27.2: 3 a document, 4 an image,
    /// 5 a `fetch`, 10 a script, 11 a stylesheet, 12 an XMLHttpRequest).
    package enum Kind: String, CaseIterable, Sendable {
        case manifest, beacon, cspReport = "csp-report", document, image, fetch, font, media, object, ping, script, stylesheet, xhr, xslt, other

        package init(rawType: Int) {
            let order: [Kind] = [.manifest, .beacon, .cspReport, .document, .image, .fetch, .font, .media, .object, .ping, .script, .stylesheet, .xhr, .xslt]
            self = order.indices.contains(rawType) ? order[rawType] : .other
        }
    }

    package struct Request: Identifiable, Equatable, Sendable {
        /// Its place in this log, in the order the page sent them.
        package let id: Int
        /// WebKit's id for the load; a redirect's next request keeps it.
        package let loadID: UInt64
        package let url: URL
        package let method: String
        package let kind: Kind
        package let mainFrame: Bool
        package let requestHeaders: [Header]
        /// The request's body, up to `bodyLimit` bytes — for the person's
        /// detail and Copy as cURL; never handed to an agent.
        package internal(set) var body: Data?
        /// The body's whole size: 0 without one, -1 sent as a stream WebKit
        /// doesn't show.
        package let bodySize: Int
        package internal(set) var status: Int?
        package internal(set) var responseHeaders: [Header] = []
        package internal(set) var mimeType: String?
        /// The load's error, as WebKit said it: no response, or one cut off.
        package internal(set) var error: String?
        package internal(set) var fromCache: Bool
        package let started: Date
        package internal(set) var responded: Date?
        package internal(set) var finished: Date?
        /// Where a redirect sent it: the next request is its own row.
        package internal(set) var redirectedTo: URL?

        package var isFinished: Bool { finished != nil }
        /// What the strip counts: a load that failed, or a 4xx or 5xx.
        package var isFailed: Bool { error != nil || (status ?? 0) >= 400 }
        /// From the request to the end of its response.
        package var duration: TimeInterval? { finished.map { $0.timeIntervalSince(started) } }

        package init(
            id: Int, loadID: UInt64, url: URL, method: String, kind: Kind, mainFrame: Bool = false, requestHeaders: [Header] = [], body: Data? = nil,
            bodySize: Int = 0, fromCache: Bool = false, started: Date
        ) {
            self.id = id
            self.loadID = loadID
            self.url = url
            self.method = method
            self.kind = kind
            self.mainFrame = mainFrame
            self.requestHeaders = requestHeaders
            self.body = body
            self.bodySize = bodySize
            self.fromCache = fromCache
            self.started = started
        }

        /// One of its headers, by name (case aside).
        package func requestHeader(_ name: String) -> String? {
            requestHeaders.first { $0.name.caseInsensitiveCompare(name) == .orderedSame }?.value
        }
    }

    /// What the delegate reports, as values (`BrowserNetworkRecorder`).
    package enum Event: Equatable, Sendable {
        case sent(
            loadID: UInt64, url: URL, method: String, kind: Kind, mainFrame: Bool, headers: [Header], body: Data?, bodySize: Int, fromCache: Bool,
            at: Date)
        case redirected(loadID: UInt64, status: Int, headers: [Header], to: URL, method: String, newHeaders: [Header], at: Date)
        case responded(loadID: UInt64, status: Int?, headers: [Header], mimeType: String?, fromCache: Bool, at: Date)
        case completed(loadID: UInt64, error: String?, status: Int?, headers: [Header], mimeType: String?, at: Date)
    }

    /// Requests kept a page: Section 7.2's cap.
    package static let limit = 1_000
    /// A request body kept for the detail, at most.
    package static let bodyLimit = 64 * 1024
    /// Every body of the log together, at most: older ones let go first.
    package static let bodyBudget = 2 * 1024 * 1024

    package private(set) var requests: [Request] = []
    /// How many the cap let go since the page's log began.
    package private(set) var dropped = 0
    private var nextID = 0
    private var bodyBytes = 0

    package init() {}

    package var failedCount: Int { requests.count { $0.isFailed } }

    /// `event` into the log. A main-frame document starts a new page's
    /// log unless `preserve` (Preserve Log, the console's).
    package mutating func apply(_ event: Event, preserve: Bool = false) {
        switch event {
        case .sent(let loadID, let url, let method, let kind, let mainFrame, let headers, let body, let bodySize, let fromCache, let at):
            if kind == .document, mainFrame, !preserve { clear() }
            append(
                loadID: loadID, url: url, method: method, kind: kind, mainFrame: mainFrame, headers: headers, body: body, bodySize: bodySize,
                fromCache: fromCache, at: at)
        case .redirected(let loadID, let status, let headers, let to, let method, let newHeaders, let at):
            guard let index = openIndex(loadID) else { return }
            let first = requests[index]
            requests[index].status = status
            requests[index].responseHeaders = headers
            requests[index].responded = requests[index].responded ?? at
            requests[index].finished = at
            requests[index].redirectedTo = to
            // A 307/308 sends the body again; any other redirect drops it.
            let keepsBody = status == 307 || status == 308
            append(
                loadID: loadID, url: to, method: method, kind: first.kind, mainFrame: first.mainFrame, headers: newHeaders,
                body: keepsBody ? first.body : nil, bodySize: keepsBody ? first.bodySize : 0, fromCache: false, at: at)
        case .responded(let loadID, let status, let headers, let mimeType, let fromCache, let at):
            guard let index = openIndex(loadID) else { return }
            requests[index].status = status
            requests[index].responseHeaders = headers
            requests[index].mimeType = mimeType
            requests[index].fromCache = requests[index].fromCache || fromCache
            requests[index].responded = at
        case .completed(let loadID, let error, let status, let headers, let mimeType, let at):
            guard let index = openIndex(loadID) else { return }
            if let status, requests[index].status == nil { requests[index].status = status }
            if !headers.isEmpty, requests[index].responseHeaders.isEmpty { requests[index].responseHeaders = headers }
            if requests[index].mimeType == nil { requests[index].mimeType = mimeType }
            requests[index].error = error
            requests[index].finished = at
        }
    }

    package mutating func clear() {
        requests = []
        dropped = 0
        bodyBytes = 0
    }

    /// The load's request still going: its newest row not yet finished.
    private func openIndex(_ loadID: UInt64) -> Int? {
        requests.lastIndex { $0.loadID == loadID && $0.finished == nil }
    }

    private mutating func append(
        loadID: UInt64, url: URL, method: String, kind: Kind, mainFrame: Bool, headers: [Header], body: Data?, bodySize: Int, fromCache: Bool, at: Date
    ) {
        nextID += 1
        let kept = body.map { $0.count > Self.bodyLimit ? $0.prefix(Self.bodyLimit) : $0 }
        requests.append(
            Request(
                id: nextID, loadID: loadID, url: url, method: method.uppercased(), kind: kind, mainFrame: mainFrame, requestHeaders: headers, body: kept,
                bodySize: bodySize, fromCache: fromCache, started: at))
        bodyBytes += kept?.count ?? 0
        // Older bodies first, past the budget: the rows stay.
        var index = 0
        while bodyBytes > Self.bodyBudget, index < requests.count - 1 {
            if let gone = requests[index].body {
                bodyBytes -= gone.count
                requests[index].body = nil
            }
            index += 1
        }
        while requests.count > Self.limit { evictOne() }
    }

    /// Past the cap, the oldest request that finished well goes first;
    /// failed ones outlive them (they are what the log is read for), then
    /// the oldest of all.
    private mutating func evictOne() {
        let index = requests.firstIndex { $0.isFinished && !$0.isFailed } ?? requests.firstIndex { $0.isFinished } ?? 0
        bodyBytes -= requests[index].body?.count ?? 0
        requests.remove(at: index)
        dropped += 1
    }

    /// The failed ones first, then the rest, each in the order sent.
    package static func failedFirst(_ requests: [Request]) -> [Request] {
        requests.filter(\.isFailed) + requests.filter { !$0.isFailed }
    }
}

/// What the Network tab shows: the requests whose address, method, status
/// or type says the text typed (case aside), and only the failed ones when
/// that chip is on. Pure.
package struct BrowserNetworkFilter: Equatable, Sendable {
    package var text = ""
    package var failedOnly = false

    package init(text: String = "", failedOnly: Bool = false) {
        self.text = text
        self.failedOnly = failedOnly
    }

    package func passes(_ request: BrowserNetworkLog.Request) -> Bool {
        if failedOnly, !request.isFailed { return false }
        let needle = text.trimmingCharacters(in: .whitespaces)
        guard !needle.isEmpty else { return true }
        let said = [request.url.absoluteString, request.method, request.status.map(String.init) ?? "", request.kind.rawValue, request.error ?? ""]
        return said.contains { $0.localizedCaseInsensitiveContains(needle) }
    }

    package func shown(_ log: BrowserNetworkLog) -> [BrowserNetworkLog.Request] { log.requests.filter(passes) }
}
