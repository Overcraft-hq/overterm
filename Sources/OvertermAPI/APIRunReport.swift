import Foundation

/// A run of the Runner as a report to copy (API-G8): Markdown for a pull
/// request or a note, JUnit XML for CI's test pages. Each request's
/// method, name, folder, status, time and failing tests — never a URL,
/// a header or a body — and every secret value the run could have filled
/// in masked, as the agent's summary is (`APIMCP.redact`).
@MainActor
package enum APIRunReport {
    package struct Run {
        package var title: String
        package var environment: String?
        package var entries: [APIRunner.Entry]
        /// Seconds.
        package var duration: TimeInterval
        package var note: String?

        package init(title: String, environment: String?, entries: [APIRunner.Entry], duration: TimeInterval, note: String? = nil) {
            self.title = title
            self.environment = environment
            self.entries = entries
            self.duration = duration
            self.note = note
        }

        var done: [APIRunner.Entry] { entries.filter { $0.state == .done } }
        var failed: [APIRunner.Entry] { done.filter { !$0.passed } }
        var rounds: Int { entries.map(\.iteration).max() ?? 1 }

        func label(_ entry: APIRunner.Entry) -> String {
            (rounds > 1 ? "#\(entry.iteration) " : "") + "\(entry.method.uppercased()) \(entry.name)"
        }

        func status(_ entry: APIRunner.Entry) -> String {
            switch entry.state {
            case .waiting, .running: return "not run"
            case .skipped: return "skipped"
            case .done: return entry.result?.response.map { "\($0.status)" } ?? (entry.result?.error ?? "no response")
            }
        }
    }

    package static func markdown(_ run: Run, secrets: [String]) -> String {
        // Masked before it is escaped: a secret with a `|` in it isn't found after.
        func cell(_ text: String) -> String {
            APIMCP.redact(text, secrets).replacingOccurrences(of: "|", with: "\\|", options: .literal).replacingOccurrences(of: "\n", with: " ")
        }
        let tests = run.entries.compactMap(\.result).reduce((0, 0)) { ($0.0 + $1.passed, $0.1 + $1.tests.count) }
        var line = [
            "Environment: \(run.environment ?? "none")",
            "\(run.done.count) of \(run.entries.count) requests",
            "\(run.done.count - run.failed.count) passed, \(run.failed.count) failed",
        ]
        if tests.1 > 0 { line.append("tests \(tests.0)/\(tests.1)") }
        line.append(APIResponse.formatDuration(run.duration * 1000))
        var lines = ["# Run: \(run.title)", "", line.joined(separator: " · ")]
        if let note = run.note { lines += ["", "_\(note)._"] }
        lines += ["", "| | Request | Folder | Status | Time | Tests |", "|---|---|---|---|---|---|"]
        for entry in run.entries {
            let mark = entry.state == .done ? (entry.passed ? "✓" : "✗") : "·"
            let time = entry.result?.response.map { APIResponse.formatDuration($0.duration) } ?? ""
            let checks = entry.result.map { $0.tests.isEmpty ? "" : "\($0.passed)/\($0.tests.count)" } ?? ""
            lines.append("| \(mark) | \(cell(run.label(entry))) | \(cell(entry.folder)) | \(cell(run.status(entry))) | \(time) | \(checks) |")
        }
        if !run.failed.isEmpty {
            lines += ["", "## Failures", ""]
            for entry in run.failed {
                lines.append("- \(run.label(entry)) — \(run.status(entry))")
                for test in entry.result?.tests ?? [] where !test.passed {
                    lines.append("  - \(test.name)\(test.error.map { " — \($0)" } ?? "")")
                }
            }
        }
        return APIMCP.redact(lines.joined(separator: "\n") + "\n", secrets)
    }

    package static func junit(_ run: Run, secrets: [String]) -> String {
        func escape(_ text: String) -> String {
            APIMCP.redact(text, secrets).replacingOccurrences(of: "&", with: "&amp;", options: .literal).replacingOccurrences(of: "<", with: "&lt;", options: .literal).replacingOccurrences(
                of: ">", with: "&gt;", options: .literal
            )
            .replacingOccurrences(of: "\"", with: "&quot;", options: .literal).replacingOccurrences(of: "'", with: "&apos;", options: .literal)
        }
        func seconds(_ value: Double) -> String { String(format: "%.3f", value) }
        let skipped = run.entries.count - run.done.count
        let header =
            "tests=\"\(run.entries.count)\" failures=\"\(run.failed.count)\" errors=\"0\" skipped=\"\(skipped)\" time=\"\(seconds(run.duration))\""
        var lines = [
            #"<?xml version="1.0" encoding="UTF-8"?>"#, "<testsuites name=\"\(escape(run.title))\" \(header)>",
            "  <testsuite name=\"\(escape(run.title))\" \(header)>",
        ]
        if let environment = run.environment {
            lines += ["    <properties>", "      <property name=\"environment\" value=\"\(escape(environment))\"/>", "    </properties>"]
        }
        for entry in run.entries {
            let time = seconds((entry.result?.response?.duration ?? 0) / 1000)
            let open = "    <testcase classname=\"\(escape(entry.folder.isEmpty ? run.title : entry.folder))\" name=\"\(escape(run.label(entry)))\" time=\"\(time)\""
            switch entry.state {
            case .done where entry.passed:
                lines.append(open + "/>")
            case .done:
                let failing = (entry.result?.tests ?? []).filter { !$0.passed }
                let message = entry.result?.error ?? (failing.isEmpty ? "status \(run.status(entry))" : "\(failing.count) failed")
                let detail = failing.map { "\($0.name)\($0.error.map { " — \($0)" } ?? "")" }.joined(separator: "\n")
                lines += [open + ">", "      <failure message=\"\(escape(message))\">\(escape(detail))</failure>", "    </testcase>"]
            default:
                lines += [open + ">", "      <skipped message=\"\(escape(run.status(entry)))\"/>", "    </testcase>"]
            }
        }
        lines += ["  </testsuite>", "</testsuites>"]
        return APIMCP.redact(lines.joined(separator: "\n") + "\n", secrets)
    }
}

extension APIRunner {
    /// The run going on, or the last, as a report's input.
    package var report: APIRunReport.Run {
        APIRunReport.Run(title: title, environment: environment, entries: entries, duration: duration, note: endNote)
    }
}
