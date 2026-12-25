import WebKit

/// A submitted login the save bar offers to keep (R3). Its password is
/// held in memory until the bar is answered, and is never said: not by
/// its description, a log, nor the session.
package struct BrowserLoginOffer: Identifiable, Equatable, CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    package let id = UUID()
    package let origin: BrowserLoginOrigin
    package let username: String
    let password: String
    package let profile: String
    /// The login kept already for this site and name: Update, not Save.
    package let existing: UUID?
    let offeredAt: Date

    package var isUpdate: Bool { existing != nil }

    /// The bar's sentence.
    package var question: String {
        let name = username.isEmpty ? "" : " for “\(username)”"
        return isUpdate ? "Update the saved password\(name) on \(origin.shown)?" : "Save the password\(name) for \(origin.shown)?"
    }

    package var description: String { "BrowserLoginOffer(\(origin.shown), \(isUpdate ? "update" : "save"))" }
    package var debugDescription: String { description }
    package var customMirror: Mirror { Mirror(self, children: ["origin": origin.shown, "update": isUpdate]) }
}

/// What a page holds of saved passwords: memory only, made again at each
/// committed document but the offer, which outlives the login's own
/// navigation.
package struct BrowserPageLogins {
    /// The origin of the document the main frame committed — never
    /// `webView.url`, which is a pending navigation's address mid-load.
    package internal(set) var committedOrigin: BrowserLoginOrigin?
    /// A main-frame navigation has started and not committed: the document
    /// showing may be the one leaving, so nothing is offered or filled.
    var provisional = false
    /// The main frame has a password field now.
    package internal(set) var mainHasForm = false
    /// Frames of the main frame's own origin that have one, the latest last.
    var frames: [WKFrameInfo] = []
    package var hasForm: Bool { mainHasForm || !frames.isEmpty }
    /// The save bar's question, if one waits.
    package internal(set) var offer: BrowserLoginOffer?
    /// A saved password was filled into this document: agents' reads of
    /// it are held until the next (`BrowserLoginPolicy.refusedAfterFill`).
    package internal(set) var filled = false
    /// An agent ran its own script in this document's world: something of
    /// its may be listening, so nothing is filled into it.
    package internal(set) var tainted = false
    /// For the page's life: the history entries whose documents were
    /// filled or tainted — a back or forward restores the very document
    /// from WebKit's cache, and its hold with it.
    var filledItems: [WKBackForwardListItem] = []
    var taintedItems: [WKBackForwardListItem] = []
    var autofillTried = false
    /// Counts committed documents: a fill begun before one is dropped.
    var document = 0

    package init() {}
}

/// The person's answer on the save bar.
package enum BrowserLoginAnswer: Sendable {
    case save, never, notNow
}

/// How a fill went.
package enum BrowserLoginFill: Equatable, Sendable {
    case filled
    /// Not now: an agent uses the page, a Private Page's autofill, passwords off, another site's login.
    case refused(String)
    /// The person didn't unlock.
    case locked
    /// The page has no password field now.
    case noField
    /// The login, or its keychain item, is gone.
    case missing
}

extension BrowserSession {
    /// An agent drives the page, its band lingers after its last call, or
    /// one of its calls is in flight on it: no save, no fill.
    package var agentOnPage: Bool { driving != nil || drivingCalls > 0 || !openCalls.isEmpty || agentActing() }

    package var loginPolicyPage: BrowserLoginPolicy.Page {
        BrowserLoginPolicy.Page(passwordsOn: Settings.shared.browserPasswords, isPrivate: isPrivate, agentOnPage: agentOnPage, agentScript: logins.tainted)
    }

    /// What the key in the address field offers here.
    package var offeredLogins: [(login: BrowserLogin, match: BrowserLoginSite.Match)] {
        guard !loginNavigationPending else { return [] }
        return BrowserLogins.shared.offered(for: logins.committedOrigin, profile: profile)
    }

    /// A main-frame navigation is under way and hasn't committed.
    package var loginNavigationPending: Bool { logins.provisional && webView.isLoading }

    /// The main frame began loading another document.
    func loginsProvisionalStarted() { logins.provisional = true }

    /// That load failed or stopped before committing: the document showing stays.
    func loginsProvisionalEnded() { if logins.provisional { logins.provisional = false } }

