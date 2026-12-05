import Foundation
import XCTest

@testable import OvertermDatabase

/// TAIL (KAFKA-7): the console's words, where a tail starts and goes on,
/// a record as a log line, the follower keeping what a self-placed source
/// brings; against a broker with `Scripts/database-test-servers.sh kafka`
/// and OVERTERM_DB_TESTS=1.
final class KafkaTailTests: XCTestCase {
    private let utc = TimeZone(secondsFromGMT: 0)!

    func testCommands() throws {
        XCTAssertEqual(try KafkaText.parse("tail orders"), .tail(topic: "orders", partition: nil, from: .latest))
        XCTAssertEqual(try KafkaText.parse("TAIL orders PARTITION 2 FROM 42"), .tail(topic: "orders", partition: 2, from: .offset(42)))
        XCTAssertEqual(try KafkaText.parse("TAIL \"my topic\" FROM BEGINNING"), .tail(topic: "my topic", partition: nil, from: .beginning))
        XCTAssertEqual(try KafkaText.parse("TAIL orders FROM -15m"), .tail(topic: "orders", partition: nil, from: .ago(900)))
        XCTAssertEqual(try KafkaText.parse("TAIL orders FROM 2026-12-05T10:00:00Z"), .tail(topic: "orders", partition: nil, from: .time(1_796_464_800_000)))
        XCTAssertThrowsError(try KafkaText.parse("TAIL orders FROM 42"))  // an offset needs its partition
        XCTAssertThrowsError(try KafkaText.parse("TAIL orders FROM yesterday"))
        XCTAssertThrowsError(try KafkaText.parse("TAIL orders 10"))
        XCTAssertThrowsError(try KafkaText.parse("TAIL"))
        XCTAssertEqual(KafkaText.verb(of: "TAIL orders"), "TAIL")
        XCTAssertEqual(KafkaText.subject(of: "TAIL orders"), "orders")
        XCTAssertTrue(KafkaText.onlyReads("TAIL orders FROM BEGINNING"))
        XCTAssertEqual(KafkaText.statements(in: "TAIL a\nPEEK b").count, 2)
        // Spelled as it parses back.
        for command in [
            KafkaText.Command.tail(topic: "orders", partition: nil, from: .latest), .tail(topic: "my topic", partition: 1, from: .offset(7)),
            .tail(topic: "o", partition: nil, from: .ago(7200)), .tail(topic: "o", partition: nil, from: .time(1_796_464_800_123)),
            .tail(topic: "o", partition: nil, from: .beginning),
        ] {
            XCTAssertEqual(try KafkaText.parse(KafkaText.statement(command)), command, KafkaText.statement(command))
        }
    }

    func testTimes() {
        XCTAssertEqual(KafkaTail.start("2026-12-05T10:00:00.250Z", timeZone: utc), .time(1_796_464_800_250))
        XCTAssertEqual(KafkaTail.start("2026-12-05T13:00:00+03:00", timeZone: utc), .time(1_796_464_800_000))
        XCTAssertEqual(KafkaTail.start("2026-12-05 10:00", timeZone: utc), .time(1_796_464_800_000))
        XCTAssertEqual(KafkaTail.start("2026-12-05", timeZone: TimeZone(secondsFromGMT: 3600)!), .time(1_796_425_200_000))
        XCTAssertNil(KafkaTail.start("2026-02-30"))
        XCTAssertNil(KafkaTail.start("-0m"))
        XCTAssertNil(KafkaTail.start("-400d"))
        XCTAssertEqual(KafkaTail.start("-2h"), .ago(7200))
        XCTAssertEqual(KafkaTail.start("earliest"), .beginning)
        XCTAssertEqual(KafkaTail.Start.ago(60).resolved(now: Date(timeIntervalSince1970: 1000)), .time(940_000))
        XCTAssertEqual(KafkaTail.Start.ago(900).said, "from 15 minutes ago")
        XCTAssertEqual(KafkaTail.Start.ago(86400).spelled, "-1d")
    }

