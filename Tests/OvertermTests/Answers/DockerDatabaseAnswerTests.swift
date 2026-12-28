import XCTest

@testable import OvertermDatabase
@testable import OvertermDocker

/// A database container as the Database panel and a terminal tab meet it,
/// for the Rust side (`SharedAnswers`, docs/rust-answers.md): its own client
/// (`DockerClient`), the variables its image reads (`DatabaseImageEnv`), the
/// connection guessed from it (`DockerDatabaseGuess`) or why there is none
/// (`DatabaseRefusal`), and a saved connection's container found again
/// (`DockerDatabaseOrigin`).
final class DockerDatabaseAnswerTests: XCTestCase {
    static let images = [
        "postgres", "postgres:16", "docker.io/library/postgres:16@sha256:abc", "Postgres:16-ALPINE", "localhost/postgres", "localhost:5000/team/pg:1",
        "ghcr.io/acme/platform-tools/postgres:15", "bitnami/postgresql:16", "postgis/postgis:16-3.4", "timescale/timescaledb:latest-pg16",
        "pgvector/pgvector:pg16", "citusdata/citus", "paradedb/paradedb", "prometheuscommunity/postgres-exporter", "quay.io/prometheuscommunity/postgres-exporter",
        "dpage/pgadmin4", "edoburu/pgbouncer", "mysql:8", "mysql/mysql-server:8.0", "percona:8", "percona/percona-server-mongodb:7",
        "percona/percona-distribution-postgresql:16", "percona/pmm-server", "mariadb:11", "mariadb/maxscale", "redis:7", "redis/redis-stack-server",
        "redislabs/redisinsight", "bitnami/redis-sentinel", "valkey/valkey:8", "bitnami/valkey", "mongo:7", "mongo-express", "mongodb/mongodb-community-server",
        "clickhouse/clickhouse-server:24", "clickhouse/clickhouse-keeper", "cassandra:5", "scylladb/scylla", "neo4j:5", "mcr.microsoft.com/mssql/server:2022-latest",
        "mcr.microsoft.com/mssql-tools", "elasticsearch:8.13.0", "docker.elastic.co/elasticsearch/elasticsearch:7.17.10", "docker.elastic.co/kibana/kibana:8",
        "opensearchproject/opensearch:2", "opensearchproject/opensearch-dashboards:2", "bitnami/elasticsearch", "gvenzl/oracle-free:23", "gvenzl/oracle-xe:21",
        "gvenzl/oracle-xe:11", "container-registry.oracle.com/database/free:latest", "container-registry.oracle.com/database/enterprise:19",
        "oracle/database:19.3.0-ee", "oraclelinux:9", "ghcr.io/graalvm/graalvm-ce", "apache/kafka:3.7", "apache/kafka-native", "bitnami/kafka",
        "confluentinc/cp-kafka:7.6", "confluentinc/cp-kafka-connect:7.6", "confluentinc/cp-schema-registry", "confluentinc/cp-kafka-rest",
        "confluentinc/cp-ksqldb-server", "confluentinc/ksqldb-server", "confluentinc/ksqldb-cli", "debezium/connect:2.5", "redpandadata/redpanda",
        "redpandadata/console", "provectuslabs/kafka-ui", "obsidiandynamics/kafdrop", "zookeeper", "influxdb:2", "influxdb:1.8", "quay.io/influxdb/influxdb3-core",
        "amazon/dynamodb-local", "rabbitmq:3-management", "rabbitmq:3", "bitnami/rabbitmq", "prom/prometheus", "prom/pushgateway", "prom/alertmanager",
        "grafana/loki:3", "grafana/loki-canary", "grafana/tempo", "grafana/tempo-query", "minio/minio", "minio/mc", "bitnami/minio", "eqalpha/keydb",
        "docker.dragonflydb.io/dragonflydb/dragonfly", "tempo/something", "nginx", "", "sha256:0123456789abcdef", "postgres@sha256:abc", "a//b/postgres",
        "registry.example.com:5000/x", "postgres:", "web-ui/postgres", "postgres/web-ui",
    ]

    func testAnImageRead() {
        SharedAnswers.check(
            "docker", "database-image",
            Self.images.map { image in
                let guess = DockerDatabaseGuess.kind(of: image)
                return SharedAnswers.Case(
                    ["image": image],
                    [
                        "components": DockerClient.components(of: image), "words": DockerClient.words(of: image),
                        "client": DockerClient.kind(of: image)?.rawValue as Any? ?? NSNull(),
                        "kind": guess.map { [$0.0.rawValue, $0.port] as Any } ?? NSNull(), "major": DockerDatabaseGuess.majorTag(image),
                    ])
            })
    }

    func testSpoken() {
        SharedAnswers.check("docker", "database-spoken", [SharedAnswers.Case("spoken", DockerDatabaseGuess.spoken)])
    }

