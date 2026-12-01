import Foundation

/// A CronJob's schedule as its controller reads it (robfig/cron's standard
/// parser): five fields — minute, hour, day of month, month, day of week —
/// each `*`, `?`, a number or name, a range, a list, a step; or a
/// descriptor (`@hourly`, `@daily`…); an optional `CRON_TZ=` / `TZ=`
/// prefix. `next` is the first minute after a time it fires at. Pure.
package struct KubeCronSchedule: Equatable, Sendable {
    package var minutes: Set<Int>
    package var hours: Set<Int>
    package var days: Set<Int>
    package var months: Set<Int>
    /// 0 is Sunday.
    package var weekdays: Set<Int>
    /// Day of month or of week written `*` (or `?`): then both must match;
    /// both restricted, either one does — as cron has it.
    package var daysStar: Bool
    package var weekdaysStar: Bool
    /// The zone a prefix names; nil when the schedule has none.
    package var zone: String?

    private static let descriptors: [String: String] = [
        "@yearly": "0 0 1 1 *", "@annually": "0 0 1 1 *", "@monthly": "0 0 1 * *", "@weekly": "0 0 * * 0", "@daily": "0 0 * * *",
        "@midnight": "0 0 * * *", "@hourly": "0 * * * *",
    ]
    private static let monthNames = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"]
    private static let dayNames = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"]

    /// The schedule written; nil for one this can't read (`@every`, a typo).
    package static func parse(_ text: String) -> KubeCronSchedule? {
        var text = text.trimmingCharacters(in: .whitespaces)
        var zone: String?
        for prefix in ["CRON_TZ=", "TZ="] where text.hasPrefix(prefix) {
            let rest = text.dropFirst(prefix.count)
            guard let space = rest.firstIndex(of: " ") else { return nil }
            zone = String(rest[..<space])
            text = rest[space...].trimmingCharacters(in: .whitespaces)
        }
        if text.hasPrefix("@") {
            guard let expanded = descriptors[text.lowercased()] else { return nil }
            text = expanded
        }
        let fields = text.split(whereSeparator: { $0 == " " || $0 == "\t" }).map(String.init)
        guard fields.count == 5,
            let minutes = field(fields[0], 0, 59, names: []),
            let hours = field(fields[1], 0, 23, names: []),
            let days = field(fields[2], 1, 31, names: []),
            let months = field(fields[3], 1, 12, names: monthNames, firstName: 1),
            let weekdays = field(fields[4], 0, 7, names: dayNames, firstName: 0)
        else { return nil }
        // 7 is Sunday too.
        var week = weekdays.values
        if week.remove(7) != nil { week.insert(0) }
        return KubeCronSchedule(
            minutes: minutes.values, hours: hours.values, days: days.values, months: months.values, weekdays: week, daysStar: days.star,
            weekdaysStar: weekdays.star, zone: zone)
    }

    /// One field: its values, and whether it was `*` (a step over 1 isn't).
    private static func field(_ text: String, _ low: Int, _ high: Int, names: [String], firstName: Int = 0) -> (values: Set<Int>, star: Bool)? {
        var values: Set<Int> = []
        var star = false
        for part in text.split(separator: ",", omittingEmptySubsequences: false) {
            let pieces = part.split(separator: "/", omittingEmptySubsequences: false)
            guard pieces.count <= 2 else { return nil }
            var step = 1
            if pieces.count == 2 {
                guard let parsed = Int(pieces[1]), parsed > 0 else { return nil }
                step = parsed
            }
            let range = String(pieces[0])
            var start: Int
            var end: Int
            if range == "*" || range == "?" {
                (start, end) = (low, high)
                if step == 1 { star = true }
            } else {
                let bounds = range.split(separator: "-", omittingEmptySubsequences: false)
                guard bounds.count <= 2, let first = value(String(bounds[0]), names: names, firstName: firstName) else { return nil }
                start = first
                if bounds.count == 2 {
                    guard let last = value(String(bounds[1]), names: names, firstName: firstName) else { return nil }
                    end = last
                } else {
                    // `N/step` is N to the end, by step.
                    end = pieces.count == 2 ? high : first
                }
            }
            guard start >= low, end <= high, start <= end else { return nil }
            values.formUnion(stride(from: start, through: end, by: step))
        }
        return values.isEmpty ? nil : (values, star)
    }

    private static func value(_ text: String, names: [String], firstName: Int) -> Int? {
        if let number = Int(text) { return number }
        return names.firstIndex(of: text.lowercased()).map { $0 + firstName }
    }

    /// The first minute after `date` it fires at, in `zone` (the schedule's
    /// own prefix first); nil when none comes within five years (`0 0 30 2 *`).
    package func next(after date: Date, in zone: TimeZone) -> Date? {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = self.zone.flatMap(TimeZone.init(identifier:)) ?? zone
        guard var time = calendar.dateInterval(of: .minute, for: date)?.end else { return nil }
        let limit = date.addingTimeInterval(5 * 366 * 86400)
        // Each step skips a whole month, day, hour or minute that can't match.
        while time <= limit {
            let parts = calendar.dateComponents([.month, .day, .hour, .minute, .weekday], from: time)
            guard let month = parts.month, let day = parts.day, let hour = parts.hour, let minute = parts.minute, let weekday = parts.weekday else {
                return nil
            }
            let unit: Calendar.Component
            if !months.contains(month) {
                unit = .month
            } else if !matchesDay(day, weekday: weekday - 1) {
                unit = .day
            } else if !hours.contains(hour) {
                unit = .hour
            } else if !minutes.contains(minute) {
                unit = .minute
            } else {
                return time
            }
            guard let next = calendar.dateInterval(of: unit, for: time)?.end, next > time else { return nil }
            time = next
        }
        return nil
    }

    private func matchesDay(_ day: Int, weekday: Int) -> Bool {
        let dom = days.contains(day)
        let dow = weekdays.contains(weekday)
        return daysStar || weekdaysStar ? dom && dow : dom || dow
    }
}

