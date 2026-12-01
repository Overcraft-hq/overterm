import Foundation
import XCTest

@testable import OvertermCore
@testable import OvertermKubernetes

/// A CronJob's Runs tab (K8S-N12): its schedule read as robfig/cron reads
/// it and its next run found in its zone; its Jobs as runs by owner uid,
/// newest first, each one's outcome from its conditions; K503 when its
/// newest finished runs failed — in a detail's tree and a namespace's
/// report, only from a list read whole; then against `FakeKubeAPI` on a
/// socket of the test's own: one bounded GET of the namespace's Jobs. GETs only.
@MainActor
final class KubeCronJobRunsTests: XCTestCase {
    nonisolated(unsafe) private var api: FakeKubeAPI?

    override func tearDown() {
        if let api {
            XCTAssertEqual(api.requests.filter { $0.method != "GET" }, [], "only GETs")
            XCTAssertFalse(api.requests.contains { $0.query["watch"] != nil }, "no watch")
            api.stop()
        }
    }

    private static func utc(_ text: String) -> Date { KubeTime.date(text)! }
    private static let utcZone = TimeZone(identifier: "UTC")!

    // MARK: The schedule

    func testScheduleReadsCronsFields() throws {
        let nightly = try XCTUnwrap(KubeCronSchedule.parse("0 3 * * *"))
        XCTAssertEqual(nightly.next(after: Self.utc("2026-12-01T10:15:30Z"), in: Self.utcZone), Self.utc("2026-12-02T03:00:00Z"))
        XCTAssertEqual(nightly.next(after: Self.utc("2026-12-01T02:59:59Z"), in: Self.utcZone), Self.utc("2026-12-01T03:00:00Z"))
        // Never the minute it is now: the next one.
        XCTAssertEqual(nightly.next(after: Self.utc("2026-12-01T03:00:00Z"), in: Self.utcZone), Self.utc("2026-12-02T03:00:00Z"))

        let steps = try XCTUnwrap(KubeCronSchedule.parse("*/15 9-17 * * MON-FRI"))
        // 2026-12-05 is a Saturday: Monday 09:00.
        XCTAssertEqual(steps.next(after: Self.utc("2026-12-04T17:50:00Z"), in: Self.utcZone), Self.utc("2026-12-07T09:00:00Z"))
        XCTAssertEqual(steps.next(after: Self.utc("2026-12-07T09:01:00Z"), in: Self.utcZone), Self.utc("2026-12-07T09:15:00Z"))

        XCTAssertEqual(KubeCronSchedule.parse("@hourly")?.next(after: Self.utc("2026-12-01T10:15:00Z"), in: Self.utcZone), Self.utc("2026-12-01T11:00:00Z"))
        XCTAssertEqual(KubeCronSchedule.parse("@weekly")?.next(after: Self.utc("2026-12-01T10:15:00Z"), in: Self.utcZone), Self.utc("2026-12-06T00:00:00Z"))
        XCTAssertEqual(KubeCronSchedule.parse("30 1 1 jan,jul *")?.next(after: Self.utc("2026-12-01T00:00:00Z"), in: Self.utcZone), Self.utc("2027-01-01T01:30:00Z"))
        // `N/step` is N to the end.
        XCTAssertEqual(KubeCronSchedule.parse("5/20 * * * *")?.minutes, [5, 25, 45])
        // 7 is Sunday.
        XCTAssertEqual(KubeCronSchedule.parse("0 0 * * 7")?.weekdays, [0])
    }

    /// Day of month and day of week both restricted: either one; one of them `*`: both.
    func testDaysAreEitherWhenBothAreRestricted() throws {
        let either = try XCTUnwrap(KubeCronSchedule.parse("0 0 13 * FRI"))
        // 2026-12-04 is a Friday, before the 13th.
        XCTAssertEqual(either.next(after: Self.utc("2026-12-01T00:00:00Z"), in: Self.utcZone), Self.utc("2026-12-04T00:00:00Z"))
        XCTAssertFalse(try XCTUnwrap(KubeCronSchedule.parse("0 0 */2 * FRI")).daysStar, "a step over 1 is no star")
        XCTAssertTrue(try XCTUnwrap(KubeCronSchedule.parse("0 0 */1 * FRI")).daysStar, "a step of 1 is")
        let starred = try XCTUnwrap(KubeCronSchedule.parse("0 0 * * FRI"))
        XCTAssertEqual(starred.next(after: Self.utc("2026-12-01T00:00:00Z"), in: Self.utcZone), Self.utc("2026-12-04T00:00:00Z"))
    }

