import Foundation
import WebKit

/// A page's network log, fed by WebKit's private resource-load delegate
/// (`_WKResourceLoadDelegate`, set by `-[WKWebView _setResourceLoadDelegate:]`
/// — decided, 5: private API only guarded, with a fallback). It records
/// whether or not the Web Inspector is open, needs no script in the page,
/// and gives each request's headers and a POST's body; never a response's
/// body. Where the selector is missing, the fallback records the page's
/// requests by script (`BrowserNetworkScript`: `fetch` and
/// `XMLHttpRequest` with the headers the page set, everything else by
/// resource timing) and the Network tab and `browser_network` say so;
/// with neither, `isAvailable` is false. Memory only, dropped with its page.
@MainActor
package final class BrowserNetworkRecorder: ObservableObject {
    @Published package private(set) var log = BrowserNetworkLog()
    package private(set) var isAvailable = false
    /// How this page's log is recorded, once attached.
    package enum Source: Sendable { case delegate, script }
    package private(set) var source: Source?
    /// Whether WebKit's delegate is used where it answers; false makes a
    /// new page record by script, as on a macOS without it — the fallback
    /// the scenario and the tests run.
    package static var prefersDelegate = true
    /// Whether a new page's log goes on under the last one's: the
    /// console's Preserve Log.
    package var preserves: () -> Bool = { BrowserSession.preservesLog }
    private var delegate: BrowserResourceLoadDelegate?
    private weak var scripts: WKUserContentController?

    package nonisolated static let setter = "_setResourceLoadDelegate:"
    package nonisolated static let unavailableText =
        "Network log unavailable on this macOS: WebKit's resource-load delegate isn't there. The Web Inspector's Network tab shows the page's requests."
    package nonisolated static let scriptNote =
        "Recorded by a script in the page (WebKit's resource-load delegate isn't there): fetch and XMLHttpRequest with the headers the page set; other loads by address and time only."

    package init() {}

    /// Sets the delegate on `webView` if it answers the selector, else the
    /// fallback's scripts in `scripts` (before the page's first load); false
    /// where neither can record.
    @discardableResult
    package func attach(to webView: NSObject, scripts: WKUserContentController? = nil) -> Bool {
        let selector = NSSelectorFromString(Self.setter)
        if Self.prefersDelegate, webView.responds(to: selector) {
            let delegate = BrowserResourceLoadDelegate(self)
            // WebKit holds its delegate weakly: this keeps it.
            self.delegate = delegate
            _ = webView.perform(selector, with: delegate)
            source = .delegate
            isAvailable = true
            return true
        }
        guard let scripts else {
            isAvailable = false
            return false
        }
        // The page's own event name: made here, so no page knows it before
        // its document starts.
        let event = "overterm-network-" + UUID().uuidString.replacingOccurrences(of: "-", with: "").lowercased()
        // Overterm's world first: its listener is there before the wrapper
        // says anything.
        scripts.addUserScript(
            WKUserScript(
                source: BrowserNetworkScript.worldSource(event: event), injectionTime: .atDocumentStart, forMainFrameOnly: false,
                in: BrowserNetworkScript.world))
        scripts.addUserScript(
            WKUserScript(source: BrowserNetworkScript.pageSource(event: event), injectionTime: .atDocumentStart, forMainFrameOnly: false, in: .page))
        scripts.add(BrowserNetworkScriptHandler(self), contentWorld: BrowserNetworkScript.world, name: BrowserNetworkScript.handlerName)
        self.scripts = scripts
        source = .script
        isAvailable = true
        return true
    }

    package func detach(from webView: NSObject) {
        let selector = NSSelectorFromString(Self.setter)
        if delegate != nil, webView.responds(to: selector) { _ = webView.perform(selector, with: nil) }
        delegate = nil
        scripts?.removeScriptMessageHandler(forName: BrowserNetworkScript.handlerName, contentWorld: BrowserNetworkScript.world)
        scripts = nil
    }

    package func apply(_ event: BrowserNetworkLog.Event) {
        log.apply(event, preserve: preserves())
    }

    package func clear() { log.clear() }
}