    /// The client's words for an env that names these.
    func testTheClientRun() {
        let envs: [[String]] = [
            [], ["POSTGRES_PASSWORD"], ["POSTGRES_USER", "POSTGRES_PASSWORD"], ["POSTGRES_USER", "POSTGRES_DB"], ["POSTGRESQL_USERNAME", "POSTGRESQL_PASSWORD_FILE"],
            ["POSTGRES_PASSWORD_FILE", "POSTGRES_PASSWORD"], ["MYSQL_ROOT_PASSWORD"], ["MYSQL_USER", "MYSQL_PASSWORD", "MYSQL_DATABASE"], ["MYSQL_USER"],
            ["MYSQL_ALLOW_EMPTY_PASSWORD"], ["MARIADB_ALLOW_EMPTY_ROOT_PASSWORD"], ["MARIADB_ROOT_PASSWORD_FILE", "MARIADB_DATABASE"], ["REDIS_PASSWORD"],
            ["REDIS_PASSWORD", "REDIS_PORT_NUMBER"], ["VALKEY_PASSWORD_FILE"], ["MONGO_INITDB_ROOT_USERNAME", "MONGO_INITDB_ROOT_PASSWORD"],
            ["MONGO_INITDB_ROOT_PASSWORD", "MONGO_INITDB_DATABASE"], ["CLICKHOUSE_USER", "CLICKHOUSE_PASSWORD", "CLICKHOUSE_DB"],
            ["CLICKHOUSE_ADMIN_USER", "CLICKHOUSE_ADMIN_PASSWORD"], ["CLICKHOUSE_PASSWORD_FILE"], ["CASSANDRA_USER"], ["NEO4J_AUTH"], ["NEO4J_AUTH_FILE"],
            ["MSSQL_SA_PASSWORD"], ["SA_PASSWORD_FILE"],
        ]
        var cases: [SharedAnswers.Case] = []
        for kind in DockerClient.Kind.allCases {
            for env in envs {
                let names = Set(env)
                let (setup, words) = DockerClient.invocation(kind, env: names)
                cases.append(
                    SharedAnswers.Case(
                        ["kind": kind.rawValue, "env": env],
                        [
                            "program": kind.program, "setup": setup, "words": words, "arguments": DockerClient.arguments(kind, env: names),
                            "command": DockerClient.command(kind, in: Self.container(["Names": ["/shop db-1"]]), env: names),
                            "database": kind.database.map { [$0.0.rawValue, $0.port] as Any } ?? NSNull(),
                        ]))
            }
        }
        SharedAnswers.check("docker", "database-client", cases)
    }

    func testThePortItWasStartedOn() {
        let commands: [(DatabaseKind, [String])] = [
            (.postgres, ["postgres", "-p", "5433"]), (.postgres, ["postgres", "--port=5434"]), (.postgres, ["postgres", "-c", "port=5435"]),
            (.postgres, ["postgres", "-cport=5436"]), (.postgres, ["sh", "-c", "exec postgres -p 6000 -c max_connections=10"]), (.postgres, ["postgres", "-p"]),
            (.postgres, ["postgres", "-p", "70000"]), (.postgres, ["postgres", "-p", "x", "-p", "5437"]), (.postgres, ["postgres", "-c", "port="]),
            (.mysql, ["mysqld", "-P", "3307"]), (.mysql, ["mysqld", "--port=3308"]), (.mariadb, ["mariadbd", "--port", "3309"]), (.redis, ["redis-server", "--port", "6380"]),
            (.mongodb, ["mongod", "--port=27018"]), (.prometheus, ["prometheus", "--web.listen-address=0.0.0.0:9091"]), (.s3, ["minio", "server", "/data", "--address", ":9100"]),
            (.s3, ["minio", "server", "--address=:+9101"]), (.clickhouse, ["clickhouse", "--port", "9000"]), (.postgres, []), (.postgres, ["postgres\t-p\n5438"]),
            (.redis, ["redis-server", "--port", "6381", "--port", "nope"]), (.postgres, ["postgres", "-p", "-5"]),
        ]
        SharedAnswers.check(
            "docker", "database-started-port",
            commands.map { kind, command in
                SharedAnswers.Case(["kind": kind.rawValue, "command": command], DatabasePort.started(kind, command) as Any? ?? NSNull())
            })
    }

    // MARK: Containers

    /// A list's row, as the engine writes it: these fields over a running postgres.
    static func row(_ fields: [String: Any]) -> [String: Any] {
        var object: [String: Any] = ["Id": "c0ffee", "Names": ["/db-1"], "Image": "postgres:16", "Created": 100, "State": "running", "Status": "Up 2 minutes"]
        object.merge(fields) { $1 }
        return object
    }

