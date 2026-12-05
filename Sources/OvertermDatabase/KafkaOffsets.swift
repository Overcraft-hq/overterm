import Foundation

/// A consumer group's offsets moved: OffsetCommit as an admin's — no
/// member, generation -1 — which a coordinator takes only while the group
/// is empty, and the plan of what moves where, worked out first and shown
/// before anything is sent. Pure. docs/architecture.md, Kafka.
extension KafkaWire {
    // MARK: OffsetCommit

    package static func offsetCommitRequest(version: Int16, group: String, _ offsets: [String: [Int32: Int64]]) -> [UInt8] {
        var w = Writer(flexible: API.offsetCommit.isFlexible(version))
        w.string(group)
        w.int32(-1)  // no generation: an admin's commit, which only an empty group takes
        w.string("")
        if version >= 7 { w.string(nil) }
        if version <= 4 { w.int64(-1) }  // the broker's retention
        w.array(offsets.keys.sorted()) { w, topic in
            w.string(topic)
            w.array((offsets[topic] ?? [:]).sorted { $0.key < $1.key }) { w, entry in
                w.int32(entry.key)
                w.int64(entry.value)
                if version >= 6 { w.int32(-1) }
                w.string("")
                w.tags()
            }
            w.tags()
        }
        w.tags()
        return w.bytes
    }

    /// Each partition that wasn't committed, and why; empty when all were.
    package static func offsetCommit(_ body: [UInt8], version: Int16) throws -> [(topic: String, partition: Int32, error: Int16)] {
        var r = Reader(body, flexible: API.offsetCommit.isFlexible(version))
        if version >= 3 { _ = try r.int32() }
        var refused: [(topic: String, partition: Int32, error: Int16)] = []
        _ = try r.array { r in
            let topic = try r.string() ?? ""
            _ = try r.array { r in
                let index = try r.int32()
                let code = try r.int16()
                try r.skipTags()
                if code != 0 { refused.append((topic, index, code)) }
            }
            try r.skipTags()
        }
        try r.skipTags()
        return refused
    }

    // MARK: The plan

    /// Where a reset moves a group's offsets to.
    package enum ResetTarget: Equatable, Sendable {
        case earliest
        case latest
        /// The first message at or after this time (ms since 1970); the end when none is.
        case timestamp(Int64)
        /// This offset, kept within what the partition holds.
        case offset(Int64)
    }

    /// One partition's move: where the group is (nil, never committed) and where it goes.
    package struct OffsetMove: Equatable, Sendable {
        package var topic: String
        package var partition: Int32
        package var current: Int64?
        package var new: Int64

        package init(topic: String, partition: Int32, current: Int64?, new: Int64) {
            self.topic = topic
            self.partition = partition
            self.current = current
            self.new = new
        }
    }

    /// Each partition's new offset. `partitions`, the ones moved; `earliest`
    /// and `latest`, what each holds; `found`, a timestamp's answers (-1:
    /// nothing at or after it — the end). A partition whose bounds weren't
    /// read is left out, never guessed.
    package static func resetPlan(
        partitions: [String: [Int32]], current: [String: [Int32: Int64]], earliest: [String: [Int32: Int64]], latest: [String: [Int32: Int64]],
        found: [String: [Int32: Int64]] = [:], to target: ResetTarget
    ) -> [OffsetMove] {
        var moves: [OffsetMove] = []
        for (topic, list) in partitions.sorted(by: { $0.key < $1.key }) {
            for partition in list.sorted() {
                guard let first = earliest[topic]?[partition], let end = latest[topic]?[partition] else { continue }
                let new: Int64
                switch target {
                case .earliest: new = first
                case .latest: new = end
                case .timestamp:
                    guard let at = found[topic]?[partition] else { continue }
                    new = at < 0 ? end : min(max(at, first), end)
                case .offset(let offset): new = min(max(offset, first), end)
                }
                moves.append(OffsetMove(topic: topic, partition: partition, current: current[topic]?[partition], new: new))
            }
        }
        return moves
    }

    /// Why a group's offsets can't be moved now; nil when it is empty. The
    /// coordinator refuses an admin's commit to a group with members too —
    /// this says so in words before anything is sent.
    package static func resetRefusal(group: String, state: String?, members: Int) -> String? {
        guard let state, !state.isEmpty else {
            return "“\(group)”'s state can't be read here, so its offsets aren't reset — they are only while it is empty."
        }
        if state.caseInsensitiveCompare("Empty") == .orderedSame && members == 0 { return nil }
        let who = members == 0 ? "" : members == 1 ? ", 1 member" : ", \(members) members"
        return "“\(group)” is \(state)\(who) — its offsets are reset only while it is empty. Stop its consumers, then reset."
    }
}
