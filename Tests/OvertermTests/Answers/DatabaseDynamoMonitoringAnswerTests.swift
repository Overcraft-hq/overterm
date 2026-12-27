import XCTest

@testable import OvertermDatabase

/// DynamoDB's Server page read from its descriptions (`DynamoOps`), for the
/// Rust side (`SharedAnswers`, docs/rust-answers.md).
final class DatabaseDynamoMonitoringAnswerTests: XCTestCase {
    private func object(_ text: String?) -> [String: Any]? { text.flatMap { MonitoringJSON.parse($0) as? [String: Any] } }

    func testOverview() {
        let limits: [String?] = [
            #"{"AccountMaxReadCapacityUnits": 80000, "AccountMaxWriteCapacityUnits": 80000, "TableMaxReadCapacityUnits": 40000, "TableMaxWriteCapacityUnits": 40000}"#,
            #"{"AccountMaxReadCapacityUnits": 100, "TableMaxReadCapacityUnits": 7.9, "TableMaxWriteCapacityUnits": 3}"#, "{}", nil,
        ]
        var cases: [SharedAnswers.Case] = []
        for (region, endpoint, onAWS, tables) in [
            ("eu-west-1", "dynamodb.eu-west-1.amazonaws.com", true, 12), ("us-east-1", "localhost", false, 0),
        ] {
            for limit in limits {
                let answer = DynamoOps.overview(region: region, endpoint: endpoint, onAWS: onAWS, tables: tables, limits: object(limit))
                cases.append(
                    SharedAnswers.Case(
                        ["region": region, "endpoint": endpoint, "aws": onAWS, "tables": tables, "limits": limit.map { $0 as Any } ?? NSNull()],
                        MonitoringJSON.overview(answer)))
            }
        }
        SharedAnswers.check("database", "monitoring-dynamo-overview", cases)
    }

    func testTables() {
        let descriptions = [
            #"{"TableName": "orders", "ItemCount": 1, "TableSizeBytes": 2048, "TableStatus": "ACTIVE", "ProvisionedThroughput": {"ReadCapacityUnits": 5, "WriteCapacityUnits": 10}, "GlobalSecondaryIndexes": [{"IndexName": "byUser", "ItemCount": 3, "IndexSizeBytes": 512, "KeySchema": [{"AttributeName": "user", "KeyType": "HASH"}, {"AttributeName": "day", "KeyType": "RANGE"}], "ProvisionedThroughput": {"ReadCapacityUnits": 1, "WriteCapacityUnits": 1}, "IndexStatus": "CREATING"}], "LocalSecondaryIndexes": [{"IndexName": "byDay", "ItemCount": 1, "KeySchema": [{"AttributeName": "pk"}, {}]}, {}]}"#,
            #"{"TableName": "events", "ItemCount": 0, "TableSizeBytes": 0, "TableStatus": "UPDATING", "BillingModeSummary": {"BillingMode": "PAY_PER_REQUEST"}, "ProvisionedThroughput": {"ReadCapacityUnits": 0, "WriteCapacityUnits": 0}}"#,
            #"{"ItemCount": 2.7, "ProvisionedThroughput": {"ReadCapacityUnits": 0, "WriteCapacityUnits": 0}, "GlobalSecondaryIndexes": [{}, {}]}"#,
            "{}",
        ]
        let ttls: [String?] = [
            #"{"TimeToLiveDescription": {"TimeToLiveStatus": "ENABLED", "AttributeName": "expires"}}"#,
            #"{"TimeToLiveDescription": {"TimeToLiveStatus": "DISABLING"}}"#, #"{"TimeToLiveDescription": {}}"#, nil,
        ]
        let backups: [String?] = [
            #"{"ContinuousBackupsDescription": {"PointInTimeRecoveryDescription": {"PointInTimeRecoveryStatus": "ENABLED"}}}"#,
            #"{"ContinuousBackupsDescription": {"PointInTimeRecoveryDescription": {"PointInTimeRecoveryStatus": "DISABLED"}}}"#, nil,
        ]
        var cases: [SharedAnswers.Case] = []
        for description in descriptions {
            for (ttl, backup) in zip(ttls, backups + [nil]) {
                let (entry, indexes) = DynamoOps.table(object(description) ?? [:], ttl: object(ttl), backups: object(backup))
                cases.append(
                    SharedAnswers.Case(
                        ["description": description, "ttl": ttl.map { $0 as Any } ?? NSNull(), "backups": backup.map { $0 as Any } ?? NSNull()],
                        MonitoringJSON.sizes(DatabaseSizes(tables: [entry], indexes: indexes))))
            }
        }
        SharedAnswers.check("database", "monitoring-dynamo-tables", cases)
    }
}
