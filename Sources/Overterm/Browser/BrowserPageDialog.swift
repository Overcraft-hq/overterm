import AppKit
import SecurityInterface
import WebKit

/// Something a page waits on the person for (browser plan, Stage 2): a
/// JavaScript `alert`, `confirm` or `prompt`, a site's password, a camera
/// or microphone, a file chooser, a download an agent's step started, a
/// certificate the person may proceed past. Each is a sheet on the
/// browser's own window, never app-modal; a page that isn't showing keeps
/// its question until it is. Pure: what the sheet says and what an agent
/// is told while it is open.
package struct BrowserPageDialog: Equatable, Sendable {
    package enum Kind: Equatable, Sendable {
        case alert
        case confirm
        case prompt(defaultText: String)
        case password(BrowserAuthRequest)
        case media(BrowserMediaRequest)
        /// Notifications or the location, for a site (`BrowserSitePermissions`).
        case permission(BrowserSitePermissions.Kind, site: String)
        case files(multiple: Bool, folders: Bool)
        /// A download an agent's step started: the person says whether it goes on.
        case agentDownload(name: String)
        /// Proceed past a certificate this Mac doesn't trust, for this run.
        case proceedTrust(BrowserTrust.Target)
        /// A client certificate, picked from the keychain's identities.
        case identity(count: Int)
    }

    package let kind: Kind
    /// Who asks: the asking frame's host (or the server's).
    package let host: String
    /// The page's own words (alert, confirm, prompt), capped.
    package let message: String

    package static let messageLimit = 1000

    package init(kind: Kind, host: String, message: String = "") {
        self.kind = kind
        self.host = host
        self.message = String(message.prefix(Self.messageLimit))
    }

    private var who: String { host.isEmpty ? "This page" : "“\(host)”" }

    /// The sheet's first line.
    package var title: String {
        switch kind {
        case .alert, .confirm, .prompt: "\(who) says"
        case .password(let request): request.title
        case .media(let request): request.question
        case .permission(let kind, _):
            kind == .notifications ? "Allow \(who) to send notifications?" : "Allow \(who) to use your \(kind.noun)?"
        case .files(let multiple, let folders):
            folders ? "\(who) asks for a folder" : multiple ? "\(who) asks for files" : "\(who) asks for a file"
        case .agentDownload(let name): "An agent's step is downloading “\(name)” from \(who)"
        case .proceedTrust(let target): "Proceed to \(target.shown) for this session?"
        case .identity: "\(who) asks for a certificate"
        }
    }

    /// The sheet's text under the title.
    package var detail: String {
        switch kind {
        case .alert, .confirm, .prompt: message
        case .password(let request): request.message
        case .media(let request): request.detail
        case .permission(let kind, let site):
            kind == .notifications
                ? "Kept for \(site): change it from the site's menu at the start of the address field, or Settings ▸ Browser ▸ Site Permissions. They come only while one of its pages is open, as a macOS notification from Overterm."
                : "Kept for \(site): change it from the site's menu at the start of the address field, or Settings ▸ Browser ▸ Site Permissions. macOS may then ask whether Overterm may use your location at all."
        case .files: ""
        case .agentDownload: "It goes to your Downloads folder and is never opened. Downloading only if you say so."
        case .proceedTrust:
            "The server's certificate isn't trusted by this Mac. Until Overterm quits, its pages load as if it were, for this host and this certificate only. Nothing is written."
        case .identity: "Pick the certificate that identifies you to this site. It is used until Overterm quits."
        }
    }

    /// The buttons, the default first.
    package var buttons: [String] {
        switch kind {
        case .alert: ["OK"]
        case .confirm, .prompt: ["OK", "Cancel"]
        case .password: ["Log In", "Cancel"]
        case .media, .permission: ["Allow", "Don't Allow"]
        case .files: ["Choose", "Cancel"]
        case .agentDownload: ["Download", "Cancel"]
        case .proceedTrust: ["Proceed", "Cancel"]
        case .identity: ["Continue", "Cancel"]
        }
    }

    /// What an agent's browser tool answers while this is open: the page
    /// is paused. An alert, confirm or prompt the agent may answer with
    /// `browser_dialog` (Stage 9) as the person may on the sheet; every
    /// other question only the person answers.
    package var agentSentence: String {
        switch kind {
        case .alert, .confirm, .prompt:
            return agentDialog.blocking
        default: break
        }
        let asked: String =
            switch kind {
            case .alert: "an alert (“\(message.prefix(200))”)"
            case .confirm: "a confirm() question (“\(message.prefix(200))”)"
            case .prompt: "a prompt() question (“\(message.prefix(200))”)"
            case .password: "a password sheet for \(host)"
            case .media(let request): "a question to use the \(request.device.noun)"
            case .permission(let kind, _): "a question to allow \(kind.noun)"
            case .files: "a file chooser"
            case .agentDownload(let name): "a question whether to download “\(name)”"
            case .proceedTrust: "a question about an untrusted certificate"
            case .identity: "a client certificate chooser"
            }
        return
            "The page is waiting on \(asked), which the person answers in Overterm; agents can't answer it. Nothing more can be done on this page until then: tell the person, then try again."
    }
}