    static func container(_ fields: [String: Any]) -> ContainerSummary { decoded(row(fields)) }

    static func decoded(_ object: [String: Any]) -> ContainerSummary {
        let data = try! JSONSerialization.data(withJSONObject: object)
        return try! JSONDecoder().decode(ContainerSummary.self, from: data)
    }

    static func ports(_ list: [(Int, Int?, String?)]) -> [[String: Any]] {
        list.map { privatePort, publicPort, ip in
            var port: [String: Any] = ["PrivatePort": privatePort, "Type": "tcp"]
            if let publicPort { port["PublicPort"] = publicPort }
            if let ip { port["IP"] = ip }
            return port
        }
    }

    static let compose: [String: String] = [
        "com.docker.compose.project": "shop", "com.docker.compose.service": "db", "com.docker.compose.project.working_dir": "/repo/shop",
    ]

    /// A case: a container's fields, its env, its inspect, the engine.
    struct GuessCase {
        var name: String
        var fields: [String: Any]
        var env: [String] = []
        var detail: [String: Any]? = nil
        var engine: String? = nil
        var reference: String? = nil
    }

    static var published: [[String: Any]] { ports([(5432, 5432, "0.0.0.0"), (5432, 5432, "::")]) }

    static var guessCases: [GuessCase] {
        [
            GuessCase(name: "postgres, bare", fields: ["Ports": published]),
            GuessCase(name: "postgres, user", fields: ["Ports": published], env: ["POSTGRES_USER=shop", "POSTGRES_PASSWORD=made-up-pw"]),
            GuessCase(name: "postgres, user and db", fields: ["Ports": published], env: ["POSTGRES_USER=shop", "POSTGRES_DB=orders", "POSTGRES_PASSWORD="]),
            GuessCase(name: "postgres, empty user", fields: ["Ports": published], env: ["POSTGRES_USER="]),
            GuessCase(name: "postgres, files", fields: ["Ports": published], env: ["POSTGRES_USER_FILE=/run/secrets/u", "POSTGRES_PASSWORD_FILE=/run/secrets/p"]),
            GuessCase(name: "postgres, db file", fields: ["Ports": published], env: ["POSTGRES_DB_FILE=/run/secrets/d", "POSTGRES_USER=shop"]),
            GuessCase(
                name: "bitnami postgres", fields: ["Image": "bitnami/postgresql:16", "Ports": published],
                env: ["POSTGRESQL_USERNAME=app", "POSTGRESQL_PASSWORD=made-up-pw", "POSTGRESQL_DATABASE=app"]),
            GuessCase(name: "postgres, compose", fields: ["Ports": published, "Labels": compose]),
            GuessCase(
                name: "postgres, compose by file",
                fields: [
                    "Ports": published,
                    "Labels": [
                        "com.docker.compose.project": "shop", "com.docker.compose.service": "db", "com.docker.compose.project.config_files": "/repo/shop/compose.yaml,/repo/shop/compose.override.yaml",
                    ],
                ]),
            GuessCase(name: "postgres, one-off", fields: ["Ports": published, "Labels": compose.merging(["com.docker.compose.oneoff": "True"]) { $1 }]),
            GuessCase(name: "postgres, a pod's", fields: ["Ports": published, "Labels": ["io.kubernetes.pod.name": "db-0"]]),
            GuessCase(name: "postgres, on loopback", fields: ["Ports": ports([(5432, 15432, "127.0.0.1")])]),
            GuessCase(name: "postgres, two published", fields: ["Ports": ports([(5432, 15432, "0.0.0.0"), (5432, 5432, "0.0.0.0")])]),
            GuessCase(name: "postgres, PGPORT", fields: ["Ports": ports([(5433, 5433, nil), (5432, 5432, nil)])], env: ["PGPORT=5433"]),
            GuessCase(name: "postgres, bad PGPORT", fields: ["Ports": published], env: ["PGPORT=fast"]),
            GuessCase(
                name: "postgres, started on", fields: ["Ports": ports([(5433, 6543, nil), (5432, 5432, nil)])],
                detail: ["Config": ["Cmd": ["postgres", "-p", "5433"], "Entrypoint": ["docker-entrypoint.sh"]]]),
            GuessCase(name: "postgres, not published", fields: ["Ports": ports([(5432, nil, nil)])]),
            GuessCase(name: "postgres, others published", fields: ["Ports": ports([(8080, 8080, nil), (9187, 9187, nil)]), "Labels": compose]),
            GuessCase(name: "postgres, one other published", fields: ["Ports": ports([(8080, 8080, nil)]), "Labels": compose]),
            GuessCase(name: "postgres, host network", fields: [:], detail: ["Config": [:], "HostConfig": ["NetworkMode": "host"]]),
            GuessCase(name: "postgres, no network", fields: [:], detail: ["Config": [:], "HostConfig": ["NetworkMode": "none"]]),
            GuessCase(name: "postgres, shared network", fields: [:], detail: ["Config": [:], "HostConfig": ["NetworkMode": "container:abc"]]),
            GuessCase(name: "postgres, paused", fields: ["Ports": published, "State": "paused"]),
            GuessCase(name: "postgres, exited", fields: ["Ports": published, "State": "exited"]),
            GuessCase(name: "postgres, created", fields: ["Ports": published, "State": "created"]),
            GuessCase(name: "postgres, restarting", fields: ["Ports": published, "State": "restarting"]),
            GuessCase(name: "postgres, removing", fields: ["Ports": published, "State": "removing"]),
            GuessCase(name: "postgres, dead", fields: ["Ports": published, "State": "dead"]),
            GuessCase(name: "postgres, over ssh", fields: ["Ports": published], engine: "ssh://me@build.example.com:2222"),
            GuessCase(name: "postgres, over ssh, no user", fields: ["Ports": ports([(5432, 5432, "127.0.0.1")])], engine: "ssh://build.example.com"),
            GuessCase(name: "postgres, over tcp", fields: ["Ports": published], engine: "tcp://10.0.0.5:2376"),
            GuessCase(name: "postgres, over tcp, loopback", fields: ["Ports": ports([(5432, 5432, "127.0.0.1")])], engine: "tcp://10.0.0.5:2376"),
            GuessCase(name: "postgres, over tcp, bound", fields: ["Ports": ports([(5432, 5432, "10.0.0.9")])], engine: "tcp://10.0.0.5:2376"),
            GuessCase(name: "postgres, local tcp", fields: ["Ports": published], engine: "tcp://127.0.0.1:2375"),
            GuessCase(name: "mysql, root", fields: ["Image": "mysql:8", "Ports": ports([(3306, 3306, nil)])], env: ["MYSQL_ROOT_PASSWORD=made-up-pw", "MYSQL_DATABASE=shop"]),
            GuessCase(
                name: "mysql, app user", fields: ["Image": "mysql:8", "Ports": ports([(3306, 3306, nil)])],
                env: ["MYSQL_USER=app", "MYSQL_PASSWORD=made-up-pw", "MYSQL_ROOT_PASSWORD=root-pw"]),
            GuessCase(name: "mysql, user alone", fields: ["Image": "mysql:8", "Ports": ports([(3306, 3306, nil)])], env: ["MYSQL_USER=app"]),
            GuessCase(name: "mysql, X port", fields: ["Image": "mysql:8", "Ports": ports([(33060, 33060, nil)])]),
            GuessCase(name: "mariadb, files", fields: ["Image": "mariadb:11", "Ports": ports([(3306, 3306, nil)])], env: ["MARIADB_USER=app", "MARIADB_PASSWORD_FILE=/s/p"]),
            GuessCase(name: "clickhouse", fields: ["Image": "clickhouse/clickhouse-server", "Ports": ports([(8123, 8123, nil)])]),
            GuessCase(name: "clickhouse, empty user", fields: ["Image": "clickhouse/clickhouse-server", "Ports": ports([(8123, 8123, nil)])], env: ["CLICKHOUSE_USER_FILE=/s"]),
            GuessCase(name: "clickhouse, native only", fields: ["Image": "clickhouse/clickhouse-server", "Ports": ports([(9000, 9000, nil), (9440, 9440, nil)])]),
            GuessCase(name: "redis", fields: ["Image": "redis:7", "Ports": ports([(6379, 6379, nil)])]),
            GuessCase(name: "redis, bitnami", fields: ["Image": "bitnami/redis", "Ports": ports([(6379, 6379, nil)])], env: ["REDIS_PASSWORD=made-up-pw"]),
            GuessCase(name: "valkey", fields: ["Image": "valkey/valkey", "Ports": ports([(6379, 6379, nil)])], env: ["VALKEY_PASSWORD_FILE=/s"]),
            GuessCase(name: "keydb", fields: ["Image": "eqalpha/keydb", "Ports": ports([(6379, 6379, nil)])]),
            GuessCase(name: "elasticsearch 8", fields: ["Image": "elasticsearch:8.13.0", "Ports": ports([(9200, 9200, nil)])], env: ["ELASTIC_PASSWORD=made-up-pw"]),
            GuessCase(name: "elasticsearch 7", fields: ["Image": "elasticsearch:7.17.10", "Ports": ports([(9200, 9200, nil)])]),
            GuessCase(name: "elasticsearch, no security", fields: ["Image": "elasticsearch:8.13.0", "Ports": ports([(9200, 9200, nil)])], env: ["xpack.security.enabled=FALSE"]),
            GuessCase(
                name: "elasticsearch, no tls", fields: ["Image": "elasticsearch:8.13.0", "Ports": ports([(9200, 9200, nil)])],
                env: ["xpack.security.http.ssl.enabled=false"]),
            GuessCase(
                name: "elasticsearch, by reference", fields: ["Image": "sha256:feed", "ImageID": "sha256:feed", "Ports": ports([(9200, 9200, nil)])],
                reference: "elasticsearch:7.10.0"),
            GuessCase(name: "opensearch", fields: ["Image": "opensearchproject/opensearch:2", "Ports": ports([(9200, 9200, nil)])], env: ["OPENSEARCH_INITIAL_ADMIN_PASSWORD=pw"]),
            GuessCase(name: "opensearch, off", fields: ["Image": "opensearchproject/opensearch:2", "Ports": ports([(9200, 9200, nil)])], env: ["DISABLE_SECURITY_PLUGIN=true"]),
            GuessCase(name: "neo4j", fields: ["Image": "neo4j:5", "Ports": ports([(7474, 7474, nil)])], env: ["NEO4J_AUTH=neo4j/made-up-pw"]),
            GuessCase(name: "neo4j, none", fields: ["Image": "neo4j:5", "Ports": ports([(7474, 7474, nil)])], env: ["NEO4J_AUTH=none"]),
            GuessCase(name: "neo4j, no slash", fields: ["Image": "neo4j:5", "Ports": ports([(7474, 7474, nil)])], env: ["NEO4J_AUTH=odd"]),
            GuessCase(name: "neo4j, bolt only", fields: ["Image": "neo4j:5", "Ports": ports([(7687, 7687, nil)])]),
            GuessCase(name: "neo4j, file", fields: ["Image": "neo4j:5", "Ports": ports([(7474, 7474, nil)])], env: ["NEO4J_AUTH_FILE=/s"]),
            GuessCase(
                name: "influxdb 2", fields: ["Image": "influxdb:2", "Ports": ports([(8086, 8086, nil)])],
                env: ["DOCKER_INFLUXDB_INIT_ORG=acme", "DOCKER_INFLUXDB_INIT_BUCKET=metrics", "DOCKER_INFLUXDB_INIT_ADMIN_TOKEN=made-up-token"]),
            GuessCase(name: "influxdb 1", fields: ["Image": "influxdb:1.8", "Ports": ports([(8086, 8086, nil)])], env: ["INFLUXDB_DB=metrics", "INFLUXDB_USER=u", "INFLUXDB_USER_PASSWORD=p"]),
            GuessCase(
                name: "influxdb 1, admin", fields: ["Image": "influxdb:1.8", "Ports": ports([(8086, 8086, nil)])],
                env: ["INFLUXDB_DB=metrics", "INFLUXDB_ADMIN_USER=a", "INFLUXDB_ADMIN_PASSWORD_FILE=/s"]),
            GuessCase(name: "influxdb, nothing", fields: ["Image": "influxdb:2", "Ports": ports([(8086, 8086, nil)])]),
            GuessCase(name: "rabbitmq", fields: ["Image": "rabbitmq:3-management", "Ports": ports([(15672, 15672, nil), (5672, 5672, nil)])]),
            GuessCase(
                name: "rabbitmq, user", fields: ["Image": "rabbitmq:3-management", "Ports": ports([(15672, 15672, nil)])],
                env: ["RABBITMQ_DEFAULT_USER=app", "RABBITMQ_DEFAULT_PASS=pw", "RABBITMQ_DEFAULT_VHOST=shop"]),
            GuessCase(name: "rabbitmq, amqp only", fields: ["Image": "rabbitmq:3", "Ports": ports([(5672, 5672, nil)]), "Labels": compose]),
            GuessCase(name: "oracle free", fields: ["Image": "gvenzl/oracle-free:23", "Ports": ports([(1521, 1521, nil)])], env: ["ORACLE_PASSWORD=pw"]),
            GuessCase(
                name: "oracle free, app", fields: ["Image": "gvenzl/oracle-free:23", "Ports": ports([(1521, 1521, nil)])],
                env: ["APP_USER=shop", "APP_USER_PASSWORD=pw", "ORACLE_DATABASE=,ORDERS,BILLING"]),
            GuessCase(name: "oracle xe 11", fields: ["Image": "gvenzl/oracle-xe:11", "Ports": ports([(1521, 1521, nil)])]),
            GuessCase(name: "oracle xe", fields: ["Image": "gvenzl/oracle-xe:21", "Ports": ports([(1521, 1521, nil)])]),
            GuessCase(name: "oracle enterprise", fields: ["Image": "container-registry.oracle.com/database/enterprise:19", "Ports": ports([(1521, 1521, nil)])], env: ["ORACLE_PWD=pw"]),
            GuessCase(name: "dynamodb", fields: ["Image": "amazon/dynamodb-local", "Ports": ports([(8000, 8000, nil)])], env: ["AWS_DEFAULT_REGION=eu-west-1"]),
            GuessCase(name: "dynamodb, bare", fields: ["Image": "amazon/dynamodb-local", "Ports": ports([(8000, 8000, nil)])]),
            GuessCase(name: "mongo", fields: ["Image": "mongo:7", "Ports": ports([(27017, 27017, nil)])], env: ["MONGO_INITDB_ROOT_USERNAME=root", "MONGO_INITDB_ROOT_PASSWORD=pw"]),
            GuessCase(name: "mongo, password alone", fields: ["Image": "mongo:7", "Ports": ports([(27017, 27017, nil)])], env: ["MONGO_INITDB_ROOT_PASSWORD=pw"]),
            GuessCase(name: "mongo, user file", fields: ["Image": "mongo:7", "Ports": ports([(27017, 27017, nil)])], env: ["MONGO_INITDB_ROOT_USERNAME_FILE=/s"]),
            GuessCase(
                name: "mongo, bitnami app", fields: ["Image": "bitnami/mongodb", "Ports": ports([(27017, 27017, nil)])],
                env: ["MONGODB_USERNAME=app", "MONGODB_PASSWORD=pw", "MONGODB_DATABASE=shop", "MONGODB_ROOT_PASSWORD=r"]),
            GuessCase(name: "mongo, nothing", fields: ["Image": "mongo:7", "Ports": ports([(27017, 27017, nil)])]),
            GuessCase(name: "kafka", fields: ["Image": "apache/kafka:3.7", "Ports": ports([(9092, 9092, nil)])]),
            GuessCase(name: "kafka connect", fields: ["Image": "confluentinc/cp-kafka-connect", "Ports": ports([(8083, 8083, nil)])]),
            GuessCase(name: "ksqldb", fields: ["Image": "confluentinc/ksqldb-server", "Ports": ports([(8088, 8088, nil)])]),
            GuessCase(name: "prometheus", fields: ["Image": "prom/prometheus", "Ports": ports([(9091, 9091, nil)])], detail: ["Config": ["Cmd": ["--web.listen-address=:9091"]]]),
            GuessCase(name: "loki", fields: ["Image": "grafana/loki", "Ports": ports([(3100, 3100, nil)])]),
            GuessCase(name: "tempo", fields: ["Image": "grafana/tempo", "Ports": ports([(3200, 3200, nil)])]),
            GuessCase(name: "minio", fields: ["Image": "minio/minio", "Ports": ports([(9000, 9000, nil), (9001, 9001, nil)])]),
            GuessCase(name: "minio, root", fields: ["Image": "minio/minio", "Ports": ports([(9000, 9000, nil)])], env: ["MINIO_ROOT_USER=admin", "MINIO_ROOT_PASSWORD=pw"]),
            GuessCase(name: "minio, console only", fields: ["Image": "minio/minio", "Ports": ports([(9001, 9001, nil)])]),
            GuessCase(name: "minio, bitnami", fields: ["Image": "bitnami/minio", "Ports": ports([(9000, 9000, nil)])]),
            GuessCase(name: "minio, over ssh", fields: ["Image": "minio/minio", "Ports": ports([(9000, 9000, nil)])], engine: "ssh://me@build.example.com"),
            GuessCase(name: "minio, over ssh, loopback", fields: ["Image": "minio/minio", "Ports": ports([(9000, 9000, "127.0.0.1")])], engine: "ssh://me@build.example.com"),
            GuessCase(name: "cassandra", fields: ["Image": "cassandra:5", "Ports": ports([(9042, 9042, nil)])]),
            GuessCase(name: "cassandra, stopped", fields: ["Image": "cassandra:5", "State": "exited"]),
            GuessCase(name: "mssql", fields: ["Image": "mcr.microsoft.com/mssql/server", "Ports": ports([(1433, 1433, nil)])]),
            GuessCase(name: "nginx", fields: ["Image": "nginx", "Ports": ports([(80, 8080, nil)])]),
            GuessCase(name: "listed by id", fields: ["Image": "sha256:feed", "ImageID": "sha256:feed", "Ports": published]),
            GuessCase(name: "listed by id, reference", fields: ["Image": "sha256:feed", "ImageID": "sha256:feed", "Ports": published], reference: "postgres:16"),
            GuessCase(name: "listed by moved id", fields: ["Image": "abc123", "ImageID": "abc123", "Ports": published], reference: "mysql:8"),
            GuessCase(
                name: "compose project named redis",
                fields: [
                    "Image": "fix-redis-timeout-api", "Ports": ports([(8080, 8080, nil)]),
                    "Labels": ["com.docker.compose.project": "fix-redis-timeout", "com.docker.compose.service": "api"],
                ]),
            GuessCase(
                name: "compose project admin-panel",
                fields: [
                    "Image": "postgres:16", "Ports": published,
                    "Labels": ["com.docker.compose.project": "admin-panel", "com.docker.compose.service": "postgres"],
                ]),
            GuessCase(
                name: "built db, port alone", fields: ["Image": "shop-db", "Ports": ports([(5432, 5432, nil)]), "Labels": compose]),
            GuessCase(
                name: "built store, port alone",
                fields: [
                    "Image": "shop-store", "Ports": ports([(5432, 5432, nil)]),
                    "Labels": ["com.docker.compose.project": "shop", "com.docker.compose.service": "store"],
                ]),
            GuessCase(
                name: "built store, env",
                fields: [
                    "Image": "shop-store", "Ports": ports([(5432, 5432, nil)]),
                    "Labels": ["com.docker.compose.project": "shop", "com.docker.compose.service": "store"],
                ], env: ["POSTGRES_PASSWORD=pw"],
                detail: ["Config": ["Env": ["POSTGRES_PASSWORD=pw"]]]),
            GuessCase(
                name: "built store, mark",
                fields: [
                    "Image": "shop_store", "Ports": ports([(6379, 6379, nil)]),
                    "Labels": ["com.docker.compose.project": "shop", "com.docker.compose.service": "store"],
                ], env: ["REDIS_VERSION=7.2"],
                detail: ["Config": ["Env": ["REDIS_VERSION=7.2"]]]),
            GuessCase(
                name: "built store, exposed", fields: ["Image": "shop-store", "Ports": ports([]), "Labels": ["com.docker.compose.project": "shop", "com.docker.compose.service": "store"]],
                env: ["MYSQL_ROOT_PASSWORD_FILE=/s"], detail: ["Config": ["Env": ["MYSQL_ROOT_PASSWORD_FILE=/s"], "ExposedPorts": ["3306/tcp": [:], "33060/tcp": [:]]]]),
            GuessCase(
                name: "image named db", fields: ["Image": "db", "Ports": ports([(5432, 5432, nil)]), "Labels": compose]),
        ]
    }

