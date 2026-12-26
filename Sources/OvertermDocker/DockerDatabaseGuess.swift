import Foundation

/// A database container, as a connection for the Database panel: its kind
/// from the image, its user, password and database from the variables the
/// image's own documentation asks for, its port as published on this Mac.
/// Pure.
///
/// A port that isn't published can't be reached from the Mac (Docker
/// Desktop's containers live in a VM): no guess then, but why not
/// (`Refusal`), and what to do about it. A remote engine's is reached at its
/// host — through ssh to it, for `ssh://`, as the engine is: the Database
/// client's own tunnel, which reaches a port bound to the host's loopback
/// too.
package enum DockerDatabaseGuess {
    package struct Guess: Equatable {
        package var connection: DatabaseConnection
        /// From the container's env — goes to the form, then the keychain.
        package var password: String?
        /// Said in the form: what the env keeps in a secret's file, left to type.
        package var note: String?

        package init(connection: DatabaseConnection, password: String? = nil, note: String? = nil) {
            self.connection = connection
            self.password = password
            self.note = note
        }
    }

    /// The kind an image is, and the port it serves on inside: the same
    /// table as its own client's (`DockerClient`), so a tool named after a
    /// database — PostgREST, an exporter, a keeper — is none.
    package static func kind(of image: String) -> (DatabaseKind, port: Int)? { kind(readings: DockerClient.readings(DockerClient.components(of: image))) }

    private static func kind(readings: [[String]]) -> (DatabaseKind, port: Int)? {
        for (index, words) in readings.enumerated() {
            if let client = DockerClient.kind(words: words) { return client.database }
            let words = Set(words)
            // Only a name's own last words for a common one (`tempo`), never its registry's path.
            if let found = panelOnly.first(where: { (index == 0 || !$0.byLastWords) && $0.matches(words) }) { return (found.kind, found.port) }
        }
        return nil
    }

    /// An image the panel speaks to that has no client of its own to run
    /// in the container (`DockerClient`).
    package struct PanelOnly: Sendable {
        package var kind: DatabaseKind
        package var port: Int
        /// Known by the image's last component alone.
        package var byLastWords = false
        package var matches: @Sendable (Set<String>) -> Bool

        static func named(_ kind: DatabaseKind, _ port: Int, _ names: Set<String>) -> PanelOnly {
            PanelOnly(kind: kind, port: port) { !$0.isDisjoint(with: names) }
        }

        /// One whose name is a project's as well: what ships beside it —
        /// `loki-canary`, `tempo-query`, `prometheus-adapter` — is none.
        static func only(_ kind: DatabaseKind, _ port: Int, _ name: String) -> PanelOnly {
            PanelOnly(kind: kind, port: port, byLastWords: true) { $0.contains(name) && $0.isDisjoint(with: beside) }
        }
    }

    private static let beside: Set<String> = [
        "canary", "driver", "query", "vulture", "cli", "mc", "reloader", "adapter", "gateway", "pushgateway", "webhook", "config", "build", "helper", "init",
        "setup", "job", "sdk", "rules", "console", "alertmanager", "dashboards",
    ]

    /// Elasticsearch and OpenSearch — Elastic's and the library's
    /// `elasticsearch`, `opensearchproject/opensearch`, Bitnami's; never
    /// Dashboards or Kibana —, Oracle, Kafka and what runs beside it,
    /// InfluxDB, DynamoDB Local, RabbitMQ — its management API, in an image
    /// that has it (`rabbitmq:3-management`, Bitnami's) —, Prometheus, Loki,
    /// Tempo, MinIO, and the servers that speak Redis' protocol.
    package static let panelOnly: [PanelOnly] = [
        PanelOnly(kind: .opensearch, port: 9200) { $0.contains("opensearch") && $0.isDisjoint(with: searchTools) },
        PanelOnly(kind: .elasticsearch, port: 9200) { $0.contains("elasticsearch") && $0.isDisjoint(with: searchTools) },
        PanelOnly(kind: .oracle, port: 1521) { isOracle($0) },
        PanelOnly(kind: .kafka, port: 9092) { isKafka($0) },
        PanelOnly(kind: .kafkaConnect, port: 8083) { isKafkaConnect($0) },
        PanelOnly(kind: .ksqldb, port: 8088) { isKsqlDB($0) },
        .named(.influxdb, 8086, ["influxdb", "influxdb3"]),
        .named(.dynamodb, 8000, ["dynamodb"]),
        .named(.rabbitmq, 15672, ["rabbitmq"]),
        .only(.prometheus, 9090, "prometheus"),
        .only(.loki, 3100, "loki"),
        .only(.tempo, 3200, "tempo"),
        .only(.s3, 9000, "minio"),
        .only(.redis, 6379, "keydb"),
        .only(.redis, 6379, "dragonfly"),
    ]

    private static let searchTools: Set<String> = ["dashboards", "kibana", "logstash", "beat"]

    /// What a container's database is called: a kind's title, MinIO by its own name.
    package static func title(_ kind: DatabaseKind) -> String { kind == .s3 ? StorageProvider.minio.title : kind.title }

    /// Every database a container is known as, once each, by name.
    package static var spoken: [String] {
        var titles: [String] = []
        for kind in DockerClient.Kind.allCases.compactMap({ $0.database?.0 }) + panelOnly.map(\.kind) where !titles.contains(title(kind)) {
            titles.append(title(kind))
        }
        return titles
    }

    /// A Kafka broker's images: Apache's (`apache/kafka`, `-native`),
    /// Bitnami's, Confluent's (`cp-kafka`) and Redpanda's —
    /// never Connect, a schema registry, a REST proxy, ksqlDB, ZooKeeper or
    /// a UI beside them.
    package static func isKafka(_ words: Set<String>) -> Bool {
        let beside: Set<String> = [
            "connect", "schema", "registry", "rest", "ksqldb", "ksql", "zookeeper", "mirrormaker", "console", "kafdrop", "akhq", "cruise",
            "control", "center", "lenses", "streams",
        ]
        guard words.isDisjoint(with: beside) else { return false }
        // Words are split at - _ and .: `cp-kafka` is cp and kafka.
        return words.contains("kafka") || words.contains("redpanda")
    }

    /// Kafka Connect's images — Confluent's (`cp-kafka-connect`,
    /// `-base`), Debezium's (`debezium/connect`), Bitnami's — its REST API
    /// on 8083; never MirrorMaker or a UI beside it.
    package static func isKafkaConnect(_ words: Set<String>) -> Bool {
        guard words.contains("connect"), words.isDisjoint(with: ["mirrormaker", "ui", "console", "cli"]) else { return false }
        return !words.isDisjoint(with: ["kafka", "debezium", "cp"])
    }

    /// ksqlDB's server images — `confluentinc/ksqldb-server`,
    /// `cp-ksqldb-server` — its REST API on 8088; never its CLI.
    package static func isKsqlDB(_ words: Set<String>) -> Bool {
        !words.isDisjoint(with: ["ksqldb", "ksql"]) && words.isDisjoint(with: ["cli", "ui"])
    }

    /// Oracle Database's images: gvenzl's (`oracle-free`, `oracle-xe`),
    /// Oracle's own registry's (`database/free`, `database/express`,
    /// `database/enterprise` — the registry is dropped from the words) and
    /// the GitHub build's (`oracle/database`). "oracle" alone is no
    /// database: Oracle Linux, GraalVM.
    package static func isOracle(_ words: Set<String>) -> Bool {
        let editions: Set<String> = ["free", "xe", "express", "enterprise", "ee", "se", "se2"]
        if words.contains("oracle") { return !words.isDisjoint(with: editions.union(["database"])) }
        return words.contains("database") && !words.isDisjoint(with: ["free", "express", "enterprise"])
    }

    /// A container's, by the same rule as its client's: a compose
    /// project's name in its image says nothing, and an image listed by
    /// its ID is known by `reference` (inspect's `Config.Image`). One
    /// Compose built from a database's image is known by its service's
    /// name, its port, and its env once `detail` is read.
    package static func kind(of container: ContainerSummary, reference: String? = nil, detail: ContainerDetail? = nil) -> (DatabaseKind, port: Int)? {
        guard let components = DockerClient.imageComponents(of: container, reference: reference) else { return nil }
        return kind(readings: DockerClient.readings(components)) ?? DockerClient.kind(of: container, reference: reference, detail: detail)?.database
    }

    /// What its connection is called: its compose project and service, else its name.
    package static func connectionName(_ container: ContainerSummary) -> String {
        [container.composeProject, container.composeService].compactMap { $0 }.joined(separator: " ").nonEmpty ?? container.name
    }

    /// Where a connection made of it came from: its compose service and
    /// project's folder, else its name. None for a one-off or a pod's
    /// container, which nothing finds again.
    package static func origin(of container: ContainerSummary, endpoint: DockerEndpoint? = nil) -> DatabaseOrigin? {
        guard !container.isOneOff, container.labels["io.kubernetes.pod.name"] == nil else { return nil }
        let engine = endpoint?.remoteHost
        guard let project = container.composeProject, let service = container.composeService else {
            return DatabaseOrigin(.container(name: container.name), engine: engine)
        }
        return DatabaseOrigin(.compose(project: project, service: service, folder: composeFolder(of: container)), engine: engine)
    }

    /// Its compose project's working folder — its first file's, when its labels name no other.
    package static func composeFolder(of container: ContainerSummary) -> String {
        let file = container.labels["com.docker.compose.project.config_files"]?.split(separator: ",").first.map(String.init)
        let folder = container.composeWorkingDir ?? file.map { ($0 as NSString).deletingLastPathComponent }
        return folder.map(DatabaseCheckouts.key) ?? ""
    }

    package static func guess(
        _ container: ContainerSummary, env: [(key: String, value: String)], endpoint: DockerEndpoint? = nil, reference: String? = nil
    ) -> Guess? {
        try? find(container, env: env, endpoint: endpoint, reference: reference).get()
    }

    /// The connection, or why there is none. `detail`: its inspect, which
    /// says how the server was started and what network it is on.
    package static func find(
        _ container: ContainerSummary, env: [(key: String, value: String)], endpoint: DockerEndpoint? = nil, reference: String? = nil,
        detail: ContainerDetail? = nil
    ) -> Result<Guess, Refusal> {
        let client = DockerClient.kind(of: container, reference: reference, detail: detail)
        guard let (kind, usual) = kind(of: container, reference: reference, detail: detail) else { return .failure(.notADatabase(client)) }
        guard container.state == .running else { return .failure(.notRunning(container.state)) }
        let names = client.map(DatabaseImageEnv.of) ?? DatabaseImageEnv.of(kind)
        var env = DatabaseEnvReader(env)
        let command = (detail?.Config.Entrypoint ?? []) + (detail?.Config.Cmd ?? [])
        let inside = DatabasePort.started(kind, command) ?? env.read(names.port, "port").flatMap(Int.init) ?? usual
        let ports = PublishedPort.of(container.Ports ?? []).filter { $0.proto == "tcp" }
        guard let published = ports.first(where: { $0.containerPort == inside }) else {
            let mode = detail?.HostConfig?.NetworkMode ?? ""
            if mode == "host" || mode == "none" || mode.hasPrefix("container:") { return .failure(.network(mode, kind, port: inside)) }
            return .failure(.notPublished(kind, port: inside, instead: Array(Set(ports.map(\.containerPort))).sorted()))
        }
        var connection = DatabaseConnection(name: connectionName(container), kind: kind)
        connection.origin = origin(of: container, endpoint: endpoint)
        // Its addressing and region first: the provider's own endpoint gives way to the port below.
        if kind == .s3 { connection.apply(.minio) }
        connection.host = published.hostIP ?? "127.0.0.1"
        connection.port = published.hostPort
        let loopback = published.hostIP.map { ["127.0.0.1", "::1"].contains($0) } == true
        switch endpoint?.address {
        case .ssh(let target) where kind.usesServer:
            connection.sshEnabled = true
            connection.sshHost = target.host
            connection.sshUser = target.user ?? ""
            connection.sshPort = target.port ?? 22
        case .ssh(let target):
            // Storage has no tunnel: only a port open to the network.
            if loopback { return .failure(.hostLoopback(kind, port: published.hostPort, host: target.host)) }
            connection.host = published.hostIP ?? target.host
        case .tcp:
            if let host = endpoint?.remoteHost {
                // Bound to that host's own loopback: only the host reaches it,
                // and 127.0.0.1 here is this Mac.
                if loopback { return .failure(.hostLoopback(kind, port: published.hostPort, host: host)) }
                connection.host = published.hostIP ?? host
            }
        default: break
        }
        var password: String?
        switch kind {
        case .postgres:
            // Its database is named after POSTGRES_USER unless the env
            // says; Bitnami's is `postgres` whoever the user.
            let user = env.read(names.user, "user"), userGiven = env.isGiven(names.user)
            password = env.read(names.password, "password")
            let database = env.read(names.database, "database")
            connection.user = user ?? (userGiven ? "" : "postgres")
            connection.database = database ?? (env.isGiven(names.database) ? "" : env["POSTGRES_USER"] ?? (env.isGiven(["POSTGRES_USER"]) ? "" : "postgres"))
            // A local container speaks no TLS.
            connection.sslMode = .disable
        case .mysql, .mariadb:
            // The image makes the app's user only given its password too.
            if env.isGiven(names.user), env.isGiven(names.password) {
                connection.user = env.read(names.user, "user") ?? ""
                password = env.read(names.password, "password")
            } else {
                connection.user = "root"
                password = env.read(names.rootPassword, "password")
            }
            connection.database = env.read(names.database, "database") ?? ""
            connection.sslMode = .disable
        case .clickhouse:
            connection.user = env.read(names.user, "user") ?? (env.isGiven(names.user) ? "" : "default")
            password = env.read(names.password, "password")
            connection.database = env.read(names.database, "database") ?? "default"
        case .redis:
            // The official image has no password of its own; Bitnami's say
            // theirs here. One given as `--requirepass` is asked for.
            password = env.read(names.password, "password")
            connection.sslMode = .disable
        case .elasticsearch:
            // 8's image turns security on — the `elastic` user, TLS with a
            // certificate of its own — unless the env turns it off.
            let security = env["xpack.security.enabled"]?.lowercased() != "false"
            let tls =
                security && env["xpack.security.http.ssl.enabled"]?.lowercased() != "false"
                && Self.majorTag(reference ?? container.Image) >= 8
            if security {
                connection.user = "elastic"
                password = env.read(names.password, "password")
            }
            connection.sslMode = tls ? .require : .disable
        case .opensearch:
            // The security plugin: `admin`, its demo certificate — unless disabled.
            let disabled =
                env["DISABLE_SECURITY_PLUGIN"]?.lowercased() == "true" || env["plugins.security.disabled"]?.lowercased() == "true"
            if !disabled {
                connection.user = "admin"
                password = env.read(names.password, "password")
            }
            connection.sslMode = disabled ? .disable : .require
        case .neo4j:
            // NEO4J_AUTH is `user/password`, or `none`.
            let auth = env.read(names.auth, "user and password")
            if let auth, auth != "none", let slash = auth.firstIndex(of: "/") {
                connection.user = String(auth[..<slash])
                password = String(auth[auth.index(after: slash)...])
            } else {
                connection.user = auth == "none" ? "" : "neo4j"
            }
            connection.sslMode = .disable
        case .influxdb:
            connection.sslMode = .disable
            if let org = env["DOCKER_INFLUXDB_INIT_ORG"] {
                // 2.x's setup: its org, bucket and — when given — the admin token.
                connection.location = InfluxVersion.v2.rawValue
                connection.project = org
                connection.database = env["DOCKER_INFLUXDB_INIT_BUCKET"] ?? ""
                password = env.read(["DOCKER_INFLUXDB_INIT_ADMIN_TOKEN"], "admin token")
            } else if let database = env["INFLUXDB_DB"] {
                // 1.x's: its database, the admin or the user it made.
                connection.location = InfluxVersion.v1.rawValue
                connection.database = database
                if let user = env["INFLUXDB_ADMIN_USER"] {
                    connection.user = user
                    password = env.read(["INFLUXDB_ADMIN_PASSWORD"], "password")
                } else if let user = env["INFLUXDB_USER"] {
                    connection.user = user
                    password = env.read(["INFLUXDB_USER_PASSWORD"], "password")
                }
            }
        case .rabbitmq:
            // The official image's variables, else Bitnami's; without them
            // `guest`, which the image lets in from outside.
            connection.sslMode = .disable
            if env.isGiven(names.user) {
                connection.user = env.read(names.user, "user") ?? ""
                password = env.read(names.password, "password")
            } else {
                connection.user = "guest"
                password = "guest"
            }
            connection.database = env.read(names.database, "virtual host") ?? "/"
        case .oracle:
            // gvenzl's: the app's user in the default pluggable database
            // (and ORACLE_DATABASE's), else SYSTEM with ORACLE_PASSWORD;
            // Oracle's own images: SYSTEM with ORACLE_PWD.
            let words = Set(DockerClient.imageWords(of: container, reference: reference) ?? [])
            if env.isGiven(names.user), env.isGiven(names.password) {
                connection.user = env.read(names.user, "user") ?? ""
                password = env.read(names.password, "password")
            } else {
                connection.user = "system"
                password = env.read(names.rootPassword, "password")
            }
            let xe = !words.isDisjoint(with: ["xe", "express"])
            let edition = words.contains("free") ? "FREEPDB1" : xe ? (words.contains("11g") ? "XE" : "XEPDB1") : "ORCLPDB1"
            // ORACLE_DATABASE may list several: the first.
            let named = env.read(names.database, "database").map { String($0.split(separator: ",").first ?? Substring($0)) }
            connection.database = named ?? edition
            connection.sslMode = .disable
        case .dynamodb:
            // DynamoDB Local: any credentials, its tables a region's.
            connection.sslMode = .disable
            connection.location = env["AWS_REGION"] ?? env["AWS_DEFAULT_REGION"] ?? "us-east-1"
        case .mongodb:
            // The official image's root user lives in admin; Bitnami's app
            // user in its own database, its root in admin.
            connection.database = env.read(names.database, "database") ?? ""
            if env.isGiven(names.user), env.isGiven(names.password), !connection.database.isEmpty {
                connection.user = env.read(names.user, "user") ?? ""
                password = env.read(names.password, "password")
                connection.authSource = connection.database
            } else if env.isGiven(names.rootUser) || env.isGiven(names.rootPassword) {
                connection.user = env.read(names.rootUser, "user") ?? (env.isGiven(names.rootUser) ? "" : "root")
                password = env.read(names.rootPassword, "password")
                connection.authSource = "admin"
            }
            connection.sslMode = .disable
        case .kafkaConnect, .ksqldb:
            // A local worker's or server's REST API: plain, no user unless
            // a proxy in front asks for one.
            connection.sslMode = .disable
        case .kafka:
            // A local broker's plaintext listener; one that signs in names
            // its users in a JAAS file, not the env: left to the form.
            connection.sslMode = .disable
        case .prometheus, .loki, .tempo:
            // Plain, and no user of their own: a proxy in front has one.
            connection.sslMode = .disable
        case .s3:
            // MinIO's: its root user is an access key, minioadmin's unless
            // the env says; Bitnami's image has another default.
            let bitnami = DockerClient.imageWords(of: container, reference: reference)?.contains("bitnami") == true
            connection.user = env.read(names.user, "access key") ?? (bitnami || env.isGiven(names.user) ? "" : "minioadmin")
            password = env.read(names.password, "secret key") ?? (bitnami || env.isGiven(names.password) ? nil : "minioadmin")
        default:
            return .failure(.notADatabase(client))
        }
        return .success(Guess(connection: connection, password: password, note: env.note))
    }
}

extension DockerDatabaseGuess {
    /// An image's tag's major version (`elasticsearch:7.17.10` → 7); a
    /// tag that isn't a version (`latest`) the newest, so Int.max.
    package static func majorTag(_ image: String) -> Int {
        let name = image.split(separator: "@").first.map(String.init) ?? image
        guard let last = name.split(separator: "/").last, let colon = last.lastIndex(of: ":") else { return .max }
        let tag = last[last.index(after: colon)...]
        return Int(tag.prefix { $0.isNumber }) ?? .max
    }
}

extension String {
    fileprivate var nonEmpty: String? { isEmpty ? nil : self }
}
