import XCTest

@testable import OvertermDatabase

/// BigQuery's Server page (`BigQueryOps`), for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md).
final class DatabaseBigQueryMonitoringAnswerTests: XCTestCase {
    private typealias J = MonitoringJSON

    func testStatementsAndWords() {
        let locations = ["", "US", " eu ", "europe-west1", "us;DROP", "ÜS-1", "\t"]
        SharedAnswers.check(
            "database", "monitoring-bigquery-regions",
            locations.map { location in
                let region = BigQueryOps.region(location)
                return SharedAnswers.Case(
                    location,
                    [
                        "region": region.qualifier, "assumed": region.assumed, "slow": BigQueryOps.slowSQL(region: region.qualifier),
                        "datasets": BigQueryOps.datasetSizesSQL(region: region.qualifier), "tables": BigQueryOps.tableSizesSQL(region: region.qualifier),
                    ])
            })
        let ids = ["job_abc-123", "", "a b", "bquxjob_1e2", "é", String(repeating: "a", count: 1025), "x.y"]
        SharedAnswers.check("database", "monitoring-bigquery-job-ids", ids.map { SharedAnswers.Case($0, BigQueryOps.isJobID($0)) })
        let messages = ["Access Denied: Project p: User does not have permission", "Not found: Dataset", "no permission here"]
        var gaps: [SharedAnswers.Case] = []
        for message in messages {
            for assumed in [true, false] {
                let gap = BigQueryOps.jobsGap(DatabaseError.failed(message), region: ("`region-us`", assumed))
                gaps.append(SharedAnswers.Case(["message": message, "assumed": assumed], J.gap(gap)))
            }
        }
        SharedAnswers.check("database", "monitoring-bigquery-gaps", gaps)
    }

    func testJobsAndOverview() {
        let answers = [
            #"{"jobs": [{"jobReference": {"jobId": "job_1", "location": "EU"}, "state": "RUNNING", "user_email": "a@x.com", "configuration": {"jobType": "QUERY", "query": {"query": "SELECT 1"}}, "statistics": {"creationTime": "1700000000000", "startTime": "1700000040000"}}, {"jobReference": {"jobId": "job_2"}, "status": {"state": "PENDING"}, "configuration": {"jobType": "LOAD"}, "statistics": {"creationTime": 1700000090000}}, {"jobReference": {"jobId": "job_3"}, "state": "RUNNING", "configuration": {}, "statistics": {"creationTime": "1700000099500"}}, {"jobReference": {}}, {"state": "DONE"}]}"#,
            "{}",
        ]
        var cases: [SharedAnswers.Case] = []
        for text in answers {
            let object = MonitoringJSON.parse(text) as? [String: Any] ?? [:]
            for own in [["job_2"], []] {
                let listed = BigQueryOps.jobs(object, now: Date(timeIntervalSince1970: 1_700_000_100), own: Set(own))
                for everyone in [true, false] {
                    for (project, location, datasets) in [("shop-1", "", 3), ("shop-2", "europe-west1", nil)] as [(String, String, Int?)] {
                        let overview = BigQueryOps.overview(project: project, location: location, datasets: datasets, jobs: listed.jobs, everyone: everyone)
                        cases.append(
                            SharedAnswers.Case(
                                [
                                    "answer": text, "own": own, "now": 1_700_000_100, "everyone": everyone, "project": project, "location": location,
                                    "datasets": datasets.map { $0 as Any } ?? NSNull(),
                                ],
                                [
                                    "jobs": listed.jobs.map(J.session), "locations": listed.locations.keys.sorted().map { [$0, listed.locations[$0]!] },
                                    "overview": J.overview(overview),
                                ]))
                    }
                }
            }
        }
        SharedAnswers.check("database", "monitoring-bigquery-jobs", cases)
        let sessions = [DatabaseActivity(id: "job_1", user: "a@x.com", database: "EU", statement: "SELECT 1"), DatabaseActivity(id: "not a job")]
        SharedAnswers.check(
            "database", "monitoring-bigquery-stops",
            sessions.map { SharedAnswers.Case(J.session($0), (BigQueryDriver.sessionStops(for: $0, kind: .bigquery) ?? []).map(J.stop)) })
    }

    func testSlowQueries() {
        let shapes = [
            J.result(
                columns: ["id", "query", "user", "calls", "total", "mean", "slot_seconds", "bytes", "billed"],
                rows: [
                    ["h1", "SELECT * FROM t WHERE a = ?", "a@x.com", "10", "50.5", "5.05", "3600", "10737418240", "10737418240"],
                    ["h2", nil, nil, nil, nil, nil, nil, nil, nil], [nil, "x", "y", "1", "1", "1", "1", "1", "1"],
                ]),
            J.result(columns: [], rows: []),
        ]
        SharedAnswers.check(
            "database", "monitoring-bigquery-slow", shapes.map { SharedAnswers.Case($0, BigQueryOps.slowQueries(J.result($0)).map(J.slow)) })
    }
}
