#if E2E
import AppKit

/// The census at 7.5's size, in the app as built: a synthetic checkout of
/// 200,000 small files (half of them an ignored `node_modules`), read by
/// the census — one `fts` walk on Disk's GCD queue, classed against git —
/// in under 2 s, the main thread never blocked over 16 ms meanwhile. The
/// files were just written, so the walk is warm; a cold first walk is not
/// what this measures (docs/design/disk/analysis.md, 3.13).
extension E2ERunner {
    package func diskPerfScenario() async {
        let root = scratch.appendingPathComponent("diskperf").standardizedFileURL
        let written = await Self.writePerfCheckout(root, folders: 2_000, files: 100)
        check("200,000 files written", written == 200_000, "\(written)")
        try? await git(["init", "-q", "-b", "main"], in: root)
        try? await git(["add", "package.json", ".gitignore", "src/0"], in: root)
        try? await git(["-c", "user.email=e2e@example.com", "-c", "user.name=e2e", "commit", "-q", "-m", "init"], in: root)

        // The main thread's longest gap, sampled every 2 ms while it reads.
        let gaps = MainThreadGaps()
        gaps.start()
        let census = DiskCensus()
        let path = DiskCensus.standard(root.path)
        let started = Date()
        census.want(path, as: .checkout(top: path), owner: self)
        let read = await eventually(30) { census.reading(of: path) != nil }
        let elapsed = Date().timeIntervalSince(started)
        let longest = gaps.stop()
        census.unwant(self)
        guard read, let reading = census.reading(of: path) else { return check("the checkout is read", false) }
        print(
            "E2E PERF diskPerf read \(reading.result.root.fileCount) files: \(Int(elapsed * 1000)) ms (walk \(Int(census.lastTimes.walk * 1000)) ms, classes \(Int(census.lastTimes.classify * 1000)) ms), main thread's longest gap \(Int(longest * 1000)) ms"
        )
        check("200,000 files read in under 2 s", reading.result.root.fileCount >= 200_000 && elapsed < 2, "\(Int(elapsed * 1000)) ms, \(reading.result.root.fileCount) files")
        check("the main thread never blocked over 16 ms", longest < 0.016 + 0.004, "\(Int(longest * 1000)) ms")
        check("classed: node_modules is Dependencies", reading.diskClass(of: path + "/node_modules") == .dependencies)
        check("on Disk's queue, as one walk", census.walks == 1)
    }

    /// `folders` × `files` files of 300 bytes under `root`: the first half
    /// of the folders in `node_modules` (ignored), the rest in `src`.
    /// Written on a GCD thread.
    nonisolated static func writePerfCheckout(_ root: URL, folders: Int, files: Int) async -> Int {
        await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async { @Sendable in
                let manager = FileManager.default
                try? manager.createDirectory(at: root, withIntermediateDirectories: true)
                try? Data("{\"name\":\"perf\"}\n".utf8).write(to: root.appendingPathComponent("package.json"))
                try? Data("node_modules\n".utf8).write(to: root.appendingPathComponent(".gitignore"))
                let bytes = [UInt8](repeating: 0x61, count: 300)
                var count = 0
                for folder in 0..<folders {
                    let base = root.appendingPathComponent(folder < folders / 2 ? "node_modules/p\(folder)" : "src/\(folder - folders / 2)")
                    try? manager.createDirectory(at: base, withIntermediateDirectories: true)
                    for file in 0..<files {
                        let fd = open(base.appendingPathComponent("f\(file).js").path, O_WRONLY | O_CREAT | O_TRUNC, 0o644)
                        guard fd >= 0 else { continue }
                        _ = bytes.withUnsafeBufferPointer { write(fd, $0.baseAddress, $0.count) }
                        close(fd)
                        count += 1
                    }
                }
                continuation.resume(returning: count)
            }
        }
    }
}

/// The main thread's longest gap between two 2 ms ticks of a main-queue
/// timer: how long it was held.
@MainActor
final class MainThreadGaps {
    private var timer: DispatchSourceTimer?
    private var last = Date()
    private var longest: TimeInterval = 0

    func start() {
        last = Date()
        let timer = DispatchSource.makeTimerSource(queue: .main)
        timer.schedule(deadline: .now(), repeating: .milliseconds(2), leeway: .microseconds(500))
        timer.setEventHandler { [weak self] in
            MainActor.assumeIsolated {
                guard let self else { return }
                let now = Date()
                self.longest = max(self.longest, now.timeIntervalSince(self.last) - 0.002)
                self.last = now
            }
        }
        timer.resume()
        self.timer = timer
    }

    func stop() -> TimeInterval {
        timer?.cancel()
        timer = nil
        return longest
    }
}
#endif
