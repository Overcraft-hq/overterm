import AppKit
import UserNotifications
import WebKit

/// The site permissions' decisions (`BrowserSitePermissions.Book`), kept in
/// `AppEnvironment.browserSitePermissionsFile` — every profile's, 0600, an
/// isolated run's own. Changed only by the person: the site menu, Settings,
/// or their answer to a page's question.
@MainActor
package final class BrowserSitePermissionStore: ObservableObject {
    package static let shared = BrowserSitePermissionStore(file: AppEnvironment.browserSitePermissionsFile)

    @Published package private(set) var book: BrowserSitePermissions.Book
    package let file: URL

    package init(file: URL) {
        self.file = file
        book = Self.load(file) ?? BrowserSitePermissions.Book()
    }

    package static func load(_ file: URL) -> BrowserSitePermissions.Book? {
        guard let data = try? Data(contentsOf: file) else { return nil }
        return try? JSONDecoder().decode(BrowserSitePermissions.Book.self, from: data)
    }

    package func decision(_ kind: BrowserSitePermissions.Kind, site: String, profile: String) -> BrowserSitePermissions.Decision {
        book.decision(kind, site: site, profile: profile)
    }

    package func set(_ decision: BrowserSitePermissions.Decision, _ kind: BrowserSitePermissions.Kind, site: String, profile: String) {
        book.set(decision, kind, site: site, profile: profile)
        save()
        if kind == .notifications { BrowserWebNotifications.tellPages(site: site, profile: profile, decision: decision) }
    }

    package func forget(site: String, profile: String) {
        let had = book.entries(profile: profile).contains { $0.site == site && $0.kind == .notifications }
        book.forget(site: site, profile: profile)
        save()
        if had { BrowserWebNotifications.tellPages(site: site, profile: profile, decision: .ask) }
    }

    package func forget(profile: String) {
        book.forget(profile: profile)
        save()
    }

    /// Written now, readable by its owner only.
    private func save() {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        guard let data = try? encoder.encode(book) else { return }
        try? FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        guard (try? data.write(to: file, options: .atomic)) != nil else { return }
        try? FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file.path)
    }
}

