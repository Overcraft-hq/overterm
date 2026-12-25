import Foundation

/// Starts Overterm again once this one is gone: a `/bin/sh` in a session of
/// its own that waits for our pid — while it is still the process it was,
/// by its start time — and then opens the bundle. Never in an isolated run.
package enum Relauncher {
    /// `$1` the pid, `$2` the app, `$3` what opens it. Two minutes at most:
    /// an Overterm that never goes is not opened twice.
    package static let script = """
        started() { LC_ALL=C /bin/ps -o lstart= -p "$1" 2>/dev/null; }
        was=$(started "$1"); n=0
        while [ -n "$was" ] && [ "$(started "$1")" = "$was" ]; do
          n=$((n+1)); [ "$n" -gt 600 ] && exit 1
          /bin/sleep 0.2
        done
        exec "$3" "$2"
        """

    package static func arguments(pid: pid_t, app: String, opener: String = "/usr/bin/open") -> [String] {
        ["-c", script, "overterm-relaunch", "\(pid)", app, opener]
    }

    @MainActor package static func launchAfterQuit() {
        guard !AppEnvironment.isIsolated else { return }
        let null = open("/dev/null", O_WRONLY)
        guard null >= 0 else { return }
        defer { close(null) }
        let kept = ProcessInfo.processInfo.environment.filter { ["HOME", "USER", "LOGNAME", "PATH", "TMPDIR", "LANG"].contains($0.key) }
        _ = ProcessGroup.spawn(
            URL(fileURLWithPath: "/bin/sh"), arguments(pid: getpid(), app: Bundle.main.bundlePath),
            OvertermRun.current.marking(kept, helper: .relaunch), directory: URL(fileURLWithPath: "/"), stdout: null, stderr: null, newSession: true)
    }
}