extension BrowserPageDialog {
    /// As an agent reads it (Stage 9): an alert, confirm or prompt with
    /// its words; anything else only that the person answers it.
    package var agentDialog: BrowserAgentTools.Dialog {
        switch kind {
        case .alert: BrowserAgentTools.Dialog(kind: .alert, message: message, host: host)
        case .confirm: BrowserAgentTools.Dialog(kind: .confirm, message: message, host: host)
        case .prompt(let defaultText): BrowserAgentTools.Dialog(kind: .prompt, message: message, defaultText: defaultText, host: host)
        default: BrowserAgentTools.Dialog(kind: .personOnly, message: agentSentence, host: host)
        }
    }
}

/// How a sheet was answered.
package enum BrowserDialogAnswer: Equatable, Sendable {
    case ok
    case cancel
    case text(String)
    case credential(user: String, password: String, remember: Bool)
    case files([URL])
    case identity(Int)

    package var accepted: Bool {
        switch self {
        case .cancel: false
        default: true
        }
    }
}

/// A site's request for a name and password (HTTP Basic or Digest): the
/// sheet's model. The password typed is handed to WebKit for this run only
/// (`URLCredential.Persistence.forSession`); it reaches the keychain only
/// when the person ticks Remember (`BrowserPasswords`), and is never logged.
package struct BrowserAuthRequest: Equatable, Sendable {
    package enum Scheme: String, Sendable { case basic = "Basic", digest = "Digest", other = "" }

    package var host: String
    package var port: Int
    /// `http` or `https`: the protection space's protocol.
    package var secure: Bool
    package var realm: String?
    package var scheme: Scheme
    /// How many times this space's answer was wrong already.
    package var failures: Int
    /// A name to start with: what was remembered, or what WebKit proposes.
    package var user: String = ""
    /// Remembered in the keychain: filled in, the box ticked.
    package var password: String = ""
    package var remembered = false

    /// Asked again after this many wrong answers, it stops asking: the
    /// server's own refusal shows.
    package static let maxFailures = 3

    package init(host: String, port: Int, secure: Bool, realm: String?, scheme: Scheme, failures: Int) {
        self.host = host
        self.port = port
        self.secure = secure
        self.realm = realm.map { String($0.prefix(120)) }.flatMap { $0.isEmpty ? nil : $0 }
        self.scheme = scheme
        self.failures = failures
    }

    package init(_ space: URLProtectionSpace, failures: Int) {
        let scheme: Scheme =
            switch space.authenticationMethod {
            case NSURLAuthenticationMethodHTTPBasic, NSURLAuthenticationMethodDefault: .basic
            case NSURLAuthenticationMethodHTTPDigest: .digest
            default: .other
            }
        self.init(
            host: space.host, port: space.port, secure: space.protocol?.lowercased() == "https", realm: space.realm, scheme: scheme,
            failures: failures)
    }

    private var defaultPort: Int { secure ? 443 : 80 }
    /// The host as the sheet names it: its port when not the scheme's own.
    package var shownHost: String { port == defaultPort || port == 0 ? host : "\(host):\(port)" }
    package var title: String { "Log in to \(shownHost)" }

    package var message: String {
        var text = realm.map { "The server asks for a name and password for “\($0)”." } ?? "The server asks for a name and password."
        if let warning { text += "\n\n" + warning }
        return text
    }

    /// Said under the question: a wrong answer, or a password sent readable.
    package var warning: String? {
        if failures > 0 { return "The name or password was wrong. Try again." }
        if !secure, scheme == .basic { return "This connection isn't encrypted: the password is sent readable by anyone on the network." }
        return nil
    }

    /// Stop asking: the server's own refusal shows.
    package var givesUp: Bool { failures >= Self.maxFailures }

    /// The keychain item's key: one per protocol, host, port and realm.
    package var key: String { "\(secure ? "https" : "http")://\(host):\(port) \(realm ?? "")" }
}

