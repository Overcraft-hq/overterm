import Foundation

// MARK: A pod's Files tab (K8S-G4)

/// One folder of a pod's container, listed by running Docker's listing
/// script (`DockerFiles.script`: plain `sh`, busybox and coreutils alike)
/// through `kubectl exec` — the proxy refuses exec, and Overterm reads the
/// API through it alone. `--context` and `-n` always; the container named
/// when one is picked. What kubectl said is read as a listing, a folder
/// that isn't there, an image without a shell (distroless), or kubectl's
/// own error. Pure.
package enum KubePodFolder {
    /// What a listing came to.
    package enum Answer: Equatable, Sendable {
        /// Folders first, then by name (`DockerFiles.parse`); `cut` when
        /// the output went past what is read.
        case listed([DockerFiles.Entry], cut: Bool)
        case noFolder(String)
        /// The image has no `sh`: nothing can be listed, a file can still be copied out by its path.
        case noShell
        case failed(String)
        /// `kubectl auth can-i create pods/exec` said no, or couldn't be asked.
        case refused(String)
    }

    /// How much of a listing is read: a folder of ten thousand names fits.
    package static let outputLimit = 1024 * 1024
    package static let timeout: TimeInterval = 30

    /// `kubectl exec POD [-c C] --context X -n NS [--cache-dir D] -- sh -c SCRIPT overterm-ls FOLDER`.
    package static func arguments(pod: String, container: String?, namespace: String, context: String, folder: String, cacheDirectory: String? = nil)
        -> [String]
    {
        var arguments = ["exec", pod]
        if let container, !container.isEmpty { arguments += ["-c", container] }
        arguments += ["--context", context, "-n", namespace]
        if let cacheDirectory { arguments += ["--cache-dir", cacheDirectory] }
        return arguments + ["--request-timeout=20s", "--"] + DockerFiles.command(listing: folder)
    }

    /// The command as the production question shows it, quoted for zsh —
    /// the script itself said as `…`: it is ours, and long.
    package static func said(pod: String, container: String?, namespace: String, context: String, folder: String) -> String {
        let q = KubeCommands.quoted
        var words = ["kubectl", "exec", q(pod)]
        if let container, !container.isEmpty { words += ["-c", q(container)] }
        words += ["--context", q(context), "-n", q(namespace), "--", "sh", "-c", "'…list one folder…'", "overterm-ls", q(folder)]
        return words.joined(separator: " ")
    }

    /// What kubectl's exit, stdout and stderr say.
    package static func parse(status: Int32, stdout: String, stderr: String, truncated: Bool = false) -> Answer {
        if status == 0 {
            // Cut short: its last line may be half a name.
            let whole = truncated ? String(stdout[..<(stdout.lastIndex(of: "\n") ?? stdout.startIndex)]) : stdout
            return .listed(DockerFiles.parse(whole), cut: truncated)
        }
        if let line = stderr.split(separator: "\n").first(where: { $0.hasPrefix("No such folder: ") }) {
            return .noFolder(String(line.dropFirst("No such folder: ".count)))
        }
        let lower = stderr.lowercased()
        let noShell = [
            "executable file not found", "\"sh\": stat", "exec: \"sh\"", "sh: no such file or directory", "no such file or directory: unknown",
        ]
        if noShell.contains(where: lower.contains) { return .noShell }
        let last = KubeProxyProblem.lastLine(of: stderr).map { $0.hasPrefix("error: ") ? String($0.dropFirst("error: ".count)) : $0 }
        return .failed(last ?? "kubectl exec exited (\(status)).")
    }

    /// The folder a tab opens on: the container's `workingDir`, else `/`.
    package static func start(workingDirectory: String?) -> String {
        guard let directory = workingDirectory, directory.hasPrefix("/") else { return "/" }
        return directory.count > 1 && directory.hasSuffix("/") ? String(directory.dropLast()) : directory
    }

    /// A path typed in the tab's field, made absolute against the folder shown;
    /// nil when it can't be one (empty, a control character).
    package static func path(_ typed: String, from folder: String) -> String? {
        let text = typed.trimmingCharacters(in: .whitespaces)
        guard !text.isEmpty, !text.unicodeScalars.contains(where: { CharacterSet.controlCharacters.contains($0) }) else { return nil }
        let joined = text.hasPrefix("/") ? text : DockerFiles.join(folder, text)
        var parts: [Substring] = []
        for part in joined.split(separator: "/") {
            switch part {
            case ".": continue
            case "..": _ = parts.popLast()
            default: parts.append(part)
            }
        }
        return "/" + parts.joined(separator: "/")
    }
}