    static func endpoint(_ host: String?) -> DockerEndpoint? {
        host.map { DockerEndpoint(address: DockerEndpoint.address(of: $0), context: nil, source: "docker.endpoint") }
    }

    /// An inspect, as the engine writes it: these fields over the least it says.
    static func inspect(_ fields: [String: Any]?) -> [String: Any]? {
        guard var object = fields else { return nil }
        object["Id"] = "c0ffee"
        object["Name"] = "/db-1"
        object["State"] = ["Status": "running"]
        if object["Config"] == nil { object["Config"] = [String: Any]() }
        return object
    }

    static func detail(_ object: [String: Any]?) -> ContainerDetail? {
        guard let object else { return nil }
        let data = try! JSONSerialization.data(withJSONObject: object)
        return try! JSONDecoder().decode(ContainerDetail.self, from: data)
    }

    static func env(_ list: [String]) -> [(key: String, value: String)] {
        list.map { entry in
            guard let equals = entry.firstIndex(of: "=") else { return (entry, "") }
            return (String(entry[..<equals]), String(entry[entry.index(after: equals)...]))
        }
    }

    static func connection(_ connection: DatabaseConnection) -> [String: Any] {
        [
            "name": connection.name, "kind": connection.kind.rawValue, "host": connection.host, "port": connection.port as Any? ?? NSNull(),
            "user": connection.user, "database": connection.database, "sslMode": connection.sslMode.rawValue, "location": connection.location,
            "project": connection.project, "authSource": connection.authSource, "provider": connection.provider.rawValue, "pathStyle": connection.pathStyle,
            "sshEnabled": connection.sshEnabled, "sshHost": connection.sshHost, "sshUser": connection.sshUser, "sshPort": connection.sshPort as Any? ?? NSNull(),
            "origin": connection.origin.map { origin in
                let data = try! JSONEncoder().encode(origin)
                return try! JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed])
            } ?? NSNull(),
        ]
    }

    func testAConnectionGuessed() {
        SharedAnswers.check(
            "docker", "database-guess",
            Self.guessCases.map { item in
                let row = Self.row(item.fields), inspect = Self.inspect(item.detail)
                let container = Self.decoded(row)
                let endpoint = Self.endpoint(item.engine)
                let detail = Self.detail(inspect)
                let client = DockerClient.kind(of: container, reference: item.reference, detail: detail)
                var answer: [String: Any] = [
                    "client": client?.rawValue as Any? ?? NSNull(),
                    "kind": DockerDatabaseGuess.kind(of: container, reference: item.reference, detail: detail).map { [$0.0.rawValue, $0.port] as Any } ?? NSNull(),
                    "builtUnnamed": DockerClient.isBuiltUnnamed(container, reference: item.reference),
                    "imageWords": DockerClient.imageWords(of: container, reference: item.reference) as Any? ?? NSNull(),
                    "connectionName": DockerDatabaseGuess.connectionName(container),
                    "composeFolder": DockerDatabaseGuess.composeFolder(of: container),
                ]
                switch DockerDatabaseGuess.find(container, env: Self.env(item.env), endpoint: endpoint, reference: item.reference, detail: detail) {
                case .success(let guess):
                    answer["guess"] = [
                        "connection": Self.connection(guess.connection), "password": guess.password as Any? ?? NSNull(), "note": guess.note as Any? ?? NSNull(),
                    ]
                case .failure(let refusal):
                    answer["refusal"] = [
                        "said": refusal.said(of: container, client: client),
                        "away": refusal.said(of: container, place: endpoint?.remoteHost ?? "this Mac", keys: false),
                        "steps": refusal.steps(for: container, client: client).map(\.title),
                        "copied": refusal.steps(for: container, client: client).compactMap { step -> String? in
                            if case .copyPorts(let line) = step { return line }
                            return nil
                        },
                    ]
                }
                let input: [String: Any] = [
                    "case": item.name, "container": row, "env": item.env, "detail": inspect as Any? ?? NSNull(), "engine": item.engine as Any? ?? NSNull(),
                    "reference": item.reference as Any? ?? NSNull(),
                ]
                return SharedAnswers.Case(input, answer)
            })
    }

    /// Containers a saved connection's origin is among: which one it is now,
    /// and what is said when none is.
    func testAnOriginFoundAgain() {
        let compose = Self.compose
        let rows: [[String: Any]] = [
            Self.row(["Id": "old", "Created": 10, "State": "exited", "Labels": compose]),
            Self.row(["Id": "running-unpublished", "Created": 20, "Labels": compose]),
            Self.row(["Id": "running-published", "Created": 15, "Labels": compose, "Ports": Self.published]),
            Self.row(["Id": "running-published-newer", "Created": 30, "Labels": compose, "Ports": Self.published]),
            Self.row(["Id": "one-off", "Created": 99, "Labels": compose.merging(["com.docker.compose.oneoff": "True"]) { $1 }, "Ports": Self.published]),
            Self.row(
                [
                    "Id": "other-folder", "Created": 50, "Ports": Self.published,
                    "Labels": compose.merging(["com.docker.compose.project.working_dir": "/elsewhere/shop"]) { $1 },
                ]),
            Self.row(["Id": "named", "Names": ["/pg"], "Created": 5]),
            Self.row(["Id": "named-too", "Names": ["/pg"], "Created": 6, "Ports": Self.published]),
            Self.row(["Id": "cache", "Names": ["/cache"], "Labels": ["com.docker.compose.project": "shop", "com.docker.compose.service": "cache"]]),
        ]
        let containers = rows.map(Self.decoded)
        let sets: [(String, [Int])] = [
            ("all", Array(containers.indices)), ("stopped and unpublished", [0, 1]), ("stopped", [0]), ("elsewhere", [5]), ("none", []), ("one-off", [4]),
            ("named", [6]), ("cache", [8]),
        ]
        let origins = [
            #"{"kind":"compose","project":"shop","service":"db","folder":"/repo/shop"}"#,
            #"{"kind":"compose","project":"shop","service":"db"}"#,
            #"{"kind":"compose","project":"shop","service":"db","folder":"/elsewhere/shop"}"#,
            #"{"kind":"compose","project":"shop","service":"api","folder":"/repo/shop"}"#,
            #"{"kind":"container","name":"pg"}"#,
            #"{"kind":"container","name":"pg","engine":"build.example.com"}"#,
            #"{"kind":"pod","context":"dev","namespace":"shop","owner":"deployment","name":"db","port":5432}"#,
            #"{"kind":"vm","name":"x"}"#,
        ]
        var cases: [SharedAnswers.Case] = []
        for text in origins {
            let origin = try! JSONDecoder().decode(DatabaseOrigin.self, from: Data(text.utf8))
            for (name, indices) in sets {
                let among = indices.map { containers[$0] }
                cases.append(
                    SharedAnswers.Case(
                        ["origin": text, "among": name, "containers": indices.map { rows[$0] }],
                        [
                            "found": DockerDatabaseOrigin.container(of: origin, in: among)?.Id as Any? ?? NSNull(),
                            "gone": DockerDatabaseOrigin.gone(origin, in: among),
                        ]))
            }
        }
        SharedAnswers.check("docker", "database-origin", cases)
    }
}