/// A page's request for the camera or microphone: asked per origin, the
/// answer kept per site and profile (`BrowserSitePermissionStore`) — a
/// Private Page's for the run only (`BrowserMediaGrants`).
package struct BrowserMediaRequest: Equatable, Sendable {
    package enum Device: String, Sendable {
        case camera, microphone, both

        package var noun: String {
            switch self {
            case .camera: "camera"
            case .microphone: "microphone"
            case .both: "camera and microphone"
            }
        }

        package init(_ type: WKMediaCaptureType) {
            switch type {
            case .camera: self = .camera
            case .microphone: self = .microphone
            default: self = .both
            }
        }
    }

    /// `scheme://host[:port]`.
    package var origin: String
    package var host: String
    package var device: Device

    package init(scheme: String, host: String, port: Int, device: Device) {
        let defaultPort = scheme == "https" ? 443 : scheme == "http" ? 80 : 0
        origin = port == 0 || port == defaultPort ? "\(scheme)://\(host)" : "\(scheme)://\(host):\(port)"
        self.host = host
        self.device = device
    }

    package var question: String { "Allow “\(host)” to use your \(device.noun)?" }
    package var detail: String {
        "Kept for \(origin): change it from the site's menu at the start of the address field, or Settings ▸ Browser ▸ Site Permissions. macOS may then ask whether Overterm may use the \(device.noun) at all."
    }

    /// Its site's permissions: the camera, the microphone, or both.
    package var kinds: [BrowserSitePermissions.Kind] {
        switch device {
        case .camera: [.camera]
        case .microphone: [.microphone]
        case .both: [.camera, .microphone]
        }
    }
    package var key: String { "\(origin) \(device.rawValue)" }
}

/// A Private Page's answers to camera and microphone questions, by origin
/// and device: memory only, gone at quit — nothing of a Private Page is kept.
@MainActor
package final class BrowserMediaGrants {
    package static let shared = BrowserMediaGrants()
    private var answers: [String: Bool] = [:]

    package func answer(for request: BrowserMediaRequest) -> Bool? { answers[request.key] }
    package func remember(_ request: BrowserMediaRequest, granted: Bool) { answers[request.key] = granted }
    package func forgetAll() { answers = [:] }
}