    func testZonesAndWhatCantBeRead() throws {
        // Istanbul is UTC+3 all year.
        let istanbul = TimeZone(identifier: "Europe/Istanbul")!
        XCTAssertEqual(KubeCronSchedule.parse("0 3 * * *")?.next(after: Self.utc("2026-12-01T10:00:00Z"), in: istanbul), Self.utc("2026-12-02T00:00:00Z"))
        let prefixed = try XCTUnwrap(KubeCronSchedule.parse("CRON_TZ=Europe/Istanbul 0 3 * * *"))
        XCTAssertEqual(prefixed.zone, "Europe/Istanbul")
        XCTAssertEqual(prefixed.next(after: Self.utc("2026-12-01T10:00:00Z"), in: Self.utcZone), Self.utc("2026-12-02T00:00:00Z"))
        for text in ["", "@every 1h", "* * * *", "61 * * * *", "0 0 * * MOO", "5-1 * * * *", "*/0 * * * *"] {
            XCTAssertNil(KubeCronSchedule.parse(text), text)
        }
        // February 30th never comes.
        XCTAssertNil(KubeCronSchedule.parse("0 0 30 2 *")?.next(after: Self.utc("2026-12-01T00:00:00Z"), in: Self.utcZone))
    }

    func testNextOfACronJob() {
        let now = Self.utc("2026-12-01T10:15:00Z")
        XCTAssertEqual(
            KubeCronJobRuns.next(of: Self.cronJob(schedule: "0 3 * * *"), after: now), .at(Self.utc("2026-12-02T03:00:00Z"), zone: "UTC", assumed: true))
        XCTAssertEqual(
            KubeCronJobRuns.next(of: Self.cronJob(schedule: "0 3 * * *", timeZone: "Europe/Istanbul"), after: now),
            .at(Self.utc("2026-12-02T00:00:00Z"), zone: "Europe/Istanbul", assumed: false))
        XCTAssertEqual(KubeCronJobRuns.next(of: Self.cronJob(schedule: "0 3 * * *", suspend: true), after: now), .suspended)
        XCTAssertEqual(KubeCronJobRuns.next(of: Self.cronJob(schedule: "@every 5m"), after: now), .unreadable("@every 5m"))
        XCTAssertTrue(KubeCronJobRuns.kept(Self.cronJob(schedule: "0 3 * * *")) == (3, 1))
    }

    // MARK: Runs

    private static func cronJob(schedule: String, timeZone: String? = nil, suspend: Bool = false, uid: String = "cj-uid") -> [String: Any] {
        var spec: [String: Any] = ["schedule": schedule]
        if let timeZone { spec["timeZone"] = timeZone }
        if suspend { spec["suspend"] = true }
        return [
            "apiVersion": "batch/v1", "kind": "CronJob", "metadata": ["name": "nightly", "namespace": "shop", "uid": uid] as [String: Any], "spec": spec,
        ]
    }

    private static func job(
        _ name: String, owner: String = "cj-uid", scheduled: String, outcome: String?, reason: String? = nil, started: String? = nil,
        ended: String? = nil, failedPods: Int = 0
    ) -> [String: Any] {
        var status: [String: Any] = [:]
        if let started { status["startTime"] = started }
        if failedPods > 0 { status["failed"] = failedPods }
        if let outcome {
            var condition: [String: Any] = ["type": outcome, "status": "True"]
            if let reason { condition["reason"] = reason }
            if let ended { condition["lastTransitionTime"] = ended }
            status["conditions"] = [condition]
            if outcome == "Complete", let ended { status["completionTime"] = ended }
        } else {
            status["active"] = 1
        }
        return [
            "metadata": [
                "name": name, "namespace": "shop", "creationTimestamp": scheduled,
                "annotations": [KubeCronJobRun.scheduledAnnotation: scheduled],
                "ownerReferences": [["apiVersion": "batch/v1", "kind": "CronJob", "name": "nightly", "uid": owner, "controller": true]],
            ] as [String: Any],
            "status": status,
        ]
    }

