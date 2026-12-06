import Foundation

/// The kinds by what they are (DB-U4): how New Connection's menu groups
/// them and what the empty panel names — both from `DatabaseKind.allCases`,
/// so a kind added is listed without anyone writing it in a sentence.
extension DatabaseKind {
    package enum Family: CaseIterable {
        case sql, documents, search, timeSeries, streams, storage

        package var title: String {
            switch self {
            case .sql: "SQL"
            case .documents: "Documents, Key-Value and Graph"
            case .search: "Search"
            case .timeSeries: "Time Series and Observability"
            case .streams: "Streams and Queues"
            case .storage: "Storage"
            }
        }
    }

    package var family: Family {
        switch self {
        case .postgres, .mysql, .mariadb, .sqlite, .duckdb, .redshift, .clickhouse, .bigquery, .oracle: .sql
        case .mongodb, .documentdb, .redis, .dynamodb, .neo4j: .documents
        case .elasticsearch, .opensearch: .search
        case .prometheus, .loki, .tempo, .influxdb: .timeSeries
        case .kafka, .kafkaConnect, .ksqldb, .rabbitmq: .streams
        case .s3, .gcs: .storage
        }
    }

    /// Every kind under its family, in the families' order, each family's
    /// kinds as `allCases` has them; an empty family left out.
    package static var families: [FamilyKinds] {
        Family.allCases.compactMap { family -> FamilyKinds? in
            let kinds = allCases.filter { $0.family == family }
            guard !kinds.isEmpty else { return nil }
            return FamilyKinds(family: family, kinds: kinds)
        }
    }

    /// A family and its kinds: a section of New Connection's menu.
    package struct FamilyKinds: Identifiable {
        package let family: Family
        package let kinds: [DatabaseKind]
        package var id: Family { family }
    }

    /// The SQL a saved INSERT is written in (DB-U8): the kind's own
    /// quoting; PostgreSQL's — the standard's — for the rest.
    package var exportDialect: SQLDialect {
        switch self {
        case .redshift: .redshift
        case .mysql: .mysql
        case .mariadb: .mariadb
        case .sqlite: .sqlite
        case .oracle: .oracle
        case .clickhouse: .clickhouse
        case .bigquery: .bigquery
        case .duckdb: .duckdb
        default: .postgres
        }
    }

    /// INSERT statements as this kind writes them, each column's type
    /// deciding a number.
    package func insertStyle(types: [String]) -> ResultExport.InsertStyle {
        let dialect = exportDialect
        return ResultExport.InsertStyle(identifier: dialect.identifier, literal: dialect.literal, types: types)
    }

    /// The few the empty panel offers as buttons; the rest are under More….
    package static let featured: [DatabaseKind] = [.postgres, .mysql, .sqlite, .redis, .mongodb, .kafka]

    /// The empty panel's sentence: the featured kinds, how many more there
    /// are, and the buckets. Pure.
    package static var emptySentence: String {
        let databases = allCases.filter { !$0.isStorage }
        let named = featured.filter { !$0.isStorage }.map(\.title)
        let more = databases.count - named.count
        let storage = allCases.filter(\.isStorage).map(\.title)
        let list = named.joined(separator: ", ") + (more > 0 ? " and \(more) more kinds" : "")
        let buckets = storage.isEmpty ? "" : " — and \(storage.joined(separator: " or ")) buckets"
        return list + buckets + ". Passwords and keys stay in your keychain."
    }
}
