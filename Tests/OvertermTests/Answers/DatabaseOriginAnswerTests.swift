import XCTest

@testable import OvertermDatabase

/// Where a saved connection came from (`DatabaseOrigin`), for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): the field `connections.json`
/// keeps read, said and written back; two origins compared.
final class DatabaseOriginAnswerTests: XCTestCase {
    static let origins: [String] = [
        #"{"kind":"compose","project":"shop","service":"db","folder":"/repo/shop"}"#,
        #"{"kind":"compose","project":"shop","service":"db"}"#,
        #"{"kind":"compose","project":"shop","service":"db","folder":""}"#,
        #"{"kind":"compose","project":"shop","service":"db","folder":"/repo/shop","engine":"build.example.com"}"#,
        #"{"kind":"compose","project":"shop"}"#,
        #"{"kind":"compose","project":"","service":"db"}"#,
        #"{"kind":"compose","project":5,"service":"db"}"#,
        #"{"kind":"container","name":"pg"}"#,
        #"{"kind":"container","name":"pg","engine":"10.0.0.5"}"#,
        #"{"kind":"container","name":"pg","engine":""}"#,
        #"{"kind":"container"}"#,
        #"{"kind":"pod","context":"dev","namespace":"shop","owner":"deployment","name":"db","port":5432}"#,
        #"{"kind":"pod","context":"dev","namespace":"shop","owner":"statefulset","name":"db","pod":"db-0","port":5432}"#,
        #"{"kind":"pod","context":"dev","namespace":"shop","owner":"service","name":"db","port":5432,"engine":"x"}"#,
        #"{"kind":"pod","context":"dev","namespace":"shop","owner":"pod","name":"db-7f9","port":6379}"#,
        #"{"kind":"pod","context":"dev","namespace":"shop","owner":"replicaset","name":"db","port":5432}"#,
        #"{"kind":"pod","context":"dev","namespace":"shop","owner":"deployment","name":"db","port":0}"#,
        #"{"kind":"pod","context":"dev","namespace":"shop","owner":"deployment","name":"db","port":65536}"#,
        #"{"kind":"pod","context":"dev","namespace":"shop","owner":"deployment","name":"db","port":"5432"}"#,
        #"{"kind":"pod","context":"dev","namespace":"shop","owner":"deployment","name":"db","port":5432.0}"#,
        #"{"kind":"pod","context":"dev","namespace":"shop","owner":"deployment","name":"db","port":5432.5}"#,
        #"{"kind":"pod","context":"dev","namespace":"shop","owner":"deployment","name":"db","port":true}"#,
        #"{"kind":"pod","context":"","namespace":"shop","owner":"deployment","name":"db","port":5432}"#,
        #"{"kind":"vm","name":"x"}"#,
        #"{"name":"x"}"#,
        #"{"kind":"container","name":"pg","extra":{"b":[1,2.5,"x",null,false]}}"#,
        #""somewhere""#,
        #"[1,2]"#,
        #"7"#,
    ]

    private static func read(_ text: String) -> DatabaseOrigin? {
        try? JSONDecoder().decode(DatabaseOrigin.self, from: Data(text.utf8))
    }

    private static func place(_ place: DatabaseOrigin.Place?) -> Any {
        switch place {
        case .compose(let project, let service, let folder)?: ["compose": [project, service, folder]]
        case .container(let name)?: ["container": name]
        case .pod(let pod)?:
            [
                "pod": [
                    "context": pod.context, "namespace": pod.namespace, "owner": pod.owner.rawValue, "name": pod.name, "pod": pod.pod as Any? ?? NSNull(),
                    "port": pod.port,
                ] as [String: Any]
            ]
        case nil: NSNull()
        }
    }

