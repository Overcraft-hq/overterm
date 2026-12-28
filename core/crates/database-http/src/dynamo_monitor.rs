//! DynamoDB's Server page read from its descriptions (Swift's `DynamoOps`):
//! the region, the tables, the account's limits; each table as Sizes lists
//! it — items, size, billing, capacity, indexes, TTL, point-in-time
//! recovery. It has no sessions, no slow-query record and no users of its
//! own (IAM's). Pure: the driver asks, these read.

use overterm_database::monitoring::{ServerFact, ServerOverview, SizeEntry};
use serde_json::{Map, Value};

/// How many tables are read for Sizes: three calls each.
pub const DESCRIBED_TABLES: usize = 100;

/// What Sizes says beside the tables, always.
pub const SIZES_NOTE: &str = "DynamoDB updates a table's size and item count about every six hours. Consumed capacity and throttling are CloudWatch's metrics, not DynamoDB's API — not read here.";

/// A number as Foundation's `NSNumber.intValue` takes it: a fraction cut.
fn whole(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    value.as_i64().or_else(|| value.as_f64().map(|it| it as i64))
}

fn text<'a>(object: &'a Map<String, Value>, name: &str) -> Option<&'a str> {
    object.get(name)?.as_str()
}

fn objects(value: Option<&Value>) -> Vec<&Map<String, Value>> {
    value.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object).collect()
}

fn plural(count: i64, word: &str) -> String {
    format!("{count} {word}{}", if count == 1 { "" } else { "s" })
}

pub fn overview(
    region: &str,
    endpoint: &str,
    on_aws: bool,
    tables: usize,
    limits: Option<&Map<String, Value>>,
) -> ServerOverview {
    let mut facts = vec![
        ServerFact::new(
            "Region",
            region,
            Some(if on_aws { "AWS" } else { "DynamoDB Local or another endpoint" }.into()),
        ),
        ServerFact::new("Tables", tables.to_string(), Some(endpoint.to_string())),
    ];
    if let Some(limits) = limits {
        let number = |key: &str| whole(limits.get(key));
        if let (Some(read), Some(write)) =
            (number("AccountMaxReadCapacityUnits"), number("AccountMaxWriteCapacityUnits"))
        {
            facts.push(ServerFact::new(
                "Account capacity",
                format!("{read} / {write}"),
                Some("read / write units, provisioned tables together".into()),
            ));
        }
        if let (Some(read), Some(write)) =
            (number("TableMaxReadCapacityUnits"), number("TableMaxWriteCapacityUnits"))
        {
            facts.push(ServerFact::new(
                "A table's capacity",
                format!("{read} / {write}"),
                Some("read / write units at most".into()),
            ));
        }
    }
    ServerOverview {
        facts,
        notes: vec!["DynamoDB has no sessions, no record of slow requests and no users of its own (IAM's) — Sizes lists each table: items, size, billing, capacity, indexes, TTL and point-in-time recovery.".into()],
        measures: Vec::new(),
    }
}

/// `5/5 RCU/WCU`, where either is set.
fn capacity(value: Option<&Value>) -> Option<String> {
    let throughput = value?.as_object()?;
    let read = throughput.get("ReadCapacityUnits")?;
    let write = throughput.get("WriteCapacityUnits")?;
    if !read.is_number() || !write.is_number() {
        return None;
    }
    if whole(Some(read))? + whole(Some(write))? <= 0 {
        return None;
    }
    Some(format!("{read}/{write} RCU/WCU"))
}

/// A table as Sizes lists it, and its indexes.
pub fn table(
    description: &Map<String, Value>,
    ttl: Option<&Map<String, Value>>,
    backups: Option<&Map<String, Value>>,
) -> (SizeEntry, Vec<SizeEntry>) {
    let number = |value: Option<&Value>| whole(value).unwrap_or(0);
    let name = text(description, "TableName").unwrap_or("?");
    let items = number(description.get("ItemCount"));
    let billing = description
        .get("BillingModeSummary")
        .and_then(Value::as_object)
        .and_then(|it| text(it, "BillingMode"))
        .unwrap_or("PROVISIONED");
    let mut detail = vec![
        plural(items, "item"),
        if billing == "PAY_PER_REQUEST" {
            "on-demand".to_string()
        } else {
            capacity(description.get("ProvisionedThroughput"))
                .unwrap_or_else(|| "provisioned".into())
        },
    ];
    if let Some(status) = text(description, "TableStatus").filter(|it| *it != "ACTIVE") {
        detail.push(status.to_lowercase());
    }
    let global = objects(description.get("GlobalSecondaryIndexes"));
    let local = objects(description.get("LocalSecondaryIndexes"));
    if !global.is_empty() {
        detail.push(format!("{} GSI{}", global.len(), if global.len() == 1 { "" } else { "s" }));
    }
    if !local.is_empty() {
        detail.push(format!("{} LSI{}", local.len(), if local.len() == 1 { "" } else { "s" }));
    }
    if let Some(ttl) = ttl.and_then(|it| it.get("TimeToLiveDescription")).and_then(Value::as_object)
    {
        let status = text(ttl, "TimeToLiveStatus").unwrap_or("DISABLED");
        detail.push(if status == "ENABLED" {
            format!("TTL on {}", text(ttl, "AttributeName").unwrap_or("?"))
        } else {
            format!("TTL {}", status.to_lowercase())
        });
    }
    if let Some(pitr) = backups
        .and_then(|it| it.get("ContinuousBackupsDescription"))
        .and_then(Value::as_object)
        .and_then(|it| it.get("PointInTimeRecoveryDescription"))
        .and_then(Value::as_object)
        .and_then(|it| text(it, "PointInTimeRecoveryStatus"))
    {
        detail.push(format!("PITR {}", if pitr == "ENABLED" { "on" } else { "off" }));
    }
    let entry = SizeEntry {
        name: name.to_string(),
        schema: None,
        bytes: number(description.get("TableSizeBytes")),
        detail: Some(detail.join(" · ")),
        unit: None,
    };
    let mut indexes = Vec::new();
    for (list, label) in [(&global, "GSI"), (&local, "LSI")] {
        for index in list {
            let count = number(index.get("ItemCount"));
            let keys: Vec<&str> = objects(index.get("KeySchema"))
                .into_iter()
                .filter_map(|it| text(it, "AttributeName"))
                .collect();
            let mut said = vec![format!("{label} on {}", keys.join(", ")), plural(count, "item")];
            if let Some(capacity) = capacity(index.get("ProvisionedThroughput")) {
                said.push(capacity);
            }
            if let Some(status) = text(index, "IndexStatus").filter(|it| *it != "ACTIVE") {
                said.push(status.to_lowercase());
            }
            indexes.push(SizeEntry {
                name: text(index, "IndexName").unwrap_or("?").to_string(),
                schema: Some(name.to_string()),
                bytes: number(index.get("IndexSizeBytes")),
                detail: Some(said.join(" · ")),
                unit: None,
            });
        }
    }
    (entry, indexes)
}
