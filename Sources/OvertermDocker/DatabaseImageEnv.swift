import Foundation

/// The variables a database's image reads its user, password, database and
/// port from — one table, a row a kind, for everyone who asks: the
/// connection guessed from a container (`DockerDatabaseGuess`, by value),
/// its own client run inside it (`DockerClient`, by name, expanded there)
/// and a pod's (`KubeDatabase`, from the spec). In each list the first
/// name given wins: the official image's, then Bitnami's and Red Hat's.
/// Each may come as `<name>_FILE`, a secret's file. Pure.
package struct DatabaseImageEnv: Equatable, Sendable {
    package var user: [String] = []
    package var password: [String] = []
    package var database: [String] = []
    /// The administrator's, where the image makes an app's user beside it.
    package var rootUser: [String] = []
    package var rootPassword: [String] = []
    /// The port it listens on inside, when the image can be told another.
    package var port: [String] = []
    /// `user/password` in one, or `none`: Neo4j's.
    package var auth: [String] = []
    /// What the image itself sets, whoever runs it: a container that has
    /// one was built from it.
    package var marks: Set<String> = []

    /// Every name it is told something by.
    package var all: [String] { user + password + database + rootUser + rootPassword + port + auth }

    package static func of(_ kind: DockerClient.Kind) -> DatabaseImageEnv {
        switch kind {
        case .postgres:
            DatabaseImageEnv(
                user: ["POSTGRES_USER", "POSTGRESQL_USERNAME", "POSTGRESQL_USER"], password: ["POSTGRES_PASSWORD", "POSTGRESQL_PASSWORD"],
                database: ["POSTGRES_DB", "POSTGRESQL_DATABASE", "POSTGRES_DATABASE"], port: ["PGPORT", "POSTGRESQL_PORT_NUMBER"], marks: ["PGDATA", "PG_MAJOR"])
        case .mysql:
            DatabaseImageEnv(
                user: ["MYSQL_USER"], password: ["MYSQL_PASSWORD"], database: ["MYSQL_DATABASE"], rootPassword: ["MYSQL_ROOT_PASSWORD"],
                port: ["MYSQL_TCP_PORT", "MYSQL_PORT_NUMBER"], marks: ["MYSQL_MAJOR", "MYSQL_SHELL_VERSION"])
        case .mariadb:
            // Its images take MySQL's names too.
            DatabaseImageEnv(
                user: ["MARIADB_USER", "MYSQL_USER"], password: ["MARIADB_PASSWORD", "MYSQL_PASSWORD"], database: ["MARIADB_DATABASE", "MYSQL_DATABASE"],
                rootPassword: ["MARIADB_ROOT_PASSWORD", "MYSQL_ROOT_PASSWORD"], port: ["MARIADB_PORT_NUMBER", "MYSQL_TCP_PORT"], marks: ["MARIADB_VERSION"])
        case .redis:
            // The official image has no password of its own; these are Bitnami's.
            DatabaseImageEnv(password: ["REDIS_PASSWORD"], port: ["REDIS_PORT_NUMBER"], marks: ["REDIS_VERSION", "REDIS_DOWNLOAD_URL"])
        case .valkey:
            DatabaseImageEnv(
                password: ["VALKEY_PASSWORD", "REDIS_PASSWORD"], port: ["VALKEY_PORT_NUMBER"], marks: ["VALKEY_VERSION", "VALKEY_DOWNLOAD_URL"])
        case .mongo:
            // The official image makes a root user, in admin; Bitnami's an
            // app's too, in its own database.
            DatabaseImageEnv(
                user: ["MONGODB_USERNAME"], password: ["MONGODB_PASSWORD"], database: ["MONGO_INITDB_DATABASE", "MONGODB_DATABASE"],
                rootUser: ["MONGO_INITDB_ROOT_USERNAME", "MONGODB_ROOT_USER"], rootPassword: ["MONGO_INITDB_ROOT_PASSWORD", "MONGODB_ROOT_PASSWORD"],
                port: ["MONGODB_PORT_NUMBER"], marks: ["MONGO_MAJOR", "MONGO_VERSION"])
        case .clickhouse:
            DatabaseImageEnv(
                user: ["CLICKHOUSE_USER", "CLICKHOUSE_ADMIN_USER"], password: ["CLICKHOUSE_PASSWORD", "CLICKHOUSE_ADMIN_PASSWORD"],
                database: ["CLICKHOUSE_DB"], port: ["CLICKHOUSE_HTTP_PORT"])
        case .cassandra: DatabaseImageEnv(user: ["CASSANDRA_USER"])
        case .neo4j: DatabaseImageEnv(auth: ["NEO4J_AUTH"], marks: ["NEO4J_EDITION"])
        case .mssql: DatabaseImageEnv(password: ["MSSQL_SA_PASSWORD", "SA_PASSWORD"])
        }
    }

    /// The kinds the panel speaks whose images have no client to run inside.
    package static func of(_ kind: DatabaseKind) -> DatabaseImageEnv {
        switch kind {
        case .elasticsearch: DatabaseImageEnv(password: ["ELASTIC_PASSWORD", "ELASTICSEARCH_PASSWORD"])
        case .opensearch: DatabaseImageEnv(password: ["OPENSEARCH_INITIAL_ADMIN_PASSWORD", "OPENSEARCH_PASSWORD"])
        case .rabbitmq:
            DatabaseImageEnv(
                user: ["RABBITMQ_DEFAULT_USER", "RABBITMQ_USERNAME"], password: ["RABBITMQ_DEFAULT_PASS", "RABBITMQ_PASSWORD"],
                database: ["RABBITMQ_DEFAULT_VHOST", "RABBITMQ_VHOST"], port: ["RABBITMQ_MANAGEMENT_PORT_NUMBER"])
        case .oracle:
            DatabaseImageEnv(
                user: ["APP_USER"], password: ["APP_USER_PASSWORD"], database: ["ORACLE_DATABASE", "ORACLE_PDB"], rootPassword: ["ORACLE_PASSWORD", "ORACLE_PWD"])
        case .s3:
            // MinIO's, then the names it had before 2021.
            DatabaseImageEnv(
                user: ["MINIO_ROOT_USER", "MINIO_ACCESS_KEY"], password: ["MINIO_ROOT_PASSWORD", "MINIO_SECRET_KEY"], port: ["MINIO_API_PORT_NUMBER"])
        default: DatabaseImageEnv()
        }
    }
}