    private static let jobs: [[String: Any]] = [
        job("nightly-1", scheduled: "2026-11-28T03:00:00Z", outcome: "Complete", started: "2026-11-28T03:00:01Z", ended: "2026-11-28T03:00:43Z"),
        job(
            "nightly-3", scheduled: "2026-11-30T03:00:00Z", outcome: "Failed", reason: "BackoffLimitExceeded", started: "2026-11-30T03:00:01Z",
            ended: "2026-11-30T03:02:01Z", failedPods: 7),
        job("nightly-2", scheduled: "2026-11-29T03:00:00Z", outcome: "Failed", reason: "DeadlineExceeded", started: "2026-11-29T03:00:01Z"),
        job("nightly-4", scheduled: "2026-12-01T03:00:00Z", outcome: nil, started: "2026-12-01T03:00:02Z"),
        job("someone-else", owner: "other-uid", scheduled: "2026-12-01T04:00:00Z", outcome: "Failed"),
    ]

    func testRunsAreItsJobsNewestFirst() {
        let runs = KubeCronJobRuns.runs(of: Self.cronJob(schedule: "0 3 * * *"), jobs: Self.jobs)
        XCTAssertEqual(runs.map(\.name), ["nightly-4", "nightly-3", "nightly-2", "nightly-1"], "by owner uid, newest first")
        XCTAssertEqual(runs.map(\.outcome), [.running, .failed("BackoffLimitExceeded"), .failed("DeadlineExceeded"), .succeeded])
        XCTAssertEqual(runs[1].duration(now: Date()), 120)
        XCTAssertEqual(runs[3].duration(now: Date()), 42)
        XCTAssertEqual(runs[0].duration(now: Self.utc("2026-12-01T03:01:02Z")), 60, "running: to now")
        XCTAssertEqual(runs[1].pods, "7 failed")
        XCTAssertEqual(runs[1].outcome.word, "Failed: BackoffLimitExceeded")
        XCTAssertEqual(KubeCronJobRuns.runs(of: Self.cronJob(schedule: "0 3 * * *", uid: ""), jobs: Self.jobs), [], "no uid, no owner")
    }

    func testTheFindingSaysItsLatestRunsFailed() throws {
        let cronJob = Self.cronJob(schedule: "0 3 * * *")
        let runs = KubeCronJobRuns.runs(of: cronJob, jobs: Self.jobs)
        XCTAssertEqual(KubeCronJobRuns.failingStreak(runs), 2, "the running one passed over")
        let finding = try XCTUnwrap(KubeCronJobRuns.finding(cronJob, runs: runs))
        XCTAssertEqual(finding.check.code, "K503")
        XCTAssertEqual(finding.severity, .error)
        XCTAssertEqual(finding.subject.said, "cronjob/nightly")
        XCTAssertEqual(finding.sentence, "its last 2 runs failed; the latest, job/nightly-3: BackoffLimitExceeded")
        let one = KubeCronJobRuns.finding(cronJob, runs: Array(runs.prefix(2)))
        XCTAssertEqual(one?.sentence, "its last run, job/nightly-3, failed: BackoffLimitExceeded")
        // Its newest finished run succeeded: nothing to say.
        let fine = [Self.job("nightly-5", scheduled: "2026-12-01T05:00:00Z", outcome: "Complete")] + Self.jobs
        XCTAssertNil(KubeCronJobRuns.finding(cronJob, runs: KubeCronJobRuns.runs(of: cronJob, jobs: fine)))
    }

    func testTreeAndReportSayK503OnlyFromAWholeList() throws {
        let cronJob = Self.cronJob(schedule: "0 3 * * *")
        let root = try JSONSerialization.data(withJSONObject: cronJob)
        let read = KubeTree.Read(what: .jobs, namespace: "shop")
        func list(more: Bool) -> Data {
            var metadata: [String: Any] = [:]
            if more { metadata["continue"] = "next" }
            return try! JSONSerialization.data(withJSONObject: ["kind": "JobList", "metadata": metadata, "items": Self.jobs])
        }
        var whole = KubeTreeRead(root: root)
        whole.add(read, body: list(more: false))
        XCTAssertEqual(KubeHealth.related(.cronJob, read: whole).map(\.check), [.cronJobFailing])
        var cut = KubeTreeRead(root: root)
        cut.add(read, body: list(more: true))
        XCTAssertEqual(KubeHealth.related(.cronJob, read: cut), [], "a list cut short may have missed its newest run")

        var lists = KubeHealth.Lists()
        lists.add(
            KubeHealth.reads.first { $0.fullName == "cronjobs.batch" }!, kind: "CronJob", apiVersion: "batch/v1",
            body: try JSONSerialization.data(withJSONObject: ["items": [cronJob]]), place: "shop")
        lists.add(
            KubeHealth.reads.first { $0.fullName == "jobs.batch" }!, kind: "Job", apiVersion: "batch/v1",
            body: try JSONSerialization.data(withJSONObject: ["items": Self.jobs]), place: "shop")
        let report = KubeHealth.report(lists)
        XCTAssertEqual(report.findings.filter { $0.check == .cronJobFailing }.map(\.subject.said), ["cronjob/nightly"])
        XCTAssertTrue(KubeHealth.ran(lists).contains(.cronJobFailing))
    }

