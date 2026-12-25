import Foundation
import OvertermModelKit

/// A 3D file read by the helper, `overterm-model`, in a process of its own:
/// started, listened to and ended here. One that takes too long, or whose
/// preview nobody waits for any more, is killed with what it holds.
package enum ModelFileReader {
    /// Where the helper and the CAD reader's files are: the bundle's, or a
    /// debug build's beside its own binary and in the checkout (`swift run`,
    /// the unit tests).
    package struct Tool: Sendable {
        package var executable: URL
        package var resources: URL?

        package init(executable: URL, resources: URL?) {
            self.executable = executable
            self.resources = resources
        }

        package static let bundled: Tool? = {
            let helper = Bundle.main.bundleURL.appendingPathComponent("Contents/Helpers/overterm-model")
            let built = Bundle.main.bundleURL.appendingPathComponent("OvertermModelReader")
            let resources = Bundle.main.resourceURL?.appendingPathComponent("cad", isDirectory: true)
            for url in [helper, built] where FileManager.default.isExecutableFile(atPath: url.path) { return Tool(executable: url, resources: resources) }
            return nil
        }()
    }

    /// Long enough for the largest STEP file taken on a slow Mac.
    static let seconds: Double = 180
    /// More than the largest model within the caps comes to.
    static let answerBytes = 2 << 30

    /// The model, or why not as a sentence. Ends early, with a
    /// `CancellationError`, when its task is cancelled.
    package static func read(_ url: URL, format: ModelFormat, tool: Tool? = .bundled, seconds: Double = seconds) async throws -> Model3D {
        guard let tool else { throw ModelError("This build of Overterm has no 3D reader (Contents/Helpers/overterm-model).") }
        let run = Run()
        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Model3D, Error>) in
                DispatchQueue.global(qos: .userInitiated).async { @Sendable in
                    continuation.resume(with: Result { try run.read(url, format, tool, seconds) })
                }
            }
        } onCancel: {
            run.stop(.cancelled)
        }
    }

    private final class Run: @unchecked Sendable {
        enum Stopped { case cancelled, late }
        private let lock = NSLock()
        private var pid: pid_t?
        private var stopped: Stopped?

        func stop(_ why: Stopped) {
            lock.withLock {
                guard stopped == nil else { return }
                stopped = why
                if let pid { killpg(pid, SIGKILL) }
            }
        }

        func read(_ url: URL, _ format: ModelFormat, _ tool: Tool, _ seconds: Double) throws -> Model3D {
            var ends: [Int32] = [0, 0]
            guard pipe(&ends) == 0 else { throw ModelError("The 3D reader couldn't be started.") }
            let (reading, writing) = (ends[0], ends[1])
            defer { close(reading) }
            for end in ends { _ = fcntl(end, F_SETFD, FD_CLOEXEC) }
            let quiet = open("/dev/null", O_WRONLY | O_CLOEXEC)
            defer { if quiet >= 0 { close(quiet) } }
            let arguments = [format.rawValue, url.path] + (tool.resources.map { [$0.path] } ?? [])
            // Nothing of the person's environment: it needs none.
            let started = lock.withLock { () -> Result<pid_t, POSIXError>? in
                guard stopped == nil else { return nil }
                let result = ProcessGroup.spawn(tool.executable, arguments, ["LANG": "C"], stdout: writing, stderr: quiet)
                if case .success(let new) = result { pid = new }
                return result
            }
            close(writing)
            guard let started else { throw CancellationError() }
            guard case .success(let child) = started else { throw ModelError("The 3D reader couldn't be started.") }
            let late = DispatchWorkItem { @Sendable [weak self] in self?.stop(.late) }
            DispatchQueue.global().asyncAfter(deadline: .now() + seconds, execute: late)
            defer { late.cancel() }

            var answer = Data()
            let chunk = 1 << 20
            let buffer = UnsafeMutableRawPointer.allocate(byteCount: chunk, alignment: 16)
            defer { buffer.deallocate() }
            var tooLong = false
            while true {
                let count = Darwin.read(reading, buffer, chunk)
                if count < 0, errno == EINTR { continue }
                guard count > 0 else { break }
                guard answer.count + count <= answerBytes else {
                    tooLong = true
                    killpg(child, SIGKILL)
                    break
                }
                answer.append(buffer.assumingMemoryBound(to: UInt8.self), count: count)
            }
            var raw: Int32 = 0
            while waitpid(child, &raw, 0) < 0, errno == EINTR {}
            // Reaped: its number may be another's from here.
            let why = lock.withLock { () -> Stopped? in
                pid = nil
                return stopped
            }
            switch why {
            case .cancelled: throw CancellationError()
            case .late: throw ModelError("Reading this file took more than \(Int(seconds)) seconds, so it was stopped.")
            case nil: break
            }
            if tooLong { throw ModelError("This model is too large to show here.") }
            let (signal, code) = (raw & 0x7F, raw >> 8 & 0xFF)
            if signal == SIGXCPU { throw ModelError("Reading this file took too long, so it was stopped.") }
            if signal == 0, code == 2, !answer.isEmpty { throw ModelError(String(String(decoding: answer, as: UTF8.self).prefix(400))) }
            guard signal == 0, code == 0 else { throw ModelError("The 3D reader gave up on this \(format.name) file: it is damaged, or holds something it can't read.") }
            return try ModelWire.decode(answer)
        }
    }
}