/// A container's env read by those names: a value as it stands, one kept in
/// a secret's file (`<name>_FILE`) noted and never read. Each name is tried
/// bare, then with `_FILE`, before the next — `DockerClient.word`'s order.
struct DatabaseEnvReader {
    private let values: [String: String]
    /// What a file holds, and the variable that names the file.
    private(set) var files: [(what: String, name: String)] = []

    init(_ env: [(key: String, value: String)]) {
        values = Dictionary(env.map { ($0.key, $0.value) }, uniquingKeysWith: { $1 })
    }

    subscript(_ name: String) -> String? { values[name].flatMap { $0.isEmpty ? nil : $0 } }

    func isGiven(_ names: [String]) -> Bool { names.contains { self[$0] != nil || self[$0 + "_FILE"] != nil } }

    /// The first of `names` given: its value, or nil with the file noted
    /// as holding `what`.
    mutating func read(_ names: [String], _ what: String) -> String? {
        for name in names {
            if let value = self[name] { return value }
            if self[name + "_FILE"] != nil {
                files.append((what, name + "_FILE"))
                return nil
            }
        }
        return nil
    }

    /// What the form says of them.
    var note: String? {
        guard let first = files.first else { return nil }
        if files.count == 1 { return "Its \(first.what) is in a secret file (\(first.name)), which Overterm doesn't read: type it." }
        let whats = files.map(\.what).formatted(.list(type: .and).locale(Locale(identifier: "en_US")))
        return "Its \(whats) are in secret files (\(files.map(\.name).joined(separator: ", "))), which Overterm doesn't read: type them."
    }
}
