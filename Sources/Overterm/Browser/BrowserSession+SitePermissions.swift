import AppKit
import WebKit

/// A page's requests for the camera, the microphone, notifications and the
/// location (daily driver), answered by its site's decision in its profile
/// (`BrowserSitePermissionStore`): allowed or blocked at once, else the
/// person asked and the answer kept. A page an agent drives is refused
/// whatever was decided, the band saying so — agents never grant one. A
/// Private Page keeps nothing: its camera answers last the run
/// (`BrowserMediaGrants`), and it never sends notifications.
extension BrowserSession {
    /// This page's profile's decision for `site`.
    package func decision(_ kind: BrowserSitePermissions.Kind, site: String) -> BrowserSitePermissions.Decision {
        BrowserSitePermissionStore.shared.decision(kind, site: site, profile: profile)
    }

    /// The camera or the microphone asked for.
    func mediaRequested(_ request: BrowserMediaRequest, done: @escaping @MainActor (Bool) -> Void) {
        let site = request.origin
        if isPrivate, driving == nil, let kept = BrowserMediaGrants.shared.answer(for: request) { return done(kept) }
        let decisions = isPrivate ? [] : request.kinds.map { decision($0, site: site) }
        switch BrowserSitePermissions.outcome(decisions, agentDriving: driving != nil) {
        case .grant: done(true)
        case .deny: done(false)
        case .refusedForAgent:
            refuseForAgent(request.kinds[0], site: site)
            done(false)
        case .ask:
            log("info", "\(request.origin) asks for the \(request.device.noun)")
            ask(BrowserPageDialog(kind: .media(request), host: request.host)) { [weak self] answer in
                guard let self else { return done(false) }
                if self.isPrivate {
                    BrowserMediaGrants.shared.remember(request, granted: answer.accepted)
                } else {
                    for kind in request.kinds { BrowserSitePermissionStore.shared.set(answer.accepted ? .allow : .block, kind, site: site, profile: self.profile) }
                }
                done(answer.accepted)
            }
        }
    }

    /// Notifications or the location asked for: `done` hears whether it was granted.
    package func requestPermission(
        _ kind: BrowserSitePermissions.Kind, site: String, host: String, done: @escaping @MainActor (Bool) -> Void
    ) {
        // A Private Page sends none and is told so without a question.
        if isPrivate, kind == .notifications { return done(false) }
        let decisions = isPrivate ? [] : [decision(kind, site: site)]
        switch BrowserSitePermissions.outcome(decisions, agentDriving: driving != nil) {
        case .grant: done(true)
        case .deny: done(false)
        case .refusedForAgent:
            refuseForAgent(kind, site: site)
            done(false)
        case .ask:
            // One question a kind at a time: a page asking in a loop waits on the first.
            guard !dialogs.contains(where: { if case .permission(kind, _) = $0.dialog.kind { return true } else { return false } }) else {
                return done(false)
            }
            log("info", "\(site) asks for \(kind.noun)")
            ask(BrowserPageDialog(kind: .permission(kind, site: site), host: host)) { [weak self] answer in
                guard let self else { return done(false) }
                if !self.isPrivate { BrowserSitePermissionStore.shared.set(answer.accepted ? .allow : .block, kind, site: site, profile: self.profile) }
                done(answer.accepted)
            }
        }
    }

    /// Refused while an agent drives the page: said in the band and the console.
    private func refuseForAgent(_ kind: BrowserSitePermissions.Kind, site: String) {
        let words = BrowserSitePermissions.agentRefusal(kind, site: site)
        permissionRefusal = words
        log("warning", words)
    }

    // MARK: The location (macOS 27's WebKit)

    @available(macOS 27.0, *)
    package func webView(
        _ webView: WKWebView, requestGeolocationPermissionFor origin: WKSecurityOrigin, initiatedByFrame frame: WKFrameInfo,
        decisionHandler: @escaping @MainActor @Sendable (WKPermissionDecision) -> Void
    ) {
        let site = BrowserSitePermissions.site(scheme: origin.protocol, host: origin.host, port: origin.port)
        requestPermission(.location, site: site, host: origin.host) { decisionHandler($0 ? .grant : .deny) }
    }
}
