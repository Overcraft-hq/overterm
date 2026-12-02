import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermDatabase
@testable import OvertermKubernetes

/// K8S-N2: a bound checkout's named forward set — kept in the support
/// folder, started with one press, a port another worktree holds moved to
/// a free one, the addresses offered to the API environment and the
/// Database form.
@MainActor
final class KubeForwardSetTests: XCTestCase {
    private var folder: URL!

    override func setUp() async throws {
        folder = FileManager.default.temporaryDirectory.appendingPathComponent("kube-forward-sets-\(UUID().uuidString)")
    }

    override func tearDown() async throws {
        if let folder { try? FileManager.default.removeItem(at: folder) }
    }

    private static func context(_ name: String, production: Bool = false) -> KubeContext {
        KubeContext(
            name: name, cluster: name, server: "http://127.0.0.1:1", namespace: "shop", user: "anonymous", auth: KubeAuth.none, file: nil,
            contextClass: production ? .production : .remote, settings: KubeContextSettings())
    }

    private static let shop = "/work/shop"
    private static let fix = "/work/shop-fix"

    private static func entry(_ target: KubeForwardTarget, _ remote: Int, local: Int, context: String = "fake-dev") -> KubeForwardSet.Entry {
        KubeForwardSet.Entry(context: context, namespace: "shop", target: target, remotePort: remote, localPort: local)
    }

    private static func running(_ target: KubeForwardTarget, _ remote: Int, local: Int, checkout: String?) -> KubeForward {
        var spec = KubeForwardSpec(context: "fake-dev", namespace: "shop", target: target, remotePort: remote, localPort: local)
        spec.checkout = checkout
        return KubeForward(spec: spec, state: .forwarding(pod: "\(target.name)-0", pid: 4242), pod: "\(target.name)-0", podPort: remote)
    }

    private static func usable(_ name: String) -> KubeForwardSetPlan.ContextState { name == "fake-dev" ? .usable : .missing }

    // MARK: The plan

    func testAFreePortIsKeptAndAnotherWorktreesPortMovesToAFreeOneSayingWhoHoldsIt() {
        let set = KubeForwardSet(
            checkout: Self.fix, name: "shop forwards", entries: [Self.entry(.service("web"), 80, local: 8080), Self.entry(.pod("db-0"), 5432, local: 5432)])
        // shop's own set forwards web on 8080 already.
        let other = Self.running(.service("web"), 80, local: 8080, checkout: Self.shop)
        let steps = KubeForwardSetPlan.plan(set, forwards: [other], context: Self.usable, isBound: { $0 == 8080 }, random: { 31000 })
        XCTAssertEqual(steps.count, 2)
        guard case .start(_, let web, let held) = steps[0] else { return XCTFail("\(steps[0])") }
        XCTAssertEqual(web, 31000, "another worktree's port: a free one")
        XCTAssertEqual(held, "held by shop")
        XCTAssertEqual(steps[0].note, "8080 is held by shop — on 31000 instead")
        XCTAssertEqual(steps[1], .start(Self.entry(.pod("db-0"), 5432, local: 5432), localPort: 5432, held: nil), "a free port is its own")
        XCTAssertNil(steps[1].note)
    }

    func testTwoEntriesNeverGetTheSamePortAndSomethingElseOnTheMacIsSaid() {
        let set = KubeForwardSet(
            checkout: Self.shop, name: "s", entries: [Self.entry(.service("web"), 80, local: 9000), Self.entry(.service("api"), 80, local: 9000)])
        var draws = [32001, 32002].makeIterator()
        let steps = KubeForwardSetPlan.plan(set, forwards: [], context: Self.usable, isBound: { _ in false }, random: { draws.next() ?? 33000 })
        XCTAssertEqual(steps.map(\.entry.target), [.service("web"), .service("api")])
        guard case .start(_, 9000, nil) = steps[0], case .start(_, 32001, let held) = steps[1] else { return XCTFail("\(steps)") }
        XCTAssertEqual(held, "taken by svc/web:80 of this set")
        let bound = KubeForwardSetPlan.plan(
            KubeForwardSet(checkout: Self.shop, name: "s", entries: [Self.entry(.service("web"), 80, local: 9000)]), forwards: [], context: Self.usable,
            isBound: { $0 == 9000 }, random: { 32005 })
        XCTAssertEqual(bound.first?.note, "9000 is in use on this Mac — on 32005 instead")
    }

