import XCTest

@testable import OvertermDatabase

/// MongoDB's and DocumentDB's Server page (`MongoOps`), for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md). Documents are given as the
/// mongo shell writes them, read by `MongoShellParser` (Rust: its port).
final class DatabaseMongoMonitoringAnswerTests: XCTestCase {
    private typealias J = MonitoringJSON

    private func document(_ text: String) -> BSONDocument {
        var parser = MongoShellParser(text)
        return (try? parser.value())?.document ?? [:]
    }

    private func documents(_ text: String) -> [BSONDocument] {
        var parser = MongoShellParser(text)
        return (try? parser.value())?.array?.compactMap(\.document) ?? []
    }

    func testOverview() {
        let statuses = [
            "{ version: '7.0.12', process: 'mongod', host: 'db-1:27017', uptime: 90061.5, connections: { current: NumberInt(12), available: NumberInt(838848), totalCreated: NumberLong(345) }, opcounters: { insert: NumberLong(10), query: NumberLong(200), update: 3, delete: 0, getmore: 7, command: NumberLong(5000) }, wiredTiger: { cache: { 'bytes currently in the cache': 104857600, 'maximum bytes configured': 1073741824 } }, mem: { resident: NumberInt(512) }, network: { bytesIn: NumberLong(1048576), bytesOut: NumberLong(2097152) } }",
            "{ version: '', uptime: 'x', connections: { available: 5 }, opcounters: {}, wiredTiger: { cache: { 'bytes currently in the cache': 1, 'maximum bytes configured': 0 } }, network: { bytesIn: 5 } }",
            "{}",
        ]
        let hellos = [
            "{ msg: 'isdbgrid' }", "{ setName: 'rs0', isWritablePrimary: true, hosts: ['a:1', 'b:2', 'c:3'] }", "{ setName: 'rs0', ismaster: 0 }",
            "{ setName: 'rs0', ismaster: 1 }", "{}",
        ]
        var cases: [SharedAnswers.Case] = []
        for status in statuses {
            for hello in hellos {
                for kind in [DatabaseKind.mongodb, .documentdb] where kind == .mongodb || hello == "{}" {
                    cases.append(
                        SharedAnswers.Case(
                            ["status": status, "hello": hello, "documentdb": kind == .documentdb],
                            J.overview(MongoOps.overview(status: document(status), hello: document(hello), kind: kind))))
                }
            }
        }
        SharedAnswers.check("database", "monitoring-mongo-overview", cases)
    }

    private let operations = """
        [
          { opid: NumberInt(101), active: true, op: 'update', ns: 'shop.orders', client: '10.0.0.2:5555', connectionId: NumberInt(7), appName: 'worker',
            effectiveUsers: [{ user: 'ot', db: 'admin' }], microsecs_running: NumberLong(2500000), waitingForLock: true,
            locks: { Global: 'w', Database: 'w', Collection: 'w' },
            command: { update: 'orders', updates: [{ q: { _id: 1 }, u: { $set: { a: 1 } } }], lsid: { id: 1 }, $db: 'shop', $clusterTime: {} } },
          { opid: NumberInt(102), active: true, op: 'command', ns: 'shop.$cmd', client_s: '10.0.0.3:5556', connectionId: NumberInt(8), secs_running: NumberInt(40),
            locks: { Global: 'w', Database: 'W' }, command: { createIndexes: 'orders', indexes: [{ key: { a: 1 } }] }, user: 'admin' },
          { opid: NumberInt(103), active: true, op: 'command', ns: 'other.x', client: 'c', connectionId: NumberInt(9), secs_running: NumberInt(90),
            locks: { Database: 'X' }, command: { compact: 'x' } },
          { opid: NumberInt(104), active: true, op: 'command', ns: '', client: 'd', connectionId: NumberInt(10), secs_running: NumberInt(10),
            locks: { Global: 'W' }, command: { fsync: 1, lock: true } },
          { opid: 'shard01:555', active: false, client: 'e', connectionId: NumberInt(11), type: 'idleSession' },
          { opid: NumberLong(106), active: true, desc: 'TTLMonitor', op: 'none' },
          { opid: NumberInt(107), active: true, op: 'command', ns: 'admin.$cmd', client: 'f', connectionId: NumberInt(12), waitingForFlowControl: true,
            command: { createUser: 'bob', pwd: 'secret', roles: [{ role: 'read', db: 'x', password: 'p' }], customData: { apiKey: 'k', key: 'v' } } },
          { opid: NumberInt(108), active: true, op: 'query', ns: 'shop.orders', client: 'g', connectionId: NumberInt(13), waitingForLock: true },
          { opid: NumberInt(109), active: true, op: 'query', ns: '.weird', client: 'h', connectionId: NumberInt(14), query: { find: 'weird' } },
          { active: true }
        ]
        """

