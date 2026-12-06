import Foundation

/// A container's health checks as the engine keeps them (DOCK-G9): the
/// last few, newest first, each with its exit code and its output masked
/// as an agent's would be; how many failed in a row; how often it was
/// restarted. Pure.
package enum DockerHealthHistory {
    package struct Row: Equatable, Sendable {
        /// The check's start, as the engine wrote it (ISO 8601).
        package var start: String
        package var exitCode: Int?
        /// Its output's first line, the env's secrets and every URL's
        /// password out, cut to `outputLimit`.
        package var output: String

        package var passed: Bool { exitCode == 0 }
        /// `exit 1 — connection refused`.
        package var result: String {
            [exitCode.map { "exit \($0)" } ?? "no exit code", output.isEmpty ? nil : output].compactMap { $0 }.joined(separator: " — ")
        }
    }

    package static let outputLimit = 200

    /// The engine's probes (it keeps five), newest first.
    package static func rows(_ health: ContainerDetail.Health?, env: [(key: String, value: String)]) -> [Row] {
        (health?.Log ?? []).reversed().map { probe in
            let output = DockerSecrets.scrub(probe.Output ?? "", env: env).trimmingCharacters(in: .whitespacesAndNewlines)
            let first = output.split(separator: "\n", maxSplits: 1, omittingEmptySubsequences: true).first.map(String.init) ?? ""
            return Row(
                start: probe.Start ?? "", exitCode: probe.ExitCode,
                output: first.count > outputLimit ? String(first.prefix(outputLimit)) + "…" : first)
        }
    }

    /// `3 checks in a row failed`, nil while none has.
    package static func streak(_ health: ContainerDetail.Health?) -> String? {
        guard let streak = health?.FailingStreak, streak > 0 else { return nil }
        return streak == 1 ? "The last check failed" : "\(streak) checks in a row failed"
    }

    /// `Restarted 4 times`, nil when it never was.
    package static func restarts(_ count: Int?) -> String? {
        guard let count, count > 0 else { return nil }
        return count == 1 ? "Restarted once" : "Restarted \(count) times"
    }
}