    func testOneRunningForThisCheckoutOrThePageIsKeptAndAnotherWorktreesIsNeverShared() {
        let set = KubeForwardSet(checkout: Self.shop, name: "s", entries: [Self.entry(.service("web"), 80, local: 8080)])
        let mine = Self.running(.service("web"), 80, local: 8080, checkout: Self.shop)
        XCTAssertEqual(KubeForwardSetPlan.plan(set, forwards: [mine], context: Self.usable, isBound: { _ in true }), [.running(set.entries[0], mine.id)])
        let page = Self.running(.service("web"), 80, local: 8080, checkout: nil)
        XCTAssertEqual(KubeForwardSetPlan.plan(set, forwards: [page], context: Self.usable, isBound: { _ in true }), [.running(set.entries[0], page.id)])
        let theirs = Self.running(.service("web"), 80, local: 8080, checkout: Self.fix)
        guard case .start(_, 31500, "held by shop-fix") = KubeForwardSetPlan.plan(set, forwards: [theirs], context: Self.usable, isBound: { $0 == 8080 }, random: { 31500 })[0]
        else { return XCTFail("its own forward, on a free port") }
        var stopped = mine
        stopped.state = .stopped("kept")
        guard case .start(_, 8080, nil) = KubeForwardSetPlan.plan(set, forwards: [stopped], context: Self.usable, isBound: { _ in false })[0] else {
            return XCTFail("a stopped one is started again on its port")
        }
    }

    func testProductionAGoneContextAndARefusalAreSkippedSayingWhy() {
        let set = KubeForwardSet(
            checkout: Self.shop, name: "s",
            entries: [
                Self.entry(.service("web"), 80, local: 8080, context: "prod"), Self.entry(.service("web"), 80, local: 8081, context: "gone"),
                Self.entry(.service("web"), 80, local: 8082, context: "locked"),
            ])
        let steps = KubeForwardSetPlan.plan(
            set, forwards: [],
            context: { name in
                switch name {
                case "prod": .production
                case "locked": .refused("port-forward is off for locked")
                default: .missing
                }
            }, isBound: { _ in false })
        XCTAssertEqual(
            steps.map(\.note),
            [
                "prod is production: forward it from the page, where it is asked", "gone is no longer in the kubeconfig", "port-forward is off for locked",
            ])
    }

    // MARK: Kept

    func testTheSetsAreKeptInTheSupportFolder0600ByCheckoutWithNoPodOrTab() throws {
        let file = folder.appendingPathComponent("Kubernetes/forward-sets.json")
        let sets = KubeForwardSets(file: file)
        let made = sets.save(
            running: [
                Self.running(.service("web"), 80, local: 8080, checkout: nil), Self.running(.service("web"), 80, local: 8081, checkout: nil),
                Self.running(.pod("db-0"), 5432, local: 5432, checkout: Self.shop), Self.running(.service("api"), 80, local: 9000, checkout: Self.fix),
            ], checkout: Self.shop)
        XCTAssertEqual(made?.name, "shop forwards")
        XCTAssertEqual(made?.entries.map(\.said), ["svc/web:80", "pod/db-0:5432"], "the same thing once; another worktree's never")
        sets.rename(Self.shop, to: "  dev  ")
        let read = KubeForwardSets(file: file)
        XCTAssertEqual(read.set(for: Self.shop)?.name, "dev")
        XCTAssertEqual(read.set(for: Self.shop)?.entries, made?.entries)
        XCTAssertEqual(try FileManager.default.attributesOfItem(atPath: file.path)[.posixPermissions] as? Int, 0o600)
        let text = try String(contentsOf: file, encoding: .utf8)
        XCTAssertFalse(text.contains("db-0-0") || text.contains("\"tab\"") || text.contains("4242"), text)
        read.remove(Self.shop)
        XCTAssertFalse(FileManager.default.fileExists(atPath: file.path), "nothing kept, no file")
        XCTAssertNil(sets.save(running: [], checkout: Self.shop), "nothing running, no set")
    }