    func testActivityAndLocks() {
        var cases: [SharedAnswers.Case] = []
        for own in [7, nil] as [Int?] {
            cases.append(
                SharedAnswers.Case(
                    ["operations": operations, "own": own.map { $0 as Any } ?? NSNull()],
                    MongoOps.activity(documents(operations), own: own).map(J.session)))
        }
        cases.append(SharedAnswers.Case(["operations": "[]", "own": NSNull()], [Any]()))
        SharedAnswers.check("database", "monitoring-mongo-activity", cases)
        SharedAnswers.check(
            "database", "monitoring-mongo-locks",
            [operations, "[]"].map { SharedAnswers.Case($0, MongoOps.locks(documents($0)).map(J.lock)) })
        let sessions = [
            DatabaseActivity(id: "101", user: "ot@admin", database: "shop", client: "10.0.0.2:5555", statement: "{ update: 'orders' }"),
            DatabaseActivity(id: "shard01:555"), DatabaseActivity(id: "99999999999"),
        ]
        SharedAnswers.check(
            "database", "monitoring-mongo-stops",
            sessions.map { SharedAnswers.Case(J.session($0), (MongoDriver.sessionStops(for: $0, kind: .mongodb) ?? []).map(J.stop)) })
    }

    func testSlowQueries() {
        let profiled = """
            [
              { ns: 'shop.orders', op: 'query', millis: 120, nreturned: 10, user: 'ot@admin', command: { find: 'orders', filter: { a: 5, b: { $gt: 2 } }, lsid: {}, batchSize: 10, comment: 'x' } },
              { ns: 'shop.orders', op: 'query', millis: 80, nreturned: 3, command: { find: 'orders', filter: { a: 9, b: { $gt: 7 } } } },
              { ns: 'shop.orders', op: 'query', millis: 30, queryHash: 'ABCD', command: { find: 'orders', filter: { z: 1 } } },
              { ns: 'shop.orders', op: 'query', millis: 20, queryHash: 'ABCD', command: { find: 'orders', filter: { y: [1, 2], w: [] } } },
              { ns: '', op: 'command', millis: 1.5, command: {} },
              { millis: 'x' }
            ]
            """
        SharedAnswers.check(
            "database", "monitoring-mongo-profiled",
            [profiled, "[]"].map { SharedAnswers.Case($0, MongoOps.profiled(documents($0)).map(J.slow)) })
        let stats = """
            [
              { queryShapeHash: 'H1', key: { queryShape: { cmdNs: { db: 'shop', coll: 'orders' }, command: 'find', filter: { a: '?number' }, password: 'x' } },
                metrics: { execCount: NumberLong(20), totalExecMicros: { sum: NumberLong(4000000) }, docsReturned: { sum: NumberLong(100) } } },
              { key: { client: { application: { name: 'app' } } }, metrics: { execCount: 0 } },
              {}
            ]
            """
        SharedAnswers.check(
            "database", "monitoring-mongo-query-stats",
            [stats, "[]"].map { SharedAnswers.Case($0, MongoOps.queryStats(documents($0)).map(J.slow)) })
    }

    func testSizes() {
        let replies = [
            "{ databases: [{ name: 'shop', sizeOnDisk: NumberLong(81920), empty: false }, { name: 'empty', sizeOnDisk: 0, empty: true }, { name: 'logs', sizeOnDisk: 1.5e9 }, { sizeOnDisk: 5 }] }",
            "{}",
        ]
        SharedAnswers.check(
            "database", "monitoring-mongo-databases",
            replies.map { SharedAnswers.Case($0, J.sizes(DatabaseSizes(databases: MongoOps.databases(document($0))))) })
        let stats: [[String]] = [
            [
                "orders", "{ count: NumberInt(1), size: NumberInt(2048), storageSize: NumberInt(4096), indexSizes: { _id_: NumberInt(8192), a_1: 1024 } }",
                "users", "{ count: 10, size: 300 }", "logs", "{ count: NumberLong(5000), size: NumberLong(1000000), storageSize: NumberLong(500000), indexSizes: {} }",
            ],
            [],
        ]
        SharedAnswers.check(
            "database", "monitoring-mongo-collections",
            stats.map { list in
                let pairs = stride(from: 0, to: list.count, by: 2).map { (list[$0], document(list[$0 + 1])) }
                let (tables, indexes) = MongoOps.collections(pairs, database: "shop")
                return SharedAnswers.Case(list, J.sizes(DatabaseSizes(tables: tables, indexes: indexes)))
            })
        let ids = ["12", "-5", "4294967296", "shard01:555", "", "1e3"]
        SharedAnswers.check("database", "monitoring-mongo-operation-ids", ids.map { SharedAnswers.Case($0, MongoOps.operationID($0).shell) })
    }
}
