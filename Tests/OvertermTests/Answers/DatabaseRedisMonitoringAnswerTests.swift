import XCTest

@testable import OvertermDatabase

/// Redis's Server page (`RedisOps`, `RedisInfo`, `RedisClients`), for the
/// Rust side (`SharedAnswers`, docs/rust-answers.md).
final class DatabaseRedisMonitoringAnswerTests: XCTestCase {
    private typealias J = MonitoringJSON

    func testOverview() {
        let infos = [
            "# Server\r\nredis_version:7.2.4\r\nredis_mode:standalone\r\nuptime_in_seconds:90061\r\n# Clients\r\nconnected_clients:3\r\nblocked_clients:1\r\n"
                + "# Memory\r\nused_memory_human:1.05M\r\nmaxmemory:104857600\r\n# Stats\r\ninstantaneous_ops_per_sec:12\r\ntotal_commands_processed:4567\r\n"
                + "keyspace_hits:90\r\nkeyspace_misses:10\r\nevicted_keys:5\r\n# Replication\r\nrole:master\r\nconnected_slaves:2\r\n"
                + "# Keyspace\r\ndb0:keys=10,expires=2,avg_ttl=0\r\ndb3:keys=5,expires=0,avg_ttl=0\r\n",
            "valkey_version:8.0.1\nredis_version:7.2.4\nuptime_in_seconds:42\nconnected_clients:1\nused_memory_human:900K\nmaxmemory:0\nkeyspace_hits:0\nkeyspace_misses:0\nevicted_keys:0\nblocked_clients:0\nrole:slave\ndb0:keys=1\n",
            "", "dbx:keys=3\ndb1:expires=4\n",
        ]
        let maxes: [Int?] = [10000, nil]
        var cases: [SharedAnswers.Case] = []
        for info in infos {
            for max in maxes {
                cases.append(
                    SharedAnswers.Case(
                        ["info": info, "max-clients": max.map { $0 as Any } ?? NSNull()],
                        J.overview(RedisOps.overview(RedisInfo(info), maxClients: max))))
            }
        }
        SharedAnswers.check("database", "monitoring-redis-overview", cases)
    }

    func testActivity() {
        let lists = [
            "id=3 addr=10.0.0.2:5555 laddr=10.0.0.1:6379 fd=8 name=worker age=10 idle=0 flags=N db=0 sub=0 psub=0 cmd=client|list user=default\n"
                + "id=4 addr=10.0.0.3:5556 name= idle=12 flags=b db=1 cmd=blpop user=app\n" + "id=5 addr=x flags=P idle=1 cmd=psubscribe\n"
                + "id=6 flags=N sub=2 idle=0 cmd=subscribe\n" + "id=7 flags=S idle=0 cmd=replconf\n" + "id=8 flags=O cmd=exec idle=0\n"
                + "id=9 cmd=monitor idle=3\n" + "id=10 cmd=NULL idle=x\n" + "addr=nobody\n" + "\n" + "id=11 broken=a=b novalue cmd=get\r\n",
            "",
        ]
        var cases: [SharedAnswers.Case] = []
        for list in lists {
            for own in ["3", nil] as [String?] {
                cases.append(
                    SharedAnswers.Case(
                        ["list": list, "own": own.map { $0 as Any } ?? NSNull()],
                        RedisOps.activity(RedisClients.parse(list), own: own).map(J.session)))
            }
        }
        SharedAnswers.check("database", "monitoring-redis-activity", cases)
        let sessions = [DatabaseActivity(id: "4", user: "app", client: "10.0.0.3:5556", application: "worker"), DatabaseActivity(id: "9")]
        SharedAnswers.check(
            "database", "monitoring-redis-stops",
            sessions.map { SharedAnswers.Case(J.session($0), (RedisDriver.sessionStops(for: $0, kind: .redis) ?? []).map(J.stop)) })
    }

    func testSlowQueries() {
        let entries: [[(Int, String)]] = [
            [
                (12000, "KEYS *"), (3000, "AUTH secret"), (8000, "KEYS *"), (1500, "AUTH other"), (700, "HELLO 3 AUTH default pw"),
                (900, "ACL SETUSER alice on >pw1 <pw2 #abc !def ~* \"+@all\""), (100, "CONFIG SET requirepass x"), (50, "MIGRATE h 1 k 0 5 AUTH p"),
                (25, "GET \"unclosed"),
            ],
            [],
        ]
        SharedAnswers.check(
            "database", "monitoring-redis-slow",
            entries.map { list in
                let parsed = list.enumerated().map { index, entry in
                    RedisSlowEntry(id: index, date: Date(timeIntervalSince1970: 0), micros: entry.0, command: entry.1, client: "")
                }
                return SharedAnswers.Case(list.map { ["micros": $0.0, "command": $0.1] }, RedisOps.slowQueries(parsed).map(J.slow))
            })
    }
}