/// The delegate WebKit calls, outside the main actor (CLAUDE.md: a method
/// written in a `@MainActor` type traps when called elsewhere). It reads
/// what it needs into values at once and hands them to the main actor.
/// The selectors are WebKit's (`_WKResourceLoadDelegate.h`); each of
/// `_WKResourceLoadInfo`'s properties is read only when it answers.
package final class BrowserResourceLoadDelegate: NSObject, @unchecked Sendable {
    private weak var recorder: BrowserNetworkRecorder?

    init(_ recorder: BrowserNetworkRecorder) {
        self.recorder = recorder
    }

    @objc(webView:resourceLoad:didSendRequest:)
    func didSend(_ webView: NSObject, resourceLoad: NSObject, request: NSURLRequest) {
        let info = Self.info(resourceLoad)
        guard let url = request.url ?? info.url else { return }
        let body = request.httpBody
        let size = body?.count ?? (request.httpBodyStream != nil ? -1 : 0)
        deliver(
            .sent(
                loadID: info.id, url: url, method: request.httpMethod ?? info.method ?? "GET", kind: info.kind, mainFrame: info.mainFrame,
                headers: Self.headers(request.allHTTPHeaderFields ?? [:]), body: body, bodySize: size, fromCache: info.fromCache, at: info.time))
    }

    @objc(webView:resourceLoad:didPerformHTTPRedirection:newRequest:)
    func didRedirect(_ webView: NSObject, resourceLoad: NSObject, response: URLResponse, newRequest: NSURLRequest) {
        let info = Self.info(resourceLoad)
        let http = response as? HTTPURLResponse
        guard let to = newRequest.url else { return }
        deliver(
            .redirected(
                loadID: info.id, status: http?.statusCode ?? 0, headers: Self.headers(http?.allHeaderFields ?? [:]), to: to,
                method: newRequest.httpMethod ?? "GET", newHeaders: Self.headers(newRequest.allHTTPHeaderFields ?? [:]), at: info.time))
    }

    @objc(webView:resourceLoad:didReceiveResponse:)
    func didReceive(_ webView: NSObject, resourceLoad: NSObject, response: URLResponse) {
        let info = Self.info(resourceLoad)
        let http = response as? HTTPURLResponse
        deliver(
            .responded(
                loadID: info.id, status: http?.statusCode, headers: Self.headers(http?.allHeaderFields ?? [:]), mimeType: response.mimeType,
                fromCache: info.fromCache, at: info.time))
    }

    @objc(webView:resourceLoad:didCompleteWithError:response:)
    func didComplete(_ webView: NSObject, resourceLoad: NSObject, error: NSError?, response: URLResponse?) {
        let info = Self.info(resourceLoad)
        let http = response as? HTTPURLResponse
        deliver(
            .completed(
                loadID: info.id, error: error?.localizedDescription, status: http?.statusCode, headers: Self.headers(http?.allHeaderFields ?? [:]),
                mimeType: response?.mimeType, at: info.time))
    }

    private func deliver(_ event: BrowserNetworkLog.Event) {
        let recorder = self.recorder
        let hand: @Sendable () -> Void = { MainActor.assumeIsolated { recorder?.apply(event) } }
        if Thread.isMainThread { hand() } else { DispatchQueue.main.async(execute: hand) }
    }

    private struct Info {
        var id: UInt64 = 0
        var kind: BrowserNetworkLog.Kind = .other
        var mainFrame = false
        var fromCache = false
        var time = Date()
        var url: URL?
        var method: String?
    }

    private static func info(_ load: NSObject) -> Info {
        var info = Info()
        func read(_ key: String) -> Any? { load.responds(to: NSSelectorFromString(key)) ? load.value(forKey: key) : nil }
        info.id = (read("resourceLoadID") as? NSNumber)?.uint64Value ?? 0
        info.kind = (read("resourceType") as? NSNumber).map { BrowserNetworkLog.Kind(rawType: $0.intValue) } ?? .other
        // The main frame's own loads have no parent frame.
        info.mainFrame = load.responds(to: NSSelectorFromString("parentFrame")) && load.value(forKey: "parentFrame") == nil
        info.fromCache = (read("loadedFromCache") as? NSNumber)?.boolValue ?? false
        info.time = read("eventTimestamp") as? Date ?? Date()
        info.url = read("originalURL") as? URL
        info.method = read("originalHTTPMethod") as? String
        return info
    }

    private static func headers(_ fields: [AnyHashable: Any]) -> [BrowserNetworkLog.Header] {
        fields.compactMap { key, value in
            guard let name = key as? String else { return nil }
            return BrowserNetworkLog.Header(name, value as? String ?? "\(value)")
        }.sorted { $0.name.lowercased() < $1.name.lowercased() }
    }
}
