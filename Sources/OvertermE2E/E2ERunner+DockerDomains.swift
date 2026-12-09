#if E2E
import AppKit
import Foundation

/// Settings ▸ Docker ▸ Domains against the fake engine: turned on, a
/// service's row shows its name, a request to that name through the proxy
/// reaches the service's published port — an upstream of the scenario's
/// own — and turned off, nothing listens. Over HTTP: nothing here touches
/// the keychain's trust (the HTTPS path is a unit test's, its authority
/// trusted by the test's client alone).
extension E2ERunner {
    func dockerDomainsChecks(_ fake: FakeDockerEngine, checkout real: String) async {
        let docker = DockerModel.shared
        let domains = DockerDomains.shared
        let upstream = APIMockServer(routes: [
            APIMock.Route(
                method: "GET", path: "/hello", name: "Hello",
                examples: [APIMock.Example(name: "api", status: 200, headers: [(name: "Content-Type", value: "text/plain")], body: Data("from ot-shop api".utf8))])
        ])
        guard let upstreamPort = try? upstream.start() else { return check("domains: the upstream starts", false) }
        defer { upstream.stop() }
        let api = fake.add(
            name: "ot-shop-api-1", image: "node:22", project: "ot-shop", workingDir: real, service: "api",
            ports: [DockerPort(IP: "0.0.0.0", PrivatePort: 3000, PublicPort: upstreamPort, Type: "tcp")])
        // A port of the system's, free a moment ago, for the proxy.
        let probe = DockerDomainProxy(scheme: .http, ca: nil)
        let port = (try? probe.start(port: 0)) ?? 0
        probe.stop()
        check("domains: off by default, nothing listens", domains.running == nil && domains.status == .off, "\(domains.status)")
        Settings.shared.set("docker.domainsScheme", .string("http"))
        Settings.shared.set("docker.domainsHTTPPort", .int(port))
        Settings.shared.set("docker.domains", .bool(true))
        defer {
            Settings.shared.set("docker.domains", nil)
            Settings.shared.set("docker.domainsScheme", nil)
            Settings.shared.set("docker.domainsHTTPPort", nil)
        }
        let expected = "http://api.ot-shop.localhost:\(port)"
        let summary = { docker.containers.first { $0.Id == api } }
        check(
            "domains: on, the service has its name", await eventually(10) { summary().flatMap(domains.url(for:))?.absoluteString == expected },
            "\(domains.status) \(domains.routes.map(\.host)) \(summary().flatMap(domains.url(for:))?.absoluteString ?? "none")")
        check(
            "domains: the proxy listens on loopback only", domains.running?.boundAddresses.allSatisfy { ["127.0.0.1", "::1"].contains($0) } == true,
            "\(domains.running?.boundAddresses ?? [])")
        // The page's row shows it, as a link that opens it.
        if app.store.showingOverlay != .docker { app.showOverlay(.docker) }
        var opened: [URL] = []
        app.dockerLinkRecorder = { opened.append($0) }
        defer { app.dockerLinkRecorder = nil }
        // Its row in view: the list may be longer than the page by now.
        app.dockerPage.selection = [api]
        Self.accessibilityTree(true)
        // A row's cells are one element to VoiceOver (A11Y-G3): its label
        // says the name, beside the link its cells draw.
        check(
            "domains: the service's row says its name",
            await eventually(10) { self.resourceRowLabels("docker.list").contains { $0.hasPrefix("api, container") && $0.hasSuffix(", at " + expected) } },
            resourceRowLabels("docker.list").joined(separator: " | "))
        // Opened as a port pill is, through the page's link opener.
        if let url = summary().flatMap(domains.url(for:)) { app.openDockerLink(url) }
        check("domains: its name opens where a port's link opens", opened.map(\.absoluteString) == [expected], "\(opened)")
        app.dockerPage.selection = []
        let card = app.dockerView.flatMap { Self.accessibilityElement("docker.domains", in: $0) }
        check("domains: the page's card says where they are served", card?.text.contains("localhost:\(port)") == true, card?.text ?? "no card")
        Self.accessibilityTree(false)
        // The request, by name, through the proxy to the published port.
        let configuration = URLSessionConfiguration.ephemeral
        configuration.connectionProxyDictionary = [:]
        let session = URLSession(configuration: configuration)
        var answer = "no answer"
        do {
            let (data, _) = try await session.data(for: URLRequest(url: URL(string: expected + "/hello")!, timeoutInterval: 10))
            answer = String(decoding: data, as: UTF8.self)
        } catch {
            answer = "\(error) — \(domains.status)"
        }
        check("domains: a request to its name reaches the service's port", answer == "from ot-shop api", answer)
        check("domains: the upstream saw it", upstream.log.contains { $0.target == "/hello" }, "\(upstream.log.map(\.target))")
        // An agent is told the name beside the port.
        let told = DockerMCP.describe(docker.containers.filter { $0.Id == api })
        check("domains: an agent's list names it", told.contains(expected), told)
        // Off: the listener goes.
        Settings.shared.set("docker.domains", .bool(false))
        check("domains: off again, nothing listens", await eventually(5) { domains.running == nil && domains.status == .off }, "\(domains.status)")
        check("domains: and the port is free", Self.portAnswers(port) == false)
        session.invalidateAndCancel()
        try? await docker.remove(api, force: true)
    }

    /// Whether anything answers on 127.0.0.1 at `port`.
    nonisolated static func portAnswers(_ port: Int) -> Bool {
        let fd = socket(AF_INET, SOCK_STREAM, 0)
        guard fd >= 0 else { return false }
        defer { close(fd) }
        var address = sockaddr_in()
        address.sin_family = sa_family_t(AF_INET)
        address.sin_port = in_port_t(UInt16(port).bigEndian)
        address.sin_addr.s_addr = inet_addr("127.0.0.1")
        return withUnsafePointer(to: &address) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { connect(fd, $0, socklen_t(MemoryLayout<sockaddr_in>.size)) == 0 }
        }
    }
}
#endif