/// One run of a CronJob: a Job it owns, as its GET (or a list's item)
/// says it. Pure.
package struct KubeCronJobRun: Equatable, Sendable, Identifiable {
    package enum Outcome: Equatable, Sendable {
        case running
        case succeeded
        /// Its Failed condition's reason (`BackoffLimitExceeded`,
        /// `DeadlineExceeded`), "" when it gives none.
        case failed(String)
        /// The Job itself suspended.
        case suspended

        package var word: String {
            switch self {
            case .running: "Running"
            case .succeeded: "Succeeded"
            case .failed(let reason): reason.isEmpty ? "Failed" : "Failed: \(reason)"
            case .suspended: "Suspended"
            }
        }
    }

    package var name: String
    package var namespace: String
    /// When the controller meant it to run (its scheduled-timestamp annotation).
    package var scheduled: Date?
    package var created: Date?
    package var started: Date?
    /// Completed, or failed: when it ended.
    package var finished: Date?
    package var outcome: Outcome
    package var activePods: Int
    package var succeededPods: Int
    package var failedPods: Int

    package var id: String { name }
    /// When it is placed: scheduled, else made, else started.
    package var time: Date? { scheduled ?? created ?? started }
    package var isFinished: Bool {
        switch outcome {
        case .succeeded, .failed: true
        default: false
        }
    }
    package var isFailed: Bool {
        if case .failed = outcome { return true }
        return false
    }

    /// How long it ran: to its end, or to `now` while it runs.
    package func duration(now: Date) -> TimeInterval? {
        guard let started else { return nil }
        return max(0, (finished ?? now).timeIntervalSince(started))
    }

    /// `1 failed`, `2 succeeded`, `1 active`; "" for none.
    package var pods: String {
        [(activePods, "active"), (succeededPods, "succeeded"), (failedPods, "failed")].filter { $0.0 > 0 }.map { "\($0.0) \($0.1)" }
            .joined(separator: ", ")
    }

    package static let scheduledAnnotation = "batch.kubernetes.io/cronjob-scheduled-timestamp"

    /// A Job object as a run.
    package static func of(_ job: [String: Any]) -> KubeCronJobRun {
        let metadata = job["metadata"] as? [String: Any] ?? [:]
        let spec = job["spec"] as? [String: Any] ?? [:]
        let status = job["status"] as? [String: Any] ?? [:]
        let conditions = (status["conditions"] as? [[String: Any]] ?? []).filter { $0["status"] as? String == "True" }
        func condition(_ type: String) -> [String: Any]? { conditions.first { $0["type"] as? String == type } }
        let outcome: Outcome
        var finished = (status["completionTime"] as? String).flatMap(KubeTime.date)
        if let failed = condition("Failed") ?? condition("FailureTarget") {
            outcome = .failed(failed["reason"] as? String ?? "")
            finished = finished ?? (failed["lastTransitionTime"] as? String).flatMap(KubeTime.date)
        } else if condition("Complete") != nil || condition("SuccessCriteriaMet") != nil {
            outcome = .succeeded
        } else if spec["suspend"] as? Bool == true {
            outcome = .suspended
        } else {
            outcome = .running
        }
        let annotations = metadata["annotations"] as? [String: Any] ?? [:]
        return KubeCronJobRun(
            name: metadata["name"] as? String ?? "", namespace: metadata["namespace"] as? String ?? "",
            scheduled: (annotations[scheduledAnnotation] as? String).flatMap(KubeTime.date),
            created: (metadata["creationTimestamp"] as? String).flatMap(KubeTime.date), started: (status["startTime"] as? String).flatMap(KubeTime.date),
            finished: finished, outcome: outcome, activePods: KubeRollout.int(status["active"]) ?? 0,
            succeededPods: KubeRollout.int(status["succeeded"]) ?? 0, failedPods: KubeRollout.int(status["failed"]) ?? 0)
    }
}