    private static func written(_ origin: DatabaseOrigin) -> Any {
        guard let data = try? JSONEncoder().encode(origin), let object = try? JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed]) else {
            return "not written"
        }
        return object
    }

    private static func described(_ origin: DatabaseOrigin) -> [String: Any] {
        [
            "place": place(origin.place), "engine": origin.engine as Any? ?? NSNull(), "said": origin.said, "formNote": origin.formNote,
            "stack": origin.stack.map { [$0.folder, $0.service] as Any } ?? NSNull(), "isPod": origin.isPod, "written": written(origin),
        ]
    }

    func testAnOriginRead() {
        SharedAnswers.check(
            "database", "origin-read",
            Self.origins.map { text in
                SharedAnswers.Case(["origin": text], Self.read(text).map { Self.described($0) as Any } ?? NSNull())
            })
    }

    /// Made by the app: what it writes.
    func testAnOriginMade() {
        typealias Pod = DatabaseOrigin.Pod
        let made: [(String, DatabaseOrigin)] = [
            ("compose", DatabaseOrigin(.compose(project: "shop", service: "db", folder: "/repo/shop"))),
            ("compose, no folder", DatabaseOrigin(.compose(project: "shop", service: "db", folder: ""))),
            ("compose, remote", DatabaseOrigin(.compose(project: "shop", service: "db", folder: "/srv/shop"), engine: "build.example.com")),
            ("container", DatabaseOrigin(.container(name: "pg"))),
            ("container, remote", DatabaseOrigin(.container(name: "pg"), engine: "10.0.0.5")),
            ("pod", DatabaseOrigin(.pod(Pod(context: "dev", namespace: "shop", owner: .deployment, name: "db", port: 5432)))),
            ("pod of a set", DatabaseOrigin(.pod(Pod(context: "dev", namespace: "shop", owner: .statefulset, name: "db", pod: "db-0", port: 5432)))),
            ("pod by its service", DatabaseOrigin(.pod(Pod(context: "prod/eu", namespace: "a b", owner: .service, name: "pg", port: 15432)))),
            ("pod alone", DatabaseOrigin(.pod(Pod(context: "kind-fake", namespace: "default", owner: .pod, name: "redis-0", port: 6379)))),
        ]
        SharedAnswers.check("database", "origin-made", made.map { SharedAnswers.Case(["made": $0.0], Self.described($0.1)) })
    }

    /// Two origins: the same database, and whether a connection from the
    /// first says it came from elsewhere than the second.
    func testTwoOriginsCompared() {
        let pairs: [(String?, String?)] = [
            (Self.origins[0], Self.origins[0]),
            (Self.origins[0], Self.origins[1]),
            (Self.origins[1], Self.origins[2]),
            (Self.origins[0], Self.origins[3]),
            (Self.origins[7], Self.origins[8]),
            (Self.origins[7], Self.origins[9]),
            (Self.origins[7], Self.origins[25]),
            (Self.origins[11], Self.origins[19]),
            (Self.origins[11], Self.origins[13]),
            (Self.origins[12], #"{"kind":"pod","context":"dev","namespace":"shop","owner":"statefulset","name":"db","pod":"db-1","port":5432}"#),
            (Self.origins[12], #"{"kind":"pod","context":"dev","namespace":"shop","owner":"statefulset","name":"db","port":5432,"engine":"y"}"#),
            (Self.origins[11], #"{"kind":"pod","context":"dev","namespace":"shop","owner":"deployment","name":"db","port":5433}"#),
            (Self.origins[0], Self.origins[7]),
            (Self.origins[23], Self.origins[23]),
            (Self.origins[0], Self.origins[23]),
            (Self.origins[23], Self.origins[0]),
            (Self.origins[0], nil),
            (nil, Self.origins[0]),
            (nil, nil),
        ]
        SharedAnswers.check(
            "database", "origin-same",
            pairs.map { first, second in
                let one = first.flatMap(Self.read), other = second.flatMap(Self.read)
                var connection = DatabaseConnection(name: "x", kind: .postgres)
                connection.origin = one
                let input: [String: Any] = ["first": first as Any? ?? NSNull(), "second": second as Any? ?? NSNull()]
                let same: Any = one.map { $0.isSame(as: other) as Any } ?? NSNull()
                return SharedAnswers.Case(input, ["same": same, "elsewhere": connection.isFromElsewhere(than: other)])
            })
    }
}