    func testOnlyACronJobHasRuns() {
        let cronJob = KubeObjectRef(context: "fake-dev", kind: .cronJobs, namespace: "shop", name: "nightly")
        XCTAssertTrue(cronJob.isCronJob)
        XCTAssertEqual(KubeDetailTab.tabs(for: cronJob), [.overview, .runs, .yaml, .events])
        XCTAssertFalse(KubeDetailTab.tabs(for: KubeObjectRef(context: "fake-dev", kind: .jobs, namespace: "shop", name: "nightly-1")).contains(.runs))
    }

    // MARK: Against the fake

    func testTheSessionReadsTheNamespacesJobsOnce() async throws {
        let socket = "/tmp/otcj-\(UInt32.random(in: 0...UInt32.max)).sock"
        let api = FakeKubeAPI(socket: socket)
        try api.start()
        self.api = api
        api.addNamespace("shop")
        let client = KubeClient(KubeSocketConnection(socket: socket, context: "fake-dev"))
        api.add("cronjobs.batch", "nightly", namespace: "shop", fields: ["spec": ["schedule": "*/5 * * * *"]])
        let uid = try XCTUnwrap(api.uid("cronjobs.batch", "nightly", namespace: "shop"))
        let owner: [[String: Any]] = [["apiVersion": "batch/v1", "kind": "CronJob", "name": "nightly", "uid": uid, "controller": true]]
        let now = Date()
        api.add(
            "jobs.batch", "nightly-a", namespace: "shop", annotations: [KubeCronJobRun.scheduledAnnotation: FakeKubeAPI.time(now.addingTimeInterval(-600))],
            created: now.addingTimeInterval(-600),
            fields: [
                "metadata": ["ownerReferences": owner],
                "status": ["succeeded": 1, "conditions": [["type": "Complete", "status": "True"]]],
            ])
        api.add(
            "jobs.batch", "nightly-b", namespace: "shop", annotations: [KubeCronJobRun.scheduledAnnotation: FakeKubeAPI.time(now.addingTimeInterval(-300))],
            created: now.addingTimeInterval(-300),
            fields: [
                "metadata": ["ownerReferences": owner],
                "status": ["failed": 2, "conditions": [["type": "Failed", "status": "True", "reason": "BackoffLimitExceeded"]]],
            ])
        api.add("jobs.batch", "unrelated", namespace: "shop", fields: ["status": ["succeeded": 1]])
        let ref = KubeObjectRef(context: "fake-dev", kind: .cronJobs, namespace: "shop", name: "nightly")
        let object = try await client.object(.cronJobs, namespace: "shop", name: "nightly")
        api.forgetRequests()
        let session = KubeCronJobRunsSession(ref: ref, client: client, discovery: nil)
        session.load(object)
        session.load(object)
        let deadline = Date().addingTimeInterval(5)
        while session.state != .loaded, Date() < deadline { try await Task.sleep(for: .milliseconds(10)) }
        XCTAssertEqual(session.state, .loaded)
        XCTAssertEqual(session.runs.map(\.name), ["nightly-b", "nightly-a"])
        XCTAssertEqual(session.finding?.sentence, "its last run, job/nightly-b, failed: BackoffLimitExceeded")
        XCTAssertEqual(session.notes, [])
        guard case .at? = session.next else { return XCTFail("its next run: \(String(describing: session.next))") }
        let lists = api.requests.filter { $0.path == "/apis/batch/v1/namespaces/shop/jobs" }
        XCTAssertEqual(lists.count, 1, "one list, asked once: \(api.requests.map(\.path))")
        XCTAssertEqual(lists.first?.query["limit"], String(KubeTree.listLimit), "bounded")
        XCTAssertEqual(api.requests.count, 1, "nothing else")
        session.cancel()
        XCTAssertEqual(session.runs, [])
    }
}