    /// How long a save bar waits for an answer across the pages that follow.
    static let loginOfferLife: TimeInterval = 180

    /// A new document: its fields start over; the offer stays a while.
    func loginsCommitted() {
        var next = BrowserPageLogins()
        next.document = logins.document + 1
        next.committedOrigin = BrowserLoginOrigin(url: webView.url)
        next.filledItems = logins.filledItems
        next.taintedItems = logins.taintedItems
        if let item = webView.backForwardList.currentItem {
            next.filled = next.filledItems.contains { $0 === item }
            next.tainted = next.taintedItems.contains { $0 === item }
        }
        if let offer = logins.offer, Date().timeIntervalSince(offer.offeredAt) < Self.loginOfferLife { next.offer = offer }
        logins = next
    }

    /// The page's history entry changed — a load, or the page's own
    /// pushState: a held document's hold goes with every entry it reaches.
    func loginsItemChanged() {
        guard logins.filled || logins.tainted, let item = webView.backForwardList.currentItem else { return }
        if logins.filled, !logins.filledItems.contains(where: { $0 === item }) { logins.filledItems = Self.bounded(logins.filledItems + [item]) }
        if logins.tainted, !logins.taintedItems.contains(where: { $0 === item }) { logins.taintedItems = Self.bounded(logins.taintedItems + [item]) }
    }

    private static func bounded(_ items: [WKBackForwardListItem]) -> [WKBackForwardListItem] { Array(items.suffix(200)) }

    /// An agent's tool is about to run its own script in the page's world
    /// (`BrowserLoginPolicy.taints`): this document is never filled.
    package func noteAgentScript() {
        if !logins.tainted { logins.tainted = true }
        loginsItemChanged()
    }

    static func loginOrigin(of frame: WKFrameInfo) -> BrowserLoginOrigin? {
        let origin = frame.securityOrigin
        return BrowserLoginOrigin(scheme: origin.protocol, host: origin.host, port: origin.port)
    }

    /// The login script's word, from its own world only: a frame has a
    /// password field or none now, or a login was submitted. The main
    /// frame's and its own origin's frames only — a third party's frame is
    /// never offered a save nor filled.
    func loginMessage(_ body: [String: Any], frame: WKFrameInfo, world: WKContentWorld) {
        // The frame's own security origin, against the committed document's:
        // the main frame's must be it, another frame's of the same origin.
        guard world == BrowserLoginScript.world, Settings.shared.browserPasswords, !isSuspended, !loginNavigationPending,
            let main = logins.committedOrigin, let origin = Self.loginOrigin(of: frame), origin == main
        else { return }
        switch body["kind"] as? String {
        case "form":
            let present = body["present"] as? Bool == true
            if frame.isMainFrame {
                logins.mainHasForm = present
            } else {
                logins.frames.removeAll { Self.loginOrigin(of: $0) == origin }
                if present { logins.frames.append(frame) }
            }
            if present { autofillIfAsked() }
        case "submit":
            loginSubmitted(origin: origin, username: body["username"] as? String ?? "", password: body["password"] as? String ?? "")
        default: break
        }
    }

    /// A login form sent: the bar asks to save it — or to update the
    /// password kept for that site and name — unless it is the one this run
    /// saved or filled, the
    /// site is never saved, the page is private or an agent is on it.
    private func loginSubmitted(origin: BrowserLoginOrigin, username: String, password: String) {
        let username = username.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !password.isEmpty, password.count <= 1024, username.count <= 512 else { return }
        let store = BrowserLogins.shared
        guard BrowserLoginPolicy.mayOfferSave(loginPolicyPage, neverSaved: store.isNeverSaved(origin, profile: profile)) else { return }
        let existing = store.find(origin: origin, username: username, profile: profile)
        // Judged from the index and this run's memory, never by reading the
        // keychain: a known site and name is offered as an Update unless
        // this is the password this run saved or filled for it.
        if let existing, store.isKnown(existing.id, password: password) { return }
        if let offer = logins.offer, offer.origin == origin, offer.username == username, offer.password == password { return }
        logins.offer = BrowserLoginOffer(origin: origin, username: username, password: password, profile: profile, existing: existing?.id, offeredAt: Date())
    }

