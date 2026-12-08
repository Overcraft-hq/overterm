import Foundation

/// Ask Why on a build that failed (DOCK-N4): which step, its last lines of
/// output, the Dockerfile's lines around it and what it was built for — to
/// the checkout's agent. Made only once the build args are known
/// (`DockerBuildSession.secretsKnown`): a step's name and output can hold a
/// secret arg's value, and every word goes through `Secrets` first. Pure.
package enum DockerBuildBrief {
    /// The failed step's output lines an agent is shown, newest last.
    package static let outputLines = 60
    /// The Dockerfile's lines either side of the failed instruction.
    package static let around = 4

    /// Whether a build's record and what its detail read say it failed.
    package static func failed(_ build: DockerBuildRecord, progress: DockerBuildProgress, detail: DockerBuildDetail?) -> Bool {
        build.failed || detail?.status == "failed" || progress.failedStep != nil
    }

    /// The brief, or nil while the build args aren't known (`detail` nil)
    /// or nothing says it failed. `dockerfile`: the Dockerfile's text, read
    /// on this Mac when its context is here — used only when BuildKit's own
    /// excerpt (`errorSource`) is missing.
    package static func brief(
        _ build: DockerBuildRecord, progress: DockerBuildProgress, detail: DockerBuildDetail?, dockerfile: String? = nil
    ) -> DockerAgentBrief? {
        guard let detail, failed(build, progress: progress, detail: detail) else { return nil }
        let secrets = detail.secrets
        func clean(_ text: String) -> String {
            DockerSecrets.maskTokens(in: DockerSecrets.maskURLs(in: DockerSecrets.redact(text, values: secrets))).text
        }
        let step = progress.failedStep
        let stepName = step?.name ?? detail.errorStep
        var lines: [String] = ["Build \(build.name) (\(build.shortRef)) failed."]
        if let stepName { lines.append("Failed step: " + (step.map { "#\($0.number) " } ?? "") + stepName) }
        if let error = step?.error ?? detail.error, !error.isEmpty { lines.append("Error: " + error) }
        if !detail.platforms.isEmpty { lines.append("Platform: " + detail.platforms.joined(separator: ", ")) }
        if let context = detail.context { lines.append("Context: \(context)") }
        if let file = detail.dockerfile { lines.append("Dockerfile: \(file)") }
        if !detail.buildArgs.isEmpty {
            // Already masked by name (`DockerBuildDetail.parse`).
            lines.append("Build args: " + detail.buildArgs.map { "\($0.key)=\($0.value)" }.joined(separator: ", "))
        }
        if let revision = detail.revision { lines.append("Revision: \(revision)") }
        let summary = progress.summary
        if summary.steps > 0 {
            lines.append("Steps: \(summary.steps), \(summary.cached) cached, \(summary.done) done before it failed")
        }

        var parts: [AskAgentModel.Part] = []
        if let step, let output = output(of: step) {
            parts.append(AskAgentModel.Part(title: output.count == 1 ? "last output line" : "last \(output.count) output lines", text: clean(output.text)))
        }
        if let source = detail.errorSource?.trimmingCharacters(in: .newlines), !source.isEmpty {
            parts.append(AskAgentModel.Part(title: "Dockerfile lines", text: clean("Where BuildKit says it failed (the line marked >>>):\n" + source)))
        } else if let dockerfile, let instruction = stepName.flatMap(instruction(of:)), let excerpt = excerpt(dockerfile, instruction: instruction) {
            parts.append(AskAgentModel.Part(title: "Dockerfile lines", text: clean("The Dockerfile around that instruction (marked >>>):\n" + excerpt)))
        }
        let folder = detail.context.flatMap { $0.hasPrefix("/") ? $0 : nil }
        return DockerAgentBrief(
            message: "Why did this Docker build fail, and how do I fix it?", subject: clean("build \(build.name) failed" + (step.map { " at #\($0.number)" } ?? "")),
            text: clean(lines.joined(separator: "\n")), parts: parts, folder: folder)
    }

    /// Its last `outputLines` lines, as plain progress prints them; nil for none.
    package static func output(of step: DockerBuildProgress.Step) -> (count: Int, text: String)? {
        let kept = step.log.suffix(outputLines)
        guard !kept.isEmpty else { return nil }
        let head = kept.count < step.log.count ? "… earlier lines left out\n" : ""
        return (kept.count, head + kept.map(\.text).joined(separator: "\n"))
    }

    /// `[builder 3/7] RUN npm ci` → `RUN npm ci`; BuildKit's internal steps
    /// (`[internal] load metadata …`) name no instruction.
    package static func instruction(of step: String) -> String? {
        var text = Substring(step.trimmingCharacters(in: .whitespaces))
        if text.hasPrefix("[") {
            guard let close = text.firstIndex(of: "]") else { return nil }
            let inside = text[text.index(after: text.startIndex)..<close]
            if inside == "internal" || inside == "auth" { return nil }
            text = text[text.index(after: close)...].drop { $0 == " " }
        }
        return text.isEmpty ? nil : String(text)
    }

    /// The Dockerfile's lines around the first whose instruction is
    /// `instruction` — keyword case and runs of blanks ignored, a line
    /// continued with `\` read whole — `around` lines either side, the
    /// instruction's own marked `>>>`. Nil when no line matches.
    package static func excerpt(_ dockerfile: String, instruction: String) -> String? {
        let lines = dockerfile.components(separatedBy: "\n").map { $0.hasSuffix("\r") ? String($0.dropLast()) : $0 }
        let wanted = normalized(instruction)
        guard !wanted.isEmpty else { return nil }
        var index = 0
        while index < lines.count {
            var end = index
            var joined = lines[index]
            while joined.hasSuffix("\\"), end + 1 < lines.count {
                end += 1
                joined = String(joined.dropLast()) + " " + lines[end]
            }
            if normalized(joined) == wanted {
                let first = max(0, index - around)
                let last = min(lines.count - 1, end + around)
                return (first...last).map { number in
                    (index...end).contains(number) ? ">>> \(number + 1) | \(lines[number])" : "    \(number + 1) | \(lines[number])"
                }
                .joined(separator: "\n")
            }
            index = end + 1
        }
        return nil
    }

    /// Its words, blanks collapsed, the keyword in capitals.
    private static func normalized(_ text: String) -> String {
        let words = text.split(whereSeparator: { $0 == " " || $0 == "\t" })
        guard let keyword = words.first else { return "" }
        return ([keyword.uppercased()] + words.dropFirst().map(String.init)).joined(separator: " ")
    }
}