/// The sheets themselves: an `NSAlert` (or an open panel, or Security's
/// identity chooser) attached to the browser's window. Answered by a
/// button, or by `BrowserSession.answer` — the same path.
@MainActor
enum BrowserDialogSheet {
    /// Puts `dialog` up on `window`; `done` hears the button pressed.
    /// Returns the sheet's window, to end it from elsewhere. A file
    /// chooser opens at `folder`, the page's tab's checkout (BROW-G1).
    static func present(
        _ dialog: BrowserPageDialog, identities: [SecIdentity], folder: URL? = nil, on window: NSWindow,
        done: @escaping @MainActor (BrowserDialogAnswer) -> Void
    ) -> NSWindow? {
        switch dialog.kind {
        case .files(let multiple, let folders):
            let panel = NSOpenPanel()
            panel.allowsMultipleSelection = multiple
            panel.canChooseDirectories = folders
            panel.canChooseFiles = !folders
            panel.message = dialog.title
            panel.prompt = "Choose"
            if let folder { panel.directoryURL = folder }
            panel.beginSheetModal(for: window) { response in
                MainActor.assumeIsolated { done(response == .OK ? .files(panel.urls) : .cancel) }
            }
            return panel
        case .identity:
            let panel = SFChooseIdentityPanel.shared()
            let chooser = IdentityChooser { returnCode in
                guard returnCode == NSApplication.ModalResponse.OK.rawValue, let picked = panel?.identity()?.takeUnretainedValue(),
                    let index = identities.firstIndex(where: { CFEqual($0, picked) })
                else { return done(.cancel) }
                done(.identity(index))
            }
            panel?.beginSheet(
                for: window, modalDelegate: chooser, didEnd: #selector(IdentityChooser.ended(_:returnCode:contextInfo:)), contextInfo: nil,
                identities: identities, message: dialog.title)
            // The window Security attached, not the panel object: ended
            // by `answer` or a parked page, the sheet must be this one —
            // ending the panel object left Security's sheet up.
            return window.attachedSheet ?? panel
        default:
            break
        }
        let alert = NSAlert()
        alert.messageText = dialog.title
        alert.informativeText = dialog.detail
        if case .proceedTrust = dialog.kind { alert.alertStyle = .critical }
        for title in dialog.buttons { alert.addButton(withTitle: title) }
        var field: NSTextField?
        var user: NSTextField?
        var password: NSSecureTextField?
        var remember: NSButton?
        switch dialog.kind {
        case .prompt(let text):
            let input = NSTextField(string: text)
            input.frame = NSRect(x: 0, y: 0, width: 300, height: 24)
            input.identifier = NSUserInterfaceItemIdentifier("browserPromptField")
            alert.accessoryView = input
            field = input
        case .password(let request):
            let stack = NSStackView()
            stack.orientation = .vertical
            stack.alignment = .leading
            let name = NSTextField(string: request.user)
            name.placeholderString = "Name"
            let secret = NSSecureTextField(string: request.password)
            secret.placeholderString = "Password"
            let box = NSButton(checkboxWithTitle: "Remember in my keychain", target: nil, action: nil)
            box.state = request.remembered ? .on : .off
            for view in [name, secret] {
                view.translatesAutoresizingMaskIntoConstraints = false
                view.widthAnchor.constraint(equalToConstant: 280).isActive = true
            }
            stack.addArrangedSubview(name)
            stack.addArrangedSubview(secret)
            stack.addArrangedSubview(box)
            stack.frame = NSRect(x: 0, y: 0, width: 280, height: 80)
            alert.accessoryView = stack
            user = name
            password = secret
            remember = box
        default:
            break
        }
        alert.beginSheetModal(for: window) { response in
            MainActor.assumeIsolated {
                guard response == .alertFirstButtonReturn else { return done(.cancel) }
                switch dialog.kind {
                case .prompt: done(.text(field?.stringValue ?? ""))
                case .password:
                    done(.credential(user: user?.stringValue ?? "", password: password?.stringValue ?? "", remember: remember?.state == .on))
                default: done(.ok)
                }
            }
        }
        if let user, user.stringValue.isEmpty { alert.window.initialFirstResponder = user } else if let password { alert.window.initialFirstResponder = password }
        if let field { alert.window.initialFirstResponder = field }
        return alert.window
    }
}

/// Security's identity chooser answers a selector; this holds the answer's
/// closure for the length of the sheet.
@MainActor
private final class IdentityChooser: NSObject {
    private static var open: Set<IdentityChooser> = []
    private let done: @MainActor (Int) -> Void

    init(done: @escaping @MainActor (Int) -> Void) {
        self.done = done
        super.init()
        Self.open.insert(self)
    }

    @objc func ended(_ sheet: NSWindow, returnCode: Int, contextInfo: UnsafeMutableRawPointer?) {
        Self.open.remove(self)
        done(returnCode)
    }
}
