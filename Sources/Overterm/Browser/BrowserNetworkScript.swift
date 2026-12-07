import Foundation
import WebKit

/// The network log's fallback where WebKit's resource-load delegate is
/// missing (docs/design/browser/analysis.md, 3.2: "the wrapper plus
/// `PerformanceObserver` resource timing"). Two scripts:
///
/// - A wrapper of `fetch` and `XMLHttpRequest` in the page's own world —
///   the only world whose `fetch` the page calls. It keeps nothing: each
///   request and its end go out as a JSON string on a `CustomEvent` whose
///   name is this page's own, made fresh for each web view.
/// - A listener in a world of Overterm's own (`world`), which the page
///   cannot reach: it takes those events, adds the document and what the
///   page loaded without a script (images, stylesheets, scripts) from
///   resource timing — addresses and times, no headers — and is the only
///   one that can post to the app's handler.
///
/// What the page's world says is the page's own account of its own
/// requests: a page could forge rows in its own log, never read another's,
/// and every row is bounded and masked as the delegate's are. Pure but
/// for the handler.
package enum BrowserNetworkScript {
    @MainActor package static let world = WKContentWorld.world(name: "OvertermNetwork")
    package static let handlerName = "overtermNetwork"
    /// Set above WebKit's ids so a script's loads never meet the delegate's.
    package static let idBase: UInt64 = 1 << 62

    /// The page world's wrapper: `event` is the page's event name.
    package static func pageSource(event: String) -> String {
        """
        (() => {
          if (window.__overtermNetwork) return;
          Object.defineProperty(window, '__overtermNetwork', { value: true });
          const name = \(quoted(event));
          const doc = document, dispatch = EventTarget.prototype.dispatchEvent, Custom = window.CustomEvent;
          const stringify = JSON.stringify, limit = \(BrowserNetworkLog.bodyLimit);
          const key = Math.floor(Math.random() * 1073741824) * 1048576;
          let next = 0;
          const say = (message) => { try { dispatch.call(doc, new Custom(name, { detail: stringify(message) })); } catch (e) {} };
          const now = () => performance.timeOrigin + performance.now();
          const absolute = (url) => { try { return new URL(String(url), location.href).href; } catch (e) { return String(url); } };
          const body = (value) => {
            if (value == null) return { size: 0 };
            if (typeof value === 'string') return { body: value.slice(0, limit), size: value.length };
            if (value instanceof URLSearchParams) { const text = value.toString(); return { body: text.slice(0, limit), size: text.length }; }
            if (value instanceof Blob) return { size: value.size };
            if (value instanceof ArrayBuffer || ArrayBuffer.isView(value)) return { size: value.byteLength };
            return { size: -1 };
          };
          const pairs = (headers) => {
            const out = [];
            try { new Headers(headers || {}).forEach((value, key) => out.push([key, value])); } catch (e) {}
            return out;
          };
          const main = window === window.top;
          const original = window.fetch;
          if (original) {
            window.fetch = function (input, init) {
              const id = key + (++next);
              try {
                const request = input instanceof Request ? input : null;
                const sent = body(init && 'body' in init ? init.body : null);
                const headers = pairs(init && init.headers ? init.headers : request ? request.headers : null);
                say({ t: 'sent', id, url: absolute(request ? request.url : input), method: String((init && init.method) || (request && request.method) || 'GET').toUpperCase(),
                      kind: 'fetch', main, headers, body: sent.body, size: sent.size, at: now() });
              } catch (e) {}
              return original.apply(this, arguments).then((response) => {
                say({ t: 'done', id, status: response.status, headers: pairs(response.headers), mime: (response.headers.get('content-type') || '').split(';')[0] || null, at: now() });
                return response;
              }, (error) => {
                say({ t: 'done', id, error: String((error && error.message) || error || 'failed'), at: now() });
                throw error;
              });
            };
          }
          const XHR = window.XMLHttpRequest;
          if (XHR) {
            const open = XHR.prototype.open, send = XHR.prototype.send, set = XHR.prototype.setRequestHeader;
            const requests = new WeakMap();
            XHR.prototype.open = function (method, url) {
              requests.set(this, { method: String(method || 'GET').toUpperCase(), url: absolute(url), headers: [] });
              return open.apply(this, arguments);
            };
            XHR.prototype.setRequestHeader = function (header, value) {
              const request = requests.get(this);
              if (request) request.headers.push([String(header), String(value)]);
              return set.apply(this, arguments);
            };
            XHR.prototype.send = function (value) {
              const request = requests.get(this);
              if (request) {
                const id = key + (++next), xhr = this;
                const sent = body(value);
                say({ t: 'sent', id, url: request.url, method: request.method, kind: 'xhr', main, headers: request.headers, body: sent.body, size: sent.size, at: now() });
                let ended = false;
                const end = (error) => {
                  if (ended) return;
                  ended = true;
                  const headers = [];
                  (xhr.getAllResponseHeaders() || '').trim().split(/[\\r\\n]+/).forEach((line) => {
                    const at = line.indexOf(':');
                    if (at > 0) headers.push([line.slice(0, at).trim(), line.slice(at + 1).trim()]);
                  });
                  say({ t: 'done', id, status: error ? null : xhr.status, headers, mime: ((xhr.getResponseHeader('content-type') || '').split(';')[0]) || null, error, at: now() });
                };
                xhr.addEventListener('load', () => end(null));
                xhr.addEventListener('error', () => end('failed'));
                xhr.addEventListener('abort', () => end('cancelled'));
                xhr.addEventListener('timeout', () => end('timed out'));
              }
              return send.apply(this, arguments);
            };
          }
        })();
        """
    }

    /// Overterm's world: the listener, the document and resource timing.
    package static func worldSource(event: String) -> String {
        """
        (() => {
          const post = (message) => { try { window.webkit.messageHandlers.\(handlerName).postMessage(message); } catch (e) {} };
          document.addEventListener(\(quoted(event)), (event) => {
            if (typeof event.detail !== 'string' || event.detail.length > \(BrowserNetworkLog.bodyLimit * 2)) return;
            try { post(JSON.parse(event.detail)); } catch (e) {}
          }, true);
          const main = window === window.top;
          const key = Math.floor(Math.random() * 1073741824) * 1048576;
          let next = 0;
          const documentID = key + (++next);
          const at = (ms) => performance.timeOrigin + ms;
          post({ t: 'sent', id: documentID, url: location.href, method: 'GET', kind: 'document', main, headers: [], size: 0, at: at(0) });
          const finish = () => {
            const entry = performance.getEntriesByType('navigation')[0];
            const status = entry && typeof entry.responseStatus === 'number' && entry.responseStatus > 0 ? entry.responseStatus : null;
            post({ t: 'done', id: documentID, status, headers: [], at: at(entry ? entry.responseEnd : performance.now()) });
          };
          if (document.readyState === 'complete') finish(); else window.addEventListener('load', finish, { once: true });
          const kinds = { img: 'image', image: 'image', link: 'stylesheet', css: 'stylesheet', script: 'script', audio: 'media', video: 'media', beacon: 'beacon', font: 'font' };
          try {
            new PerformanceObserver((list) => {
              for (const entry of list.getEntries()) {
                if (entry.initiatorType === 'fetch' || entry.initiatorType === 'xmlhttprequest') continue;
                const id = key + (++next);
                const status = typeof entry.responseStatus === 'number' && entry.responseStatus > 0 ? entry.responseStatus : null;
                post({ t: 'sent', id, url: entry.name, method: 'GET', kind: kinds[entry.initiatorType] || 'other', main, headers: [], size: 0, at: at(entry.startTime) });
                post({ t: 'done', id, status, headers: [], at: at(entry.responseEnd || entry.startTime) });
              }
            }).observe({ type: 'resource', buffered: true });
          } catch (e) {}
        })();
        """
    }

    /// A message from `worldSource` as the log's event; nil for anything
    /// else. Every field is checked: the page's world made most of them.
    package static func event(from message: Any) -> BrowserNetworkLog.Event? {
        guard let body = message as? [String: Any], let type = body["t"] as? String, let raw = (body["id"] as? NSNumber)?.doubleValue,
            raw >= 0, raw < 9_007_199_254_740_992
        else { return nil }
        let loadID = idBase | UInt64(raw)
        let at = (body["at"] as? NSNumber).map { Date(timeIntervalSince1970: $0.doubleValue / 1000) } ?? Date()
        let headers = Self.headers(body["headers"])
        switch type {
        case "sent":
            guard let address = body["url"] as? String, address.count <= 64 * 1024, let url = URL(string: address) else { return nil }
            let method = String((body["method"] as? String ?? "GET").prefix(32))
            let kind = (body["kind"] as? String).flatMap(BrowserNetworkLog.Kind.init(rawValue:)) ?? .other
            let text = (body["body"] as? String).map { String($0.prefix(BrowserNetworkLog.bodyLimit)) }
            let size = (body["size"] as? NSNumber)?.intValue ?? 0
            return .sent(
                loadID: loadID, url: url, method: method, kind: kind, mainFrame: body["main"] as? Bool ?? false, headers: headers,
                body: text.flatMap { $0.isEmpty ? nil : Data($0.utf8) }, bodySize: max(size, -1), fromCache: false, at: at)
        case "done":
            let status = (body["status"] as? NSNumber)?.intValue
            let mime = (body["mime"] as? String).map { String($0.prefix(200)) }
            let error = (body["error"] as? String).map { String($0.prefix(500)) }
            return .completed(loadID: loadID, error: error, status: status.flatMap { $0 > 0 ? $0 : nil }, headers: headers, mimeType: mime, at: at)
        default:
            return nil
        }
    }

    private static func headers(_ value: Any?) -> [BrowserNetworkLog.Header] {
        guard let pairs = value as? [[Any]] else { return [] }
        return pairs.prefix(200).compactMap { pair in
            guard pair.count == 2, let name = pair[0] as? String, let value = pair[1] as? String else { return nil }
            return BrowserNetworkLog.Header(String(name.prefix(256)), String(value.prefix(8192)))
        }.sorted { $0.name.lowercased() < $1.name.lowercased() }
    }

    private static func quoted(_ text: String) -> String {
        let data = try? JSONSerialization.data(withJSONObject: [text])
        return data.flatMap { String(data: $0, encoding: .utf8) }.map { String($0.dropFirst().dropLast()) } ?? "''"
    }
}

/// The handler the world's script posts to: WebKit calls it on the main
/// thread, as the console's handler is called.
@MainActor
package final class BrowserNetworkScriptHandler: NSObject, WKScriptMessageHandler {
    private weak var recorder: BrowserNetworkRecorder?

    init(_ recorder: BrowserNetworkRecorder) { self.recorder = recorder }

    package func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        guard let event = BrowserNetworkScript.event(from: message.body) else { return }
        recorder?.apply(event)
    }
}