    func testAForwardsCheckoutIsKeptForTheNextRun() {
        let file = folder.appendingPathComponent("forwards.json")
        var spec = KubeForwardSpec(context: "fake-dev", namespace: "shop", target: .service("web"), remotePort: 80, localPort: 8080)
        spec.checkout = Self.shop
        KubeForwardStore.save([spec, KubeForwardSpec(context: "fake-dev", namespace: "shop", target: .pod("x"), remotePort: 1, localPort: 2)], to: file)
        XCTAssertEqual(KubeForwardStore.load(from: file).map(\.checkout), [Self.shop, nil])
    }

    // MARK: Offered

    func testAnHTTPForwardIsAnAPIVariableAndADatabasesAConnection() {
        let web = Self.running(.service("api-gateway"), 80, local: 31000, checkout: Self.shop)
        XCTAssertEqual(KubeForwardSetOffer.offers(for: web), [.apiVariable(name: "apiGatewayUrl", value: "http://127.0.0.1:31000")])
        var tls = Self.running(.service("api-gateway"), 443, local: 31001, checkout: Self.shop)
        tls.spec.https = true
        XCTAssertEqual(KubeForwardSetOffer.offers(for: tls, among: [web, tls]), [.apiVariable(name: "apiGateway443Url", value: "https://127.0.0.1:31001")])
        let db = Self.running(.pod("db-0"), 5432, local: 31002, checkout: Self.shop)
        XCTAssertEqual(KubeForwardSetOffer.offers(for: db), [.database(kind: .postgres, host: "127.0.0.1", port: 31002, name: "db-0 · fake-dev")])
        var cache = Self.running(.service("cache"), 80, local: 31003, checkout: Self.shop)
        cache.podPort = 6379
        XCTAssertEqual(KubeForwardSetOffer.offers(for: cache).first?.title, "New Database Connection…", "the pod's port says it")
        XCTAssertEqual(KubeForwardSetOffer.variableName(.service("9lives"), port: nil), "service9livesUrl")
    }

    // MARK: Start and Stop over the forwards

    func testStartForwardsEveryEntryAsTheCheckoutsAndStopEndsOnlyThose() {
        let forwards = KubeForwards(client: { _ in nil }, canI: { _, _ in .yes }, launch: { _, _, _ in throw KubeForwardFailure.stops("not here") })
        let dev = Self.context("fake-dev")
        let list = KubeContextList(contexts: [dev, Self.context("prod", production: true)], current: "fake-dev")
        // Another worktree's set holds 8080.
        var theirs = KubeForwardSpec(context: "fake-dev", namespace: "shop", target: .service("web"), remotePort: 80, localPort: 8080)
        theirs.checkout = Self.fix
        forwards.start(theirs, in: dev)
        let page = forwards.start(KubeForwardSpec(context: "fake-dev", namespace: "shop", target: .pod("other"), remotePort: 1, localPort: 31999), in: dev)
        let sets = KubeForwardSets(file: nil)
        sets.save(
            KubeForwardSet(
                checkout: Self.shop, name: "dev",
                entries: [Self.entry(.service("web"), 80, local: 8080), Self.entry(.pod("db-0"), 5432, local: 5432), Self.entry(.service("web"), 80, local: 8090, context: "prod")]))
        let steps = sets.start(Self.shop, forwards: forwards, contexts: list, isBound: { _ in false }, random: { 30500 })
        let mine = sets.forwards(of: Self.shop, in: forwards)
        XCTAssertEqual(mine.map(\.spec.localPort), [30500, 5432], "8080 is shop-fix's: moved")
        XCTAssertEqual(mine.map(\.spec.target), [.service("web"), .pod("db-0")])
        XCTAssertEqual(steps.count, 3)
        XCTAssertEqual(sets.notes[Self.shop], ["svc/web:80: 8080 is held by shop-fix — on 30500 instead", "svc/web:80: prod is production: forward it from the page, where it is asked"])
        sets.stop(Self.shop, forwards: forwards)
        XCTAssertTrue(sets.forwards(of: Self.shop, in: forwards).isEmpty)
        XCTAssertNotNil(forwards.forward(page), "the page's own forward is left")
        XCTAssertEqual(forwards.forwards.filter { $0.spec.checkout == Self.fix }.count, 1, "another worktree's is left")
        forwards.stopAll()
    }
}