/// What a CronJob's Runs tab and its health say: its Jobs as runs, newest
/// first, when it runs next, and whether its latest runs failed. Pure.
package enum KubeCronJobRuns {
    /// The Jobs `cronJob` owns (by its uid), as runs, newest first.
    package static func runs(of cronJob: [String: Any], jobs: [[String: Any]]) -> [KubeCronJobRun] {
        let uid = (cronJob["metadata"] as? [String: Any])?["uid"] as? String ?? ""
        guard !uid.isEmpty else { return [] }
        return jobs.filter { KubeTree.owners(of: $0).contains(uid) }.map(KubeCronJobRun.of).sorted { a, b in
            switch (a.time, b.time) {
            case (let x?, let y?) where x != y: x > y
            case (.some, nil): true
            case (nil, .some): false
            default: a.name > b.name
            }
        }
    }

    /// How many of the newest finished runs failed in a row — a running
    /// one is passed over, not counted.
    package static func failingStreak(_ runs: [KubeCronJobRun]) -> Int {
        var count = 0
        for run in runs where run.isFinished {
            guard run.isFailed else { break }
            count += 1
        }
        return count
    }

    /// K503: its newest finished run failed — how many in a row, the
    /// latest's name and reason.
    package static func finding(_ cronJob: [String: Any], runs: [KubeCronJobRun]) -> KubeHealth.Finding? {
        let streak = failingStreak(runs)
        guard streak > 0, let latest = runs.first(where: \.isFinished) else { return nil }
        let metadata = cronJob["metadata"] as? [String: Any] ?? [:]
        let subject = KubeHealth.Subject(
            apiVersion: cronJob["apiVersion"] as? String ?? "batch/v1", kind: cronJob["kind"] as? String ?? "CronJob",
            namespace: metadata["namespace"] as? String, name: metadata["name"] as? String ?? "")
        let reason: String
        if case .failed(let why) = latest.outcome, !why.isEmpty { reason = ": \(why)" } else { reason = "" }
        let sentence =
            streak == 1
            ? "its last run, job/\(latest.name), failed\(reason)"
            : "its last \(streak) runs failed; the latest, job/\(latest.name)\(reason)"
        return KubeHealth.Finding(check: .cronJobFailing, subject: subject, sentence: sentence)
    }

    /// What a CronJob says of when it runs next.
    package enum Next: Equatable, Sendable {
        /// In `zone` (an identifier); `assumed`: none named, the
        /// controller's own taken to be UTC.
        case at(Date, zone: String, assumed: Bool)
        case suspended
        /// A schedule this can't read: said as it is written.
        case unreadable(String)
        case never
    }

    /// When `cronJob` runs next after `now`: its `spec.timeZone`, a
    /// prefix's, else the controller's own — UTC assumed, and said.
    package static func next(of cronJob: [String: Any], after now: Date) -> Next {
        let spec = cronJob["spec"] as? [String: Any] ?? [:]
        if spec["suspend"] as? Bool == true { return .suspended }
        let text = spec["schedule"] as? String ?? ""
        guard let schedule = KubeCronSchedule.parse(text) else { return .unreadable(text) }
        let named = (spec["timeZone"] as? String) ?? schedule.zone
        let zone = named.flatMap(TimeZone.init(identifier:))
        guard let date = schedule.next(after: now, in: zone ?? TimeZone(identifier: "UTC")!) else { return .never }
        return .at(date, zone: zone?.identifier ?? "UTC", assumed: zone == nil)
    }

    /// What it keeps: `successfulJobsHistoryLimit` and `failedJobsHistoryLimit`, as defaulted.
    package static func kept(_ cronJob: [String: Any]) -> (succeeded: Int, failed: Int) {
        let spec = cronJob["spec"] as? [String: Any] ?? [:]
        return (KubeRollout.int(spec["successfulJobsHistoryLimit"]) ?? 3, KubeRollout.int(spec["failedJobsHistoryLimit"]) ?? 1)
    }
}
