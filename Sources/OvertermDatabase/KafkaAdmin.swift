import Foundation

/// The admin APIs topic management speaks: CreateTopics, DeleteTopics,
/// DescribeConfigs, IncrementalAlterConfigs — each in its classic and
/// flexible versions, as `KafkaWire`'s readers are. Pure.
/// docs/architecture.md, Kafka.
extension KafkaWire {
    /// What a topic's create, delete or config change answered: nil when
    /// it was done, else the broker's reason in words.
    package static func refusal(_ code: Int16, said: String?) -> String? {
        guard code != 0 else { return nil }
        let words = error(code)
        guard let said, !said.isEmpty, said != words else { return words }
        return "\(words) — \(said)"
    }

    // MARK: CreateTopics

    package struct NewTopic: Equatable, Sendable {
        package var name: String
        /// -1: the broker's `num.partitions`, `default.replication.factor` (CreateTopics 4+).
        package var partitions: Int32 = -1
        package var replication: Int16 = -1
        package var configs: [(String, String)] = []

        package init(name: String, partitions: Int32 = -1, replication: Int16 = -1, configs: [(String, String)] = []) {
            self.name = name
            self.partitions = partitions
            self.replication = replication
            self.configs = configs
        }

        package static func == (a: NewTopic, b: NewTopic) -> Bool {
            a.name == b.name && a.partitions == b.partitions && a.replication == b.replication && a.configs.map { "\($0)=\($1)" } == b.configs.map { "\($0)=\($1)" }
        }
    }

    package static func createTopicsRequest(version: Int16, _ topic: NewTopic, validateOnly: Bool = false) -> [UInt8] {
        var w = Writer(flexible: API.createTopics.isFlexible(version))
        w.array([topic]) { w, topic in
            w.string(topic.name)
            // Before 4 the broker's defaults can't be asked for by -1: 1 and 1 then.
            w.int32(version < 4 && topic.partitions < 0 ? 1 : topic.partitions)
            w.int16(version < 4 && topic.replication < 0 ? 1 : topic.replication)
            w.array([Int]()) { _, _ in }  // no assignment of our own: the broker places the replicas
            w.array(topic.configs) { w, config in
                w.string(config.0)
                w.string(config.1)
                w.tags()
            }
            w.tags()
        }
        w.int32(30_000)
        w.bool(validateOnly)
        w.tags()
        return w.bytes
    }

    /// The topic made — its partitions and replication as the broker set
    /// them, when it says (5+) — or why not.
    package static func createTopics(_ body: [UInt8], version: Int16) throws -> (partitions: Int32?, replication: Int16?) {
        var r = Reader(body, flexible: API.createTopics.isFlexible(version))
        _ = try r.int32()
        let results = try r.array { r -> (Int16, String?, Int32?, Int16?) in
            _ = try r.string()
            if version >= 7 { _ = try r.uuid() }
            let code = try r.int16()
            let said = try r.string()
            var partitions: Int32?
            var replication: Int16?
            if version >= 5 {
                partitions = try r.int32()
                replication = try r.int16()
                _ = try r.array { r in
                    _ = try r.string()
                    _ = try r.string()
                    _ = try r.bool()
                    _ = try r.int8()
                    _ = try r.bool()
                    try r.skipTags()
                }
            }
            try r.skipTags()
            return (code, said, partitions, replication)
        }
        try r.skipTags()
        guard let (code, said, partitions, replication) = results.first else { throw Failure("The broker's answer named no topic.") }
        if let why = refusal(code, said: said) { throw Failure("The topic wasn't created: \(why).") }
        return (partitions.flatMap { $0 >= 0 ? $0 : nil }, replication.flatMap { $0 >= 0 ? $0 : nil })
    }

    // MARK: DeleteTopics

    package static func deleteTopicsRequest(version: Int16, name: String) -> [UInt8] {
        var w = Writer(flexible: API.deleteTopics.isFlexible(version))
        if version >= 6 {
            w.array([name]) { w, name in
                w.string(name)
                w.uuid(nil)  // by name
                w.tags()
            }
        } else {
            w.array([name]) { w, name in w.string(name) }
        }
        w.int32(30_000)
        w.tags()
        return w.bytes
    }

    package static func deleteTopics(_ body: [UInt8], version: Int16) throws {
        var r = Reader(body, flexible: API.deleteTopics.isFlexible(version))
        _ = try r.int32()
        let results = try r.array { r -> (Int16, String?) in
            _ = try r.string()
            if version >= 6 { _ = try r.uuid() }
            let code = try r.int16()
            let said = version >= 5 ? try r.string() : nil
            try r.skipTags()
            return (code, said)
        }
        try r.skipTags()
        guard let (code, said) = results.first else { throw Failure("The broker's answer named no topic.") }
        if let why = refusal(code, said: said) { throw Failure("The topic wasn't deleted: \(why).") }
    }