    func testPositions() {
        let earliest: [Int32: Int64] = [0: 10, 1: 0, 2: 5]
        let latest: [Int32: Int64] = [0: 100, 1: 0, 2: 50]
        XCTAssertEqual(KafkaTail.positions(.latest, partitions: [0, 1, 2], earliest: earliest, latest: latest), [0: 100, 1: 0, 2: 50])
        XCTAssertEqual(KafkaTail.positions(.beginning, partitions: [0, 1, 2], earliest: earliest, latest: latest), [0: 10, 1: 0, 2: 5])
        XCTAssertEqual(KafkaTail.positions(.offset(3), partitions: [0], earliest: earliest, latest: latest), [0: 10])
        XCTAssertEqual(KafkaTail.positions(.offset(300), partitions: [0], earliest: earliest, latest: latest), [0: 100])
        // From a time: ListOffsets' answer; -1 (nothing that late) is the end.
        XCTAssertEqual(KafkaTail.positions(.time(5), partitions: [0, 2], earliest: earliest, latest: latest, atTime: [0: 40, 2: -1]), [0: 40, 2: 50])
        // A partition whose offsets weren't read is left out.
        XCTAssertEqual(KafkaTail.positions(.latest, partitions: [0, 9], earliest: earliest, latest: latest), [0: 100])

        let caught = KafkaTail.caughtUp([0: 0, 1: 990], latest: [0: 5000, 1: 1000], keep: 1000)
        XCTAssertEqual(caught.positions, [0: 4000, 1: 990])
        XCTAssertEqual(caught.skipped, 4000)
        XCTAssertEqual(KafkaTail.keep(partitions: 2), 2500)
        XCTAssertEqual(KafkaTail.keep(partitions: 50), Int64(LogFeed.keepEach))
        XCTAssertEqual(KafkaTail.outOfRange(3, earliest: 10, latest: 20), 10)
        XCTAssertEqual(KafkaTail.outOfRange(30, earliest: 10, latest: 20), 20)
    }