/// Web notifications (daily driver): WebKit gives an app's web view no
/// notifications of its own, so a script in the page's world defines
/// `Notification` and `Notification.requestPermission`. Asking puts the
/// person's question (once, kept per site and profile); a notification is
/// posted through `UNUserNotificationCenter` only when the site is allowed
/// and no agent drives the page — checked here at every post, whatever the
/// page's script says. It works only while the page is open: there is no
/// Web Push. An isolated run posts nothing: `posted` records it.
@MainActor
package enum BrowserWebNotifications {
    /// The page world's handler name.
    package static let handler = "overtermNotify"

    /// The notifications an isolated run would have posted: site, title.
    package static var posted: [(site: String, title: String)] = []

    /// The shim, at document start in the page's world: `states` is the
    /// profile's decided sites ("granted" or "denied"), the page's own
    /// origin read from it; `screenBlocked` the sites whose screen sharing
    /// is blocked — `getDisplayMedia` refused there (WebKit offers apps no
    /// question of their own for it).
    package static func script(states: [String: String], screenBlocked: [String] = []) -> String {
        func json(_ value: Any) -> String {
            (try? JSONSerialization.data(withJSONObject: value, options: [.sortedKeys, .withoutEscapingSlashes])).flatMap { String(data: $0, encoding: .utf8) } ?? "null"
        }
        return """
            (() => {
              const md = navigator.mediaDevices;
              if (md && md.getDisplayMedia && (\(json(screenBlocked))).includes(location.origin)) {
                Object.defineProperty(md, 'getDisplayMedia', { value: () => Promise.reject(new DOMException('Screen sharing is blocked for this site', 'NotAllowedError')), configurable: true });
              }
              const h = window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.\(handler);
              if (!h) return;
              const post = h.postMessage.bind(h);
              let state = (\(json(states)))[location.origin] || 'default';
              class Notification extends EventTarget {
                constructor(title, options) {
                  super();
                  options = options || {};
                  this.title = String(title);
                  this.body = options.body ? String(options.body) : '';
                  this.tag = options.tag ? String(options.tag) : '';
                  this.onclick = null; this.onshow = null; this.onerror = null; this.onclose = null;
                  const fire = (ok) => { const e = new Event(ok ? 'show' : 'error'); this.dispatchEvent(e); const f = ok ? this.onshow : this.onerror; if (typeof f === 'function') f.call(this, e); };
                  if (state !== 'granted') { setTimeout(() => fire(false), 0); return; }
                  post({ type: 'show', title: this.title, body: this.body, tag: this.tag }).then(fire, () => fire(false));
                }
                close() {}
                static get permission() { return state; }
                static requestPermission(callback) {
                  const p = state !== 'default' ? Promise.resolve(state) : post({ type: 'request' }).then((s) => { state = s; return s; }, () => state);
                  if (typeof callback === 'function') p.then(callback);
                  return p;
                }
              }
              Object.defineProperty(window, 'Notification', { value: Notification, writable: true, configurable: true });
              Object.defineProperty(window, '__overtermNotificationState', { value: (s) => { state = s; }, configurable: false });
            })();
            """
    }

    /// A decision changed: every open page of that site and profile told
    /// at once, so `Notification.permission` says it without a reload.
    package static func tellPages(site: String, profile: String, decision: BrowserSitePermissions.Decision) {
        let state = BrowserSitePermissions.notificationState(decision)
        for workspace in BrowserWorkspace.every.allObjects {
            for page in workspace.pages where !page.isPrivate && page.profile == profile && BrowserSitePermissions.site(of: page.url) == site {
                page.webView.evaluateJavaScript("window.__overtermNotificationState && window.__overtermNotificationState('\(state)')")
            }
        }
    }

    /// One notification, posted — or recorded in an isolated run.
    package static func post(site: String, title: String, body: String, tag: String) {
        let title = String(title.prefix(200))
        if AppEnvironment.isIsolated {
            posted.append((site, title))
            return
        }
        let content = UNMutableNotificationContent()
        content.title = title.isEmpty ? site : title
        content.subtitle = URL(string: site)?.host ?? site
        content.body = String(body.prefix(1000))
        content.threadIdentifier = "web-\(site)"
        let id = tag.isEmpty ? "web-\(UUID().uuidString)" : "web-\(site)-\(String(tag.prefix(100)))"
        let request = UNNotificationRequest(identifier: id, content: content, trigger: nil)
        UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound], completionHandler: AttentionNotifier.authorized(then: request))
    }
}

/// The page world's notification messages, answered: held weakly, as the
/// controller holds its handler strongly.
@MainActor
final class BrowserNotificationHandler: NSObject, WKScriptMessageHandlerWithReply {
    weak var session: BrowserSession?

    init(_ session: BrowserSession) { self.session = session }

    func userContentController(
        _ controller: WKUserContentController, didReceive message: WKScriptMessage, replyHandler: @escaping @MainActor @Sendable (Any?, String?) -> Void
    ) {
        guard let session, let body = message.body as? [String: Any], let type = body["type"] as? String else { return replyHandler(nil, "refused") }
        let origin = message.frameInfo.securityOrigin
        let site = BrowserSitePermissions.site(scheme: origin.protocol, host: origin.host, port: origin.port)
        switch type {
        case "request":
            session.requestPermission(.notifications, site: site, host: origin.host) { granted in
                replyHandler(granted ? "granted" : BrowserSitePermissions.notificationState(session.decision(.notifications, site: site)), nil)
            }
        case "show":
            guard !session.isPrivate, session.driving == nil, session.decision(.notifications, site: site) == .allow else { return replyHandler(false, nil) }
            BrowserWebNotifications.post(
                site: site, title: body["title"] as? String ?? "", body: body["body"] as? String ?? "", tag: body["tag"] as? String ?? "")
            replyHandler(true, nil)
        default:
            replyHandler(nil, "refused")
        }
    }
}