    // MARK: Configs

    /// A config's resource type: a topic's.
    package static let topicResource: Int8 = 2

    package struct Config: Equatable, Sendable {
        package var name: String
        /// nil: none set, or sensitive (never sent).
        package var value: String?
        package var readOnly: Bool
        package var sensitive: Bool
        /// Where its value comes from (DescribeConfigs' ConfigSource).
        package var source: Int8

        /// The source in words.
        package var origin: String {
            switch source {
            case 1: "set on the topic"
            case 2: "the broker's (dynamic)"
            case 3: "the cluster's default (dynamic)"
            case 4: "the broker's file"
            case 5: "Kafka's default"
            case 6: "the broker's logger"
            case 7: "the client metrics'"
            case 8: "the group's"
            default: "unknown"
            }
        }

        /// Set on the topic itself, not inherited.
        package var isOwn: Bool { source == 1 }
    }

    package static func describeConfigsRequest(version: Int16, topic: String) -> [UInt8] {
        var w = Writer(flexible: API.describeConfigs.isFlexible(version))
        w.array([topic]) { w, topic in
            w.int8(topicResource)
            w.string(topic)
            w.array([String]?.none) { _, _ in }  // every key
            w.tags()
        }
        w.bool(false)  // no synonyms
        if version >= 3 { w.bool(false) }  // nor documentation
        w.tags()
        return w.bytes
    }

    package static func describeConfigs(_ body: [UInt8], version: Int16) throws -> [Config] {
        var r = Reader(body, flexible: API.describeConfigs.isFlexible(version))
        _ = try r.int32()
        let results = try r.array { r -> (Int16, String?, [Config]) in
            let code = try r.int16()
            let said = try r.string()
            _ = try r.int8()
            _ = try r.string()
            let configs = try r.array { r -> Config in
                let name = try r.string() ?? ""
                let value = try r.string()
                let readOnly = try r.bool()
                let source = version >= 1 ? try r.int8() : -1
                let sensitive = try r.bool()
                if version >= 1 {
                    _ = try r.array { r in
                        _ = try r.string()
                        _ = try r.string()
                        _ = try r.int8()
                        try r.skipTags()
                    }
                }
                if version >= 3 {
                    _ = try r.int8()
                    _ = try r.string()
                }
                try r.skipTags()
                return Config(name: name, value: sensitive ? nil : value, readOnly: readOnly, sensitive: sensitive, source: source)
            }
            try r.skipTags()
            return (code, said, configs)
        }
        try r.skipTags()
        guard let (code, said, configs) = results.first else { throw Failure("The broker's answer named no topic.") }
        if let why = refusal(code, said: said) { throw Failure("The topic's configs couldn't be read: \(why).") }
        return configs.sorted { $0.name < $1.name }
    }

    /// One change of a topic's config: set to a value, or reset to what it inherits.
    package enum ConfigChange: Equatable, Sendable {
        case set(String, String)
        case reset(String)

        package var name: String {
            switch self {
            case .set(let name, _), .reset(let name): name
            }
        }
    }

    package static func incrementalAlterConfigsRequest(version: Int16, topic: String, _ changes: [ConfigChange], validateOnly: Bool = false) -> [UInt8] {
        var w = Writer(flexible: API.incrementalAlterConfigs.isFlexible(version))
        w.array([topic]) { w, topic in
            w.int8(topicResource)
            w.string(topic)
            w.array(changes) { w, change in
                switch change {
                case .set(let name, let value):
                    w.string(name)
                    w.int8(0)  // SET
                    w.string(value)
                case .reset(let name):
                    w.string(name)
                    w.int8(1)  // DELETE: back to what it inherits
                    w.string(nil)
                }
                w.tags()
            }
            w.tags()
        }
        w.bool(validateOnly)
        w.tags()
        return w.bytes
    }

    package static func incrementalAlterConfigs(_ body: [UInt8], version: Int16) throws {
        var r = Reader(body, flexible: API.incrementalAlterConfigs.isFlexible(version))
        _ = try r.int32()
        let results = try r.array { r -> (Int16, String?) in
            let code = try r.int16()
            let said = try r.string()
            _ = try r.int8()
            _ = try r.string()
            try r.skipTags()
            return (code, said)
        }
        try r.skipTags()
        guard let (code, said) = results.first else { throw Failure("The broker's answer named no topic.") }
        if let why = refusal(code, said: said) { throw Failure("The topic's configs weren't changed: \(why).") }
    }
}