    /// The save bar answered. Answers whether a login was kept.
    @discardableResult
    package func answerLoginOffer(_ answer: BrowserLoginAnswer) -> Bool {
        guard let offer = logins.offer else { return false }
        logins.offer = nil
        switch answer {
        case .save:
            guard !isPrivate else { return false }
            BrowserLoginSecretsSeen.shared.note(offer.password)
            return BrowserLogins.shared.save(origin: offer.origin, username: offer.username, password: offer.password, profile: offer.profile) != nil
        case .never:
            BrowserLogins.shared.neverSave(offer.origin, profile: offer.profile)
            return false
        case .notNow:
            return false
        }
    }

    /// A saved login into the page's login form: `picked`, the person chose
    /// it from the key's menu (which unlocks, asking first); else autofill,
    /// which never asks. The page is checked again after asking, and the
    /// frame's origin against the login's site before anything is handed
    /// to it.
    package func fillLogin(_ id: UUID, picked: Bool) async -> BrowserLoginFill {
        guard BrowserLoginPolicy.mayFill(loginPolicyPage, picked: picked) else { return .refused(fillRefusal) }
        guard let login = BrowserLogins.shared.login(id), login.profile == profile else { return .missing }
        let document = logins.document
        let lock = BrowserLoginLock.shared
        if picked {
            guard await lock.unlock(reason: "fill your saved password for \(login.origin.shown)") else { return .locked }
        } else if !lock.isUnlocked {
            return .locked
        }
        // While it asked: another document, an agent's call, the page closed.
        guard document == logins.document, BrowserLoginPolicy.mayFill(loginPolicyPage, picked: picked) else { return .refused(fillRefusal) }
        guard !loginNavigationPending else { return .refused("The page is loading another page: try again once it has.") }
        guard let main = logins.committedOrigin else { return .noField }
        let frame = logins.mainHasForm ? nil : logins.frames.last
        guard logins.mainHasForm || frame != nil else { return .noField }
        let origin = frame.flatMap(Self.loginOrigin(of:)) ?? main
        guard BrowserLoginSite.mayFill(login: login.origin, frame: origin, main: main) else {
            return .refused("This login is for \(login.origin.shown), not this page.")
        }
        // The keychain item's own origin decides, not the index's.
        guard let (password, saved) = BrowserLogins.shared.verified(login) else { return .missing }
        guard BrowserLoginSite.mayFill(login: saved, frame: origin, main: main) else {
            return .refused("This login's keychain item is for \(saved.shown), not this page.")
        }
        // Held before the value reaches the page: no agent's read slips in
        // while the script runs, and no tool's answer ever says it.
        BrowserLoginSecretsSeen.shared.note(password)
        logins.filled = true
        loginsItemChanged()
        // The script fills only a document of the expected origin: a frame
        // that has moved on since, or a page that changed under the call, gets nothing.
        let answer = try? await webView.callAsyncJavaScript(
            BrowserLoginScript.fillScript, arguments: ["username": login.username, "password": password, "expectedOrigin": origin.key], in: frame,
            contentWorld: BrowserLoginScript.world)
        guard answer as? Bool == true else { return .noField }
        BrowserLogins.shared.markUsed(id)
        lock.used()
        return .filled
    }

    private var fillRefusal: String {
        if !Settings.shared.browserPasswords { return "Saved passwords are off (Settings ▸ Browser ▸ Passwords)." }
        if agentOnPage { return "An agent is using this page: saved passwords are filled only when none is." }
        if logins.tainted {
            return "An agent ran its own script on this page, which could read what is typed: saved passwords aren't filled here. Open the page again from its address."
        }
        return "A Private Page is filled only from the key's menu."
    }

    /// `browser.passwordsAutofill`: the site's one login filled as its form
    /// appears, once a document, only while unlocked.
    private func autofillIfAsked() {
        guard !logins.autofillTried, Settings.shared.browserPasswordsAutofill else { return }
        let offered = offeredLogins.map { (id: $0.login.id, match: $0.match) }
        guard
            let id = BrowserLoginPolicy.autofill(
                loginPolicyPage, setting: true, unlocked: BrowserLoginLock.shared.isUnlocked, offered: offered)
        else { return }
        logins.autofillTried = true
        Task { @MainActor [weak self] in _ = await self?.fillLogin(id, picked: false) }
    }
}