    func testLines() {
        XCTAssertEqual(KafkaTail.stamp(1_796_464_800_007), "2026-12-05T10:00:00.007Z")
        XCTAssertNil(KafkaTail.stamp(-1))
        let record = KafkaTail.Record(partition: 2, offset: 41, timestamp: 1_796_464_800_000, key: "order-1", value: "{\"a\":\n1} ERROR", headers: "trace=x")
        let one = KafkaTail.line(record, many: false)
        XCTAssertNil(one.source)
        XCTAssertEqual(one.message, "{\"a\":⏎1} ERROR")
        XCTAssertEqual(one.level, .error)
        XCTAssertEqual(one.fields.map { "\($0.0)=\($0.1)" }, ["offset=41", "key=order-1", "headers=trace=x"])
        XCTAssertEqual(KafkaTail.line(record, many: true).source, "p2")
        var tombstone = record
        tombstone.value = nil
        XCTAssertEqual(KafkaTail.line(tombstone, many: false).message, "null (a tombstone)")
        // A round's lines in time order across partitions.
        let lines = KafkaTail.lines(
            [
                .init(partition: 0, offset: 5, timestamp: 3000, key: nil, value: "c"), .init(partition: 1, offset: 9, timestamp: 1000, key: nil, value: "a"),
                .init(partition: 0, offset: 4, timestamp: 2000, key: nil, value: "b"),
            ], many: true)
        XCTAssertEqual(lines.map(\.message), ["a", "b", "c"])
        // The filter finds a key, as it finds a message.
        XCTAssertTrue(LogFilter(text: "order-1").matches(one))
        XCTAssertTrue(LogFilter(text: #"order-\d"#, regex: true).matches(one))
        XCTAssertFalse(LogFilter(text: "order-2").matches(one))
    }

    func testRetries() {
        XCTAssertTrue(KafkaTail.retries(after: "Connection reset by peer"))
        XCTAssertTrue(KafkaTail.retries(after: "partition 0: NOT_LEADER_OR_FOLLOWER"))
        XCTAssertFalse(KafkaTail.retries(after: "No topic “x” in this cluster."))
        XCTAssertFalse(KafkaTail.retries(after: "partition 1: TOPIC_AUTHORIZATION_FAILED — this user may not read or write the topic"))
    }

    /// A source that keeps its own place: a line older than one shown,
    /// after a resume, still goes in (a time-placed source's would be dropped).
    @MainActor func testFollowerKeepsWhatASelfPlacedSourceBrings() async throws {
        let source = Scripted()
        let feed = LogFeed()
        let follower = LogFollower(source: source, feed: feed, merging: true)
        source.batches = [[Self.line("2026-12-05T10:00:05.000Z", "new")]]
        follower.start(tail: 0)
        try await waitFor { feed.lines.count == 1 }
        follower.stop()
        source.batches = [[Self.line("2026-12-05T10:00:01.000Z", "older, another partition")]]
        follower.start(tail: 0)
        try await waitFor { feed.lines.count == 2 }
        XCTAssertEqual(feed.lines.map(\.message), ["older, another partition", "new"])
        follower.stop()
    }

    private static func line(_ stamp: String, _ text: String) -> LogLine { LogLine(timestamp: stamp, level: nil, message: text) }

    @MainActor private func waitFor(_ condition: () -> Bool) async throws {
        for _ in 0..<100 where !condition() { try await Task.sleep(for: .milliseconds(20)) }
        XCTAssertTrue(condition())
    }

    @MainActor private final class Scripted: LogSource {
        var batches: [[LogLine]] = []
        var resumesItself: Bool { true }
        func follow(tail: Int, after: String?) async -> AsyncThrowingStream<[LogLine], any Error>? {
            let batches = batches
            return AsyncThrowingStream { continuation in
                for batch in batches { continuation.yield(batch) }
            }
        }
        func followsAgain() async -> Bool { false }
    }

    // MARK: Against a broker

    private var servers: Bool { ProcessInfo.processInfo.environment["OVERTERM_DB_TESTS"] == "1" }

    private func connection() -> DatabaseConnection {
        var connection = DatabaseConnection(name: "Kafka", kind: .kafka)
        connection.host = "127.0.0.1"
        connection.port = 59092
        connection.sslMode = .disable
        return connection
    }

    /// A topic of two partitions followed from the beginning, from now on and
    /// from a time; stopped and followed again, nothing twice; one partition.
    @MainActor func testTailAgainstABroker() async throws {
        try XCTSkipUnless(servers, "OVERTERM_DB_TESTS=1 with Scripts/database-test-servers.sh kafka")
        let topic = "ot.tail.\(UUID().uuidString.prefix(8).lowercased())"
        let driver = KafkaDriver(connection(), password: nil)
        try await driver.connect()
        _ = try await driver.execute("CREATE TOPIC \(topic) PARTITIONS 2", limit: 10)
        // A topic just made may not have its leaders yet.
        for i in 0..<4 {
            for attempt in 0..<20 {
                do {
                    _ = try await driver.produce(topic, partition: Int32(i % 2), key: Array("k\(i)".utf8), value: Array("v\(i)".utf8))
                    break
                } catch  where attempt < 19 {
                    try await Task.sleep(for: .milliseconds(250))
                }
            }
        }
        let checked = try await driver.execute("TAIL \(topic)", limit: 10)
        XCTAssertTrue(checked.message?.contains("all 2 partitions") == true, checked.message ?? "")
        do {
            _ = try await driver.execute("TAIL \(topic) PARTITION 5", limit: 10)
            XCTFail("no partition 5")
        } catch {
            XCTAssertTrue(error.localizedDescription.contains("there is no 5"), error.localizedDescription)
        }

        let all = KafkaTopicTail(driver: driver, topic: topic, partition: nil, start: .beginning)
        let now = KafkaTopicTail(driver: driver, topic: topic, partition: nil, start: .latest)
        let one = KafkaTopicTail(driver: driver, topic: topic, partition: 1, start: .beginning)
        for tail in [all, now, one] { tail.show() }
        try await waitFor(10) { all.feed.lines.count == 4 && one.feed.lines.count == 2 && now.reading == .following }
        XCTAssertEqual(Set(all.feed.lines.map(\.message)), ["v0", "v1", "v2", "v3"])
        XCTAssertEqual(all.sources, ["p0", "p1"])
        XCTAssertEqual(Set(one.feed.lines.map(\.message)), ["v1", "v3"])
        XCTAssertTrue(now.feed.lines.isEmpty)
        // Nobody's position: no group was made.
        let groups = try await driver.groupList()
        XCTAssertFalse(groups.contains { $0.id.contains(topic) })

        _ = try await driver.produce(topic, partition: 0, key: nil, value: Array("live".utf8))
        try await waitFor(10) { now.feed.lines.map(\.message) == ["live"] && all.feed.lines.count == 5 }

        // Hidden while a record comes, shown again: it comes once.
        all.hide()
        _ = try await driver.produce(topic, partition: 1, key: nil, value: Array("while hidden".utf8))
        all.show()
        try await waitFor(10) { all.feed.lines.contains { $0.message == "while hidden" } }
        try await Task.sleep(for: .milliseconds(1500))
        XCTAssertEqual(all.feed.lines.count, 6, "\(all.feed.lines.map(\.message))")

        // From a time: only what came after it.
        let cut = Date()
        try await Task.sleep(for: .milliseconds(50))
        _ = try await driver.produce(topic, partition: 1, key: nil, value: Array("after".utf8))
        let since = KafkaTopicTail(driver: driver, topic: topic, partition: nil, start: .time(Int64(cut.timeIntervalSince1970 * 1000)))
        since.show()
        try await waitFor(10) { since.feed.lines.map(\.message) == ["after"] }

        for tail in [all, now, one, since] { tail.stop() }
        _ = try await driver.execute("DELETE TOPIC \(topic)", limit: 10)
        await driver.close()
    }

    @MainActor private func waitFor(_ seconds: Double, _ condition: () -> Bool) async throws {
        let deadline = Date().addingTimeInterval(seconds)
        while !condition(), Date() < deadline { try await Task.sleep(for: .milliseconds(50)) }
        XCTAssertTrue(condition())
    }
}
