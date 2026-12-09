import AppKit
import Combine
import Foundation

/// The containers' names (Settings ▸ Docker ▸ Domains, off by default):
/// which names there are (`DockerDomainNames`), the proxy that serves them
/// (`DockerDomainProxy`) and Overterm's certificate authority for HTTPS.
/// One for the app. The proxy runs only while the setting is on and at
/// least one named container runs; it is stopped when either goes, when
/// the engine is a remote one (its ports aren't on this Mac) and at quit.
@MainActor
package final class DockerDomains: ObservableObject {
    package static let shared = DockerDomains()

    /// What the setting asks for.
    package struct Config: Equatable, Sendable {
        package var enabled: Bool
        package var https: Bool
        package var port: Int

        package init(enabled: Bool, https: Bool, port: Int) {
            self.enabled = enabled
            self.https = https
            self.port = port
        }

        package var scheme: DockerDomainProxy.Scheme { https ? .https : .http }
    }

    package enum Status: Equatable, Sendable {
        /// The setting is off.
        case off
        /// On, but no named container runs: nothing listens.
        case idle(String)
        case listening(scheme: DockerDomainProxy.Scheme, port: Int, warning: String?)
        case failed(String)

        package var isListening: Bool {
            if case .listening = self { return true }
            return false
        }
    }

    @Published package private(set) var status: Status = .off
    /// The names served (or that would be, while idle with none running).
    @Published package private(set) var routes: [DockerDomainRoute] = []
    /// Whether macOS trusts the authority; nil while there is none.
    @Published package private(set) var trusted: Bool?
    /// What the last trust or removal said, when it failed.
    @Published package var problem: String?

    package private(set) var config = Config(enabled: false, https: true, port: 8443)
    private var proxy: DockerDomainProxy?
    private var ca: DockerDomainCA?
    /// The config and routes the last failure was for: not tried again
    /// until one of them changes.
    private var failedFor: (Config, [DockerDomainRoute])?
    private let keys: DockerDomainKeyStore
    package let trust: DockerDomainTrust
    private let names: DockerDomainNameStore
    private var watching: Set<AnyCancellable> = []

    package init(keys: DockerDomainKeyStore? = nil, trust: DockerDomainTrust? = nil, names: DockerDomainNameStore? = nil) {
        self.keys = keys ?? (AppEnvironment.isIsolated ? MemoryDockerDomainKeys() : KeychainDockerDomainKeys())
        self.trust = trust ?? (AppEnvironment.isIsolated ? RecordingDockerDomainTrust() : SystemDockerDomainTrust())
        self.names = names ?? DockerDomainNameStore()
    }

    /// Follows the settings and the app's model (`DockerFeature.install`).
    package func install(docker: DockerModel = .shared) {
        guard watching.isEmpty else { return }
        names.prune()
        Settings.shared.changes
            .filter { $0.contains { $0.hasPrefix("docker.") } }
            .sink { [weak self, weak docker] _ in
                // After the change has landed: `changes` is sent as it is made.
                DispatchQueue.main.async { if let docker { self?.follow(docker) } }
            }
            .store(in: &watching)
        Publishers.CombineLatest3(docker.$projects, docker.$loose, docker.$publishedHost)
            .debounce(for: .milliseconds(50), scheduler: DispatchQueue.main)
            .sink { [weak self, weak docker] _ in if let docker { self?.follow(docker) } }
            .store(in: &watching)
        follow(docker)
    }

    /// The settings as they are, with the model's containers.
    package func follow(_ docker: DockerModel) {
        let settings = Settings.shared
        let next = Config(enabled: settings.dockerDomains, https: settings.dockerDomainsHTTPS, port: settings.dockerDomainsPort)
        // Names need the engine's containers: the model watches while they're on.
        if next.enabled, !docker.isWatching { docker.start() }
        apply(next, projects: docker.projects, loose: docker.loose, remote: docker.publishedHost != nil)
    }

    /// What should run for `config` and these containers, made so. A remote
    /// engine's ports are on its host: no names.
    package func apply(_ next: Config, projects: [ComposeProject], loose: [ContainerSummary], remote: Bool) {
        let changedConfig = next != config
        config = next
        guard next.enabled else {
            stopProxy()
            routes = []
            status = .off
            return
        }
        guard !remote else {
            stopProxy()
            routes = []
            status = .idle("The engine is on another machine: its ports aren't on this Mac.")
            return
        }
        let checkouts = names.labels(
            projects.compactMap { project in
                project.workingDir.map { ($0, DockerDomainNames.checkoutLabel(folder: $0, project: project.name)) }
            })
        let found = DockerDomainNames.routes(projects: projects, loose: loose, checkouts: checkouts)
        if found != routes { routes = found }
        guard !found.isEmpty else {
            stopProxy()
            status = .idle("No running container publishes a web port.")
            return
        }
        if let failedFor, failedFor.0 == next, failedFor.1 == found { return }
        if next.https, ca == nil {
            do {
                ca = try loadAuthority()
            } catch {
                stopProxy()
                failedFor = (next, found)
                status = .failed(error.localizedDescription)
                return
            }
        }
        if let proxy, changedConfig || proxy.scheme != next.scheme || !proxy.isRunning { stopProxy() }
        if proxy == nil {
            let made = DockerDomainProxy(scheme: next.scheme, ca: next.https ? ca : nil)
            made.setRoutes(found)
            do {
                try made.start(port: next.port)
            } catch {
                failedFor = (next, found)
                status = .failed(
                    "127.0.0.1 port \(next.port) is taken by another program. Pick another in Settings ▸ Docker ▸ Domains.")
                return
            }
            proxy = made
            failedFor = nil
        }
        proxy?.setRoutes(found)
        status = .listening(scheme: next.scheme, port: proxy?.port ?? next.port, warning: proxy?.warning)
    }

    private func stopProxy() {
        proxy?.stop()
        proxy = nil
    }

    /// At quit.
    package func stop() {
        stopProxy()
        if status.isListening { status = .idle("Stopped.") }
    }

    /// The proxy running now, for checks.
    package var running: DockerDomainProxy? { proxy }

    // MARK: Names

    /// A container's URL while the proxy serves it.
    package func url(for container: ContainerSummary) -> URL? {
        guard status.isListening, let route = routes.first(where: { $0.container == container.Id }) else { return nil }
        return url(of: route)
    }

    /// Each named container's URL, by container ID, while the proxy
    /// listens — what a list's rows say of it, read once per update.
    package var urlsByContainer: [String: String] {
        guard status.isListening else { return [:] }
        var urls: [String: String] = [:]
        for route in routes where urls[route.container] == nil {
            if let url = url(of: route) { urls[route.container] = url.absoluteString }
        }
        return urls
    }

    package func url(of route: DockerDomainRoute) -> URL? {
        URL(string: "\(config.https ? "https" : "http")://\(route.host):\(proxy?.port ?? config.port)")
    }

    // MARK: The authority

    /// The kept one, else a new one, kept — in the keychain only.
    private func loadAuthority() throws -> DockerDomainCA {
        if let kept = try keys.load() {
            refreshTrust(kept)
            return kept
        }
        let made = try DockerDomainCA.make()
        try keys.save(made)
        refreshTrust(made)
        return made
    }

    private func refreshTrust(_ ca: DockerDomainCA) {
        let trust = self.trust
        let certificate = ca.certificate
        Task { [weak self] in
            let trusted = await trust.isTrusted(certificate)
            if self?.ca?.certificate == certificate || self?.ca == nil { self?.trusted = trusted }
        }
    }

    package var hasAuthority: Bool { ca != nil }
    package var authorityCertificate: Data? { ca?.certificate }

    /// What Trust… asks before macOS asks for the password.
    package static let trustQuestion = WriteConfirmation(
        title: "Trust Overterm's certificate authority?",
        detail:
            "Overterm made a certificate authority on this Mac for the containers' HTTPS names. Its key is in your login keychain and nowhere else; it can vouch only for names under .localhost.\n\nTrusting it adds “\(DockerDomainCA.commonName)” to your login keychain and trusts it for TLS servers, for your account only. macOS asks your password next. Safari, Chrome and the browser column then accept https://<service>.<checkout>.localhost; Firefox may need its own setting. Remove CA undoes it.",
        button: "Trust…")

    /// What Remove CA asks.
    package static let removeQuestion = WriteConfirmation(
        title: "Remove Overterm's certificate authority?",
        detail:
            "Its trust and its keychain copy are taken away — macOS asks your password for that — and its key is deleted from the keychain. HTTPS names stop; Settings ▸ Docker ▸ Domains goes to HTTP. Turning HTTPS on again makes a new authority, to be trusted again.",
        button: "Remove", destroys: true)

    /// Trust…: asked first, then macOS's own password sheet.
    package func askToTrust(on window: NSWindow?) async {
        guard let ca else { return }
        guard await Self.trustQuestion.ask(on: window) != nil else { return }
        problem = await trust.trust(ca.certificate)
        trusted = await trust.isTrusted(ca.certificate)
    }

    /// Remove CA: asked first; the trust, then the key.
    package func askToRemove(on window: NSWindow?) async {
        guard await Self.removeQuestion.ask(on: window) != nil else { return }
        await removeAuthority()
    }

    /// The trust, then the key; HTTPS off.
    package func removeAuthority() async {
        let kept = ca ?? (try? keys.load())
        if let kept, let said = await trust.untrust(kept.certificate) {
            problem = said
            return
        }
        do {
            try keys.remove()
        } catch {
            problem = error.localizedDescription
            return
        }
        ca = nil
        trusted = nil
        problem = nil
        if proxy?.scheme == .https { stopProxy() }
        // The settings' change brings the proxy back over HTTP (`install`).
        if Settings.shared.dockerDomainsHTTPS { Settings.shared.set("docker.domainsScheme", .string("http")) }
    }

    /// The certificate as a file, for Keychain Access or a browser of one's
    /// own: the public certificate only.
    package func exportCertificate() -> URL? {
        guard let ca else { return nil }
        let file = AppEnvironment.supportDirectory.appendingPathComponent("Docker", isDirectory: true).appendingPathComponent("Overterm Local CA.pem")
        try? FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        guard (try? DockerDomainCertificate.pem(ca.certificate).write(to: file, atomically: true, encoding: .utf8)) != nil else { return nil }
        return file
    }
}
