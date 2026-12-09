import CryptoKit
import Foundation
import Security
import XCTest

@testable import OvertermAPI
@testable import OvertermCore
@testable import OvertermDocker

/// The containers' names (Settings ▸ Docker ▸ Domains): how a name is
/// made and kept, the authority and its leaves checked by macOS's own TLS
/// evaluation against that authority alone (never the system's trust
/// settings), and the proxy — by Host and by SNI to the right upstream, on
/// loopback only, gone when off — against upstreams of the test's own.
@MainActor
final class DockerDomainsTests: XCTestCase {
    private var dir: URL!

    override func setUp() async throws {
        dir = FileManager.default.temporaryDirectory.appendingPathComponent("ot-domains-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    }

    override func tearDown() async throws {
        try? FileManager.default.removeItem(at: dir)
    }

    // MARK: Names

    func testLabelsAreDNSLabels() {
        XCTAssertEqual(DockerDomainNames.label("Feature/X_2"), "feature-x-2")
        XCTAssertEqual(DockerDomainNames.label("--web--"), "web")
        XCTAssertEqual(DockerDomainNames.label("çalış"), "al")
        XCTAssertNil(DockerDomainNames.label("___"))
        XCTAssertEqual(DockerDomainNames.label(String(repeating: "a", count: 80))?.count, 63)
        XCTAssertEqual(DockerDomainNames.numbered(String(repeating: "b", count: 63), 2).count, 63)
        XCTAssertEqual(DockerDomainNames.checkoutLabel(folder: "/Users/me/repo/.worktrees/Feature X", project: "shop"), "feature-x")
        XCTAssertEqual(DockerDomainNames.checkoutLabel(folder: nil, project: "Shop"), "shop")
    }

    func testACheckoutKeepsItsNameAndANewOneOfTheSameNameIsNumbered() {
        let first = DockerDomainNames.assign([("/a/app", "app")], claims: [:])
        XCTAssertEqual(first.labels, ["/a/app": "app"])
        // A second folder called app: numbered, the first's unchanged.
        let second = DockerDomainNames.assign([("/b/app", "app"), ("/a/app", "app")], claims: first.claims)
        XCTAssertEqual(second.labels, ["/a/app": "app", "/b/app": "app-2"])
        // The first gone from the list: the second keeps its number, and
        // the first comes back to its own.
        let third = DockerDomainNames.assign([("/b/app", "app")], claims: second.claims)
        XCTAssertEqual(third.labels, ["/b/app": "app-2"])
        XCTAssertEqual(DockerDomainNames.assign([("/a/app", "app")], claims: third.claims).labels, ["/a/app": "app"])
        // Two new at once: by folder, whichever order they come in.
        let one = DockerDomainNames.assign([("/z/api", "api"), ("/y/api", "api")], claims: [:]).labels
        let other = DockerDomainNames.assign([("/y/api", "api"), ("/z/api", "api")], claims: [:]).labels
        XCTAssertEqual(one, other)
        XCTAssertEqual(one["/y/api"], "api")
        XCTAssertEqual(one["/z/api"], "api-2")
    }

    func testTheStoreKeepsClaimsAcrossLaunches() {
        let file = dir.appendingPathComponent("names.json")
        let store = DockerDomainNameStore(file: file)
        _ = store.labels([("/a/app", "app")])
        _ = store.labels([("/b/app", "app")])
        let again = DockerDomainNameStore(file: file)
        XCTAssertEqual(again.labels([("/b/app", "app"), ("/a/app", "app")]), ["/a/app": "app", "/b/app": "app-2"])
    }

    private func container(
        _ name: String, project: String? = nil, service: String? = nil, folder: String? = nil, ports: [(Int, Int)], state: String = "running",
        number: Int = 1, ip: String = "0.0.0.0"
    ) -> ContainerSummary {
        var labels: [String: String] = [:]
        if let project { labels["com.docker.compose.project"] = project }
        if let service { labels["com.docker.compose.service"] = service }
        if let folder { labels["com.docker.compose.project.working_dir"] = folder }
        labels["com.docker.compose.container-number"] = "\(number)"
        return ContainerSummary(
            Id: "\(name)-id", Names: ["/\(name)"], Image: "img", Created: number, Ports: ports.map { DockerPort(IP: ip, PrivatePort: $0.1, PublicPort: $0.0, Type: "tcp") },
            Labels: labels, State: state, Status: state == "running" ? "Up" : "Exited (0)")
    }

    func testRoutesNameWebServicesOfRunningContainers() {
        let folder = "/Users/me/shop/.worktrees/feature-x"
        let (projects, loose) = ComposeProjects.group([
            container("shop-web-1", project: "shop", service: "web", folder: folder, ports: [(18080, 80)]),
            container("shop-web-2", project: "shop", service: "web", folder: folder, ports: [(18081, 80)], number: 2),
            container("shop-db-1", project: "shop", service: "db", folder: folder, ports: [(15432, 5432)]),
            container("shop-api-1", project: "shop", service: "api", folder: folder, ports: [(19000, 9000), (13000, 3000)]),
            container("shop-old-1", project: "shop", service: "old", folder: folder, ports: [(17000, 80)], state: "exited"),
            container("scratch", ports: [(5173, 5173)], ip: "127.0.0.1"),
        ])
        let routes = DockerDomainNames.routes(projects: projects, loose: loose, checkouts: [folder: "feature-x"])
        XCTAssertEqual(routes.map(\.host).sorted(), ["api.feature-x.localhost", "scratch.localhost", "web.feature-x.localhost"])
        let web = routes.first { $0.host == "web.feature-x.localhost" }
        XCTAssertEqual(web?.port, 18080, "a service's first replica")
        XCTAssertEqual(routes.first { $0.host == "api.feature-x.localhost" }?.port, 13000, "3000 before 9000 inside")
        XCTAssertEqual(routes.first { $0.host == "scratch.localhost" }?.address, "127.0.0.1")
    }

    func testTwoProjectsOfOneFolderKeepTheirServicesApart() {
        let folder = "/x/app"
        let (projects, loose) = ComposeProjects.group([
            container("a-web-1", project: "a", service: "web", folder: folder, ports: [(1001, 80)]),
            container("b-web-1", project: "b", service: "web", folder: folder, ports: [(1002, 80)]),
        ])
        let hosts = DockerDomainNames.routes(projects: projects, loose: loose, checkouts: [folder: "app"]).map(\.host).sorted()
        XCTAssertEqual(hosts, ["web-b.app.localhost", "web.app.localhost"])
    }

    func testHostKeysAndLocalNames() {
        XCTAssertEqual(DockerDomainNames.hostKey("Web.Feature-X.localhost:8443"), "web.feature-x.localhost")
        XCTAssertEqual(DockerDomainNames.hostKey("web.localhost."), "web.localhost")
        XCTAssertNil(DockerDomainNames.hostKey("[::1]:8443"))
        XCTAssertTrue(DockerDomainNames.isLocalName("web.feature-x.localhost"))
        XCTAssertFalse(DockerDomainNames.isLocalName("example.com"))
        XCTAssertFalse(DockerDomainNames.isLocalName("localhost"))
        XCTAssertFalse(DockerDomainNames.isLocalName("-a.localhost"))
    }

    // MARK: The authority

    /// macOS's TLS evaluation, anchored to `ca` alone — nothing of the
    /// system's trust store is read or changed.
    nonisolated private static func evaluate(_ leaf: Data, chain: [Data] = [], host: String, anchor: Data) -> Bool {
        let certificates = ([leaf] + chain).compactMap { SecCertificateCreateWithData(nil, $0 as CFData) }
        var trust: SecTrust?
        guard SecTrustCreateWithCertificates(certificates as CFArray, SecPolicyCreateSSL(true, host as CFString), &trust) == errSecSuccess,
            let trust, let root = SecCertificateCreateWithData(nil, anchor as CFData)
        else { return false }
        SecTrustSetAnchorCertificates(trust, [root] as CFArray)
        SecTrustSetAnchorCertificatesOnly(trust, true)
        SecTrustSetNetworkFetchAllowed(trust, false)
        var error: CFError?
        return SecTrustEvaluateWithError(trust, &error)
    }

    func testALeafIsValidForItsNameUnderTheAuthorityOnly() throws {
        let ca = try DockerDomainCA.make()
        XCTAssertNotNil(SecCertificateCreateWithData(nil, ca.certificate as CFData), "the authority is DER macOS reads")
        let leaf = try ca.leaf(for: "web.feature-x.localhost")
        XCTAssertTrue(Self.evaluate(leaf.certificate, host: "web.feature-x.localhost", anchor: ca.certificate))
        XCTAssertFalse(Self.evaluate(leaf.certificate, host: "api.feature-x.localhost", anchor: ca.certificate), "another name")
        XCTAssertFalse(Self.evaluate(leaf.certificate, host: "web.feature-x.localhost", anchor: try DockerDomainCA.make().certificate), "another authority")
        // Name constraints: even trusted, it vouches for nothing outside .localhost.
        let outside = try ca.leaf(for: "example.com")
        XCTAssertFalse(Self.evaluate(outside.certificate, host: "example.com", anchor: ca.certificate))
        XCTAssertTrue(leaf.isFresh())
        XCTAssertFalse(leaf.isFresh(now: Date().addingTimeInterval(8 * 86_400)))
    }

    func testTheAuthorityKeyIsKeptByTheStoreAndNeverOnDisk() async throws {
        let keys = MemoryDockerDomainKeys()
        let trust = RecordingDockerDomainTrust()
        let domains = DockerDomains(keys: keys, trust: trust, names: DockerDomainNameStore(file: dir.appendingPathComponent("names.json")))
        let upstream = try Self.upstream("hi")
        defer { upstream.stop() }
        let (projects, loose) = ComposeProjects.group([container("shop-web-1", project: "shop", service: "web", folder: dir.path, ports: [(upstream.port, 80)])])
        domains.apply(.init(enabled: true, https: true, port: 0), projects: projects, loose: loose, remote: false)
        defer { domains.stop() }
        XCTAssertTrue(domains.status.isListening, "\(domains.status)")
        let ca = try XCTUnwrap(keys.stored, "made on first enable, kept in the store")
        XCTAssertEqual(domains.authorityCertificate, ca.certificate)
        XCTAssertTrue(trust.asked.isEmpty, "trust is the person's action, never done here")
        let raw = ca.key.rawRepresentation
        let pem = Data(ca.key.pemRepresentation.utf8)
        let der = ca.key.derRepresentation
        // The test's folder and the run's support folder, all of each.
        let files = Self.files(under: [dir!, AppEnvironment.supportDirectory])
        XCTAssertTrue(files.contains { $0.lastPathComponent == "names.json" }, "the walk saw the names written")
        for file in files {
            guard let data = try? Data(contentsOf: file) else { continue }
            XCTAssertNil(data.range(of: raw), "\(file.lastPathComponent) holds the key")
            XCTAssertNil(data.range(of: der), "\(file.lastPathComponent) holds the key")
            XCTAssertNil(data.range(of: pem), "\(file.lastPathComponent) holds the key")
            XCTAssertFalse(String(decoding: data, as: UTF8.self).contains("PRIVATE KEY"))
        }
        // Remove: the trust (recorded), then the key.
        await domains.removeAuthority()
        XCTAssertNil(keys.stored)
        XCTAssertEqual(trust.asked, ["untrust"])
        XCTAssertFalse(domains.hasAuthority)
    }

    func testTheQuestionsExplainBeforeAnythingChanges() {
        XCTAssertTrue(DockerDomains.trustQuestion.detail.contains("password"))
        XCTAssertTrue(DockerDomains.trustQuestion.detail.contains(".localhost"))
        XCTAssertTrue(DockerDomains.removeQuestion.destroys)
    }

    // MARK: The proxy

    nonisolated private static func upstream(_ body: String) throws -> APIMockServer {
        let server = APIMockServer(routes: [
            APIMock.Route(
                method: "GET", path: "/hello", name: "Hello",
                examples: [APIMock.Example(name: "x", status: 200, headers: [(name: "Content-Type", value: "text/plain")], body: Data(body.utf8))])
        ])
        try server.start()
        return server
    }

    private final class Anchored: NSObject, URLSessionDelegate, @unchecked Sendable {
        let anchor: Data
        init(_ anchor: Data) { self.anchor = anchor }

        func urlSession(_ session: URLSession, didReceive challenge: URLAuthenticationChallenge) async -> (
            URLSession.AuthChallengeDisposition, URLCredential?
        ) {
            guard let trust = challenge.protectionSpace.serverTrust, let root = SecCertificateCreateWithData(nil, anchor as CFData) else {
                return (.cancelAuthenticationChallenge, nil)
            }
            SecTrustSetAnchorCertificates(trust, [root] as CFArray)
            SecTrustSetAnchorCertificatesOnly(trust, true)
            var error: CFError?
            return SecTrustEvaluateWithError(trust, &error) ? (.useCredential, URLCredential(trust: trust)) : (.cancelAuthenticationChallenge, nil)
        }
    }

    nonisolated private static func get(_ url: String, anchor: Data? = nil) async throws -> (Int, String) {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.connectionProxyDictionary = [:]
        let session = URLSession(configuration: configuration, delegate: anchor.map(Anchored.init), delegateQueue: nil)
        defer { session.invalidateAndCancel() }
        let (data, response) = try await session.data(for: URLRequest(url: URL(string: url)!, timeoutInterval: 10))
        return ((response as? HTTPURLResponse)?.statusCode ?? 0, String(decoding: data, as: UTF8.self))
    }

    private func route(_ host: String, _ port: Int) -> DockerDomainRoute {
        DockerDomainRoute(host: host, port: port, container: host, containerName: host, containerPort: 80)
    }

    func testHTTPGoesByHostToItsUpstream() async throws {
        let web = try Self.upstream("from web")
        let api = try Self.upstream("from api")
        defer {
            web.stop()
            api.stop()
        }
        let proxy = DockerDomainProxy(scheme: .http, ca: nil)
        proxy.setRoutes([route("web.feature-x.localhost", web.port), route("api.feature-x.localhost", api.port)])
        let port = try proxy.start(port: 0)
        defer { proxy.stop() }
        var said = try await Self.get("http://web.feature-x.localhost:\(port)/hello")
        XCTAssertEqual(said.0, 200)
        XCTAssertEqual(said.1, "from web")
        said = try await Self.get("http://api.feature-x.localhost:\(port)/hello")
        XCTAssertEqual(said.1, "from api")
        said = try await Self.get("http://nope.feature-x.localhost:\(port)/hello")
        XCTAssertEqual(said.0, 404)
        XCTAssertTrue(said.1.contains("web.feature-x.localhost"), "the 404 names what is served: \(said.1)")
        // A name whose port answers nothing: 502, said.
        proxy.setRoutes([route("gone.localhost", 1)])
        said = try await Self.get("http://gone.localhost:\(port)/hello")
        XCTAssertEqual(said.0, 502)
    }

    func testHTTPSGoesBySNIToItsUpstreamWithTheAuthorityTrustedByTheClientAlone() async throws {
        let ca = try DockerDomainCA.make()
        let web = try Self.upstream("secure web")
        let api = try Self.upstream("secure api")
        defer {
            web.stop()
            api.stop()
        }
        let proxy = DockerDomainProxy(scheme: .https, ca: ca)
        proxy.setRoutes([route("web.feature-x.localhost", web.port), route("api.feature-x.localhost", api.port)])
        let port = try proxy.start(port: 0)
        defer { proxy.stop() }
        var said = try await Self.get("https://web.feature-x.localhost:\(port)/hello", anchor: ca.certificate)
        XCTAssertEqual(said.0, 200)
        XCTAssertEqual(said.1, "secure web")
        said = try await Self.get("https://api.feature-x.localhost:\(port)/hello", anchor: ca.certificate)
        XCTAssertEqual(said.1, "secure api")
        // Anchored to another authority, the client refuses it.
        do {
            _ = try await Self.get("https://web.feature-x.localhost:\(port)/hello", anchor: try DockerDomainCA.make().certificate)
            XCTFail("trusted by an authority that didn't sign it")
        } catch {}
    }

    func testItListensOnLoopbackOnly() throws {
        let proxy = DockerDomainProxy(scheme: .http, ca: nil)
        let port = try proxy.start(port: 0)
        defer { proxy.stop() }
        XCTAssertFalse(proxy.boundAddresses.isEmpty)
        XCTAssertTrue(proxy.boundAddresses.allSatisfy { ["127.0.0.1", "::1"].contains($0) }, "\(proxy.boundAddresses)")
        XCTAssertTrue(Self.connects("127.0.0.1", port))
        if let lan = Self.nonLoopbackAddress() {
            XCTAssertFalse(Self.connects(lan, port), "reached on \(lan)")
        }
    }

    func testOffMeansNothingListens() async throws {
        let domains = DockerDomains(
            keys: MemoryDockerDomainKeys(), trust: RecordingDockerDomainTrust(), names: DockerDomainNameStore(file: dir.appendingPathComponent("n.json")))
        let upstream = try Self.upstream("hi")
        defer { upstream.stop() }
        let (projects, loose) = ComposeProjects.group([container("web", ports: [(upstream.port, 80)])])
        // Off: no proxy, no names.
        domains.apply(.init(enabled: false, https: false, port: 0), projects: projects, loose: loose, remote: false)
        XCTAssertNil(domains.running)
        XCTAssertEqual(domains.status, .off)
        // On with nothing running: still nothing listens.
        domains.apply(.init(enabled: true, https: false, port: 0), projects: [], loose: [], remote: false)
        XCTAssertNil(domains.running)
        // On with a container: it listens, and the container has its URL.
        domains.apply(.init(enabled: true, https: false, port: 0), projects: projects, loose: loose, remote: false)
        let port = try XCTUnwrap(domains.running?.port)
        XCTAssertTrue(Self.connects("127.0.0.1", port))
        XCTAssertEqual(domains.url(for: loose[0])?.absoluteString, "http://web.localhost:\(port)")
        let said = try await Self.get("http://web.localhost:\(port)/hello")
        XCTAssertEqual(said.1, "hi")
        // A remote engine: none.
        domains.apply(.init(enabled: true, https: false, port: 0), projects: projects, loose: loose, remote: true)
        XCTAssertNil(domains.running)
        XCTAssertFalse(Self.connects("127.0.0.1", port))
        // Off again.
        domains.apply(.init(enabled: true, https: false, port: 0), projects: projects, loose: loose, remote: false)
        let again = try XCTUnwrap(domains.running?.port)
        domains.apply(.init(enabled: false, https: false, port: 0), projects: projects, loose: loose, remote: false)
        XCTAssertNil(domains.running)
        XCTAssertNil(domains.url(for: loose[0]))
        XCTAssertFalse(Self.connects("127.0.0.1", again), "the listener is gone")
    }

    func testATakenPortIsSaidAndNotRetriedUntilSomethingChanges() throws {
        let holder = DockerDomainProxy(scheme: .http, ca: nil)
        let port = try holder.start(port: 0)
        defer { holder.stop() }
        let domains = DockerDomains(
            keys: MemoryDockerDomainKeys(), trust: RecordingDockerDomainTrust(), names: DockerDomainNameStore(file: dir.appendingPathComponent("n.json")))
        let (projects, loose) = ComposeProjects.group([container("web", ports: [(1234, 80)])])
        domains.apply(.init(enabled: true, https: false, port: port), projects: projects, loose: loose, remote: false)
        guard case .failed(let why) = domains.status else { return XCTFail("\(domains.status)") }
        XCTAssertTrue(why.contains("\(port)"), why)
        XCTAssertNil(domains.running)
    }

    nonisolated private static func files(under roots: [URL]) -> [URL] {
        var files: [URL] = []
        for root in roots {
            guard let walker = FileManager.default.enumerator(at: root, includingPropertiesForKeys: nil) else { continue }
            while let file = walker.nextObject() as? URL { files.append(file) }
        }
        return files
    }

    // MARK: Sockets

    nonisolated private static func connects(_ host: String, _ port: Int) -> Bool {
        var hints = addrinfo(
            ai_flags: AI_NUMERICHOST, ai_family: AF_UNSPEC, ai_socktype: SOCK_STREAM, ai_protocol: 0, ai_addrlen: 0, ai_canonname: nil, ai_addr: nil,
            ai_next: nil)
        var result: UnsafeMutablePointer<addrinfo>?
        guard getaddrinfo(host, "\(port)", &hints, &result) == 0, let info = result else { return false }
        defer { freeaddrinfo(result) }
        let fd = socket(info.pointee.ai_family, SOCK_STREAM, 0)
        guard fd >= 0 else { return false }
        defer { close(fd) }
        return connect(fd, info.pointee.ai_addr, info.pointee.ai_addrlen) == 0
    }

    nonisolated private static func nonLoopbackAddress() -> String? {
        var list: UnsafeMutablePointer<ifaddrs>?
        guard getifaddrs(&list) == 0 else { return nil }
        defer { freeifaddrs(list) }
        var next = list
        while let entry = next {
            defer { next = entry.pointee.ifa_next }
            guard let address = entry.pointee.ifa_addr, address.pointee.sa_family == UInt8(AF_INET),
                entry.pointee.ifa_flags & UInt32(IFF_LOOPBACK) == 0, entry.pointee.ifa_flags & UInt32(IFF_UP) != 0
            else { continue }
            var host = [CChar](repeating: 0, count: Int(NI_MAXHOST))
            guard getnameinfo(address, socklen_t(address.pointee.sa_len), &host, socklen_t(host.count), nil, 0, NI_NUMERICHOST) == 0 else { continue }
            return String(cString: host)
        }
        return nil
    }
}
