import Foundation

/// A volume's snapshots (DOCK-N3): a copy made before a migration or a
/// seed — a volume of its own, labelled with whose copy it is, when, and
/// how big — and Restore…, which stops the containers using the volume,
/// puts the copy back in place of what is there, and starts them again.
/// Built on Clone's export and import; nothing kept outside the engine.
/// Pure.
package enum DockerVolumeSnapshots {
    package static let ofLabel = "overterm.snapshot.of"
    package static let atLabel = "overterm.snapshot.at"
    package static let bytesLabel = "overterm.snapshot.bytes"

    /// `pgdata-snapshot-20261208-104201`: Docker's name rules kept
    /// (`[a-zA-Z0-9][a-zA-Z0-9_.-]`), the volume's own name first.
    package static func name(for volume: String, at date: Date) -> String {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyyMMdd-HHmmss"
        let base = volume.unicodeScalars.map { CharacterSet.alphanumerics.contains($0) || "_.-".unicodeScalars.contains($0) ? Character($0) : "-" }
        return String(base) + "-snapshot-" + formatter.string(from: date)
    }

    /// What a snapshot volume carries.
    package static func labels(of volume: String, at date: Date, bytes: Int) -> [String: String] {
        [ofLabel: volume, atLabel: ISO8601DateFormatter().string(from: date), bytesLabel: String(bytes)]
    }

    package struct Snapshot: Equatable, Identifiable, Sendable {
        package var name: String
        package var of: String
        package var at: Date?
        package var bytes: Int?
        package var id: String { name }

        /// `Dec 8, 10:42 · 12.3 MB · pgdata-snapshot-…`, for a menu.
        package func title(now: Date = Date()) -> String {
            var parts: [String] = []
            if let at {
                let formatter = DateFormatter()
                formatter.locale = Locale(identifier: "en_US_POSIX")
                formatter.dateFormat = Calendar.current.isDate(at, equalTo: now, toGranularity: .year) ? "MMM d, HH:mm" : "MMM d yyyy, HH:mm"
                parts.append(formatter.string(from: at))
            }
            if let bytes { parts.append(DockerBytes.string(bytes)) }
            parts.append(name)
            return parts.joined(separator: " · ")
        }
    }

    /// The snapshot a volume is, if it is one.
    package static func snapshot(_ volume: VolumeSummary) -> Snapshot? {
        guard let labels = volume.Labels, let of = labels[ofLabel], !of.isEmpty else { return nil }
        return Snapshot(
            name: volume.Name, of: of, at: labels[atLabel].flatMap { ISO8601DateFormatter().date(from: $0) },
            bytes: labels[bytesLabel].flatMap { Int($0) })
    }

    /// `volume`'s snapshots among `volumes`, newest first.
    package static func snapshots(of volume: String, among volumes: [VolumeSummary]) -> [Snapshot] {
        volumes.compactMap(snapshot).filter { $0.of == volume }.sorted { ($0.at ?? .distantPast, $0.name) > ($1.at ?? .distantPast, $1.name) }
    }

    /// Restore's question: what is overwritten, what stops and starts again.
    package static func question(restoring snapshot: Snapshot, into volume: String, running: [String], stopped: [String]) -> (title: String, detail: String) {
        var detail = "Every file now in \(volume) is deleted and replaced with the snapshot's"
        if let at = snapshot.at {
            let formatter = DateFormatter()
            formatter.locale = Locale(identifier: "en_US_POSIX")
            formatter.dateFormat = "MMM d, HH:mm"
            detail += " from \(formatter.string(from: at))"
        }
        detail += ". Take a snapshot first to keep what is there now."
        if !running.isEmpty {
            detail += "\n\nStopped first, started again after: " + running.joined(separator: ", ") + "."
        }
        if !stopped.isEmpty { detail += "\nAlso mounting it, not running: " + stopped.joined(separator: ", ") + "." }
        return ("Restore “\(volume)” from \(snapshot.name)?", detail)
    }

    /// Why a Restore left its users stopped: the volume was emptied and
    /// the snapshot couldn't be put back, twice. Starting them on a partly
    /// emptied volume could let a database write over what is left.
    package static func partlyEmptied(_ volume: String, stopped: [String], because error: String) -> String {
        let who = stopped.isEmpty ? "Nothing was started on it" : stopped.joined(separator: ", ") + (stopped.count == 1 ? " is" : " are") + " stopped"
        return "\(who): \(volume) is partly emptied; Restore again. (\(error))"
    }

    /// Snapshot's note when the volume is in use: a database writing while
    /// it is copied may be caught mid-write.
    package static func inUseNote(_ running: [String]) -> String? {
        guard !running.isEmpty else { return nil }
        return running.joined(separator: ", ") + (running.count == 1 ? " is" : " are")
            + " running: a database writing while it is copied may be caught mid-write. Stop it first for a clean copy."
    }
}

extension DockerEngine {
    /// Every file in a volume deleted, the volume itself kept (its labels,
    /// its mounts): through a helper of Overterm's, as root, removed after.
    package func emptyVolume(_ name: String, using image: String) async throws {
        let helper = try await filesHelper(mounting: name, image: image, lifetime: 600)
        do {
            let result = try await exec(
                helper, ["sh", "-c", "find \(DockerVolumeFiles.mount) -mindepth 1 -delete"], limit: 1 << 16, timeout: .seconds(600))
            await removeHelper(helper)
            guard result.exitCode == 0, !result.running else {
                throw DockerError(status: 0, message: "Couldn't empty \(name): " + (result.stderr.isEmpty ? "exit \(result.exitCode)" : result.stderr))
            }
        } catch {
            await removeHelper(helper)
            throw error
        }
    }
}

extension DockerPageModel {
    /// Snapshot…: a named, dated copy of the volume, its size on it.
    package func snapshotVolumeAsking(_ volume: VolumeSummary) {
        if refusedReadOnly("Snapshot \(volume.shortName)") { return }
        let running = docker.containers(mounting: volume).filter { $0.state == .running }.map(\.name)
        let note = DockerVolumeSnapshots.inUseNote(running).map { " " + $0 } ?? ""
        actions?.askName(
            "Snapshot “\(volume.shortName)”", "A copy of its files as they are now, kept as a volume." + note,
            DockerVolumeSnapshots.name(for: volume.shortName, at: Date())
        ) { [weak self] name in
            // A new volume on the engine: on production a plain question first.
            self?.guardedChange("Snapshot \(volume.shortName)") { self?.snapshotVolume(volume, as: name) }
        }
    }

    package func snapshotVolume(_ volume: VolumeSummary, as name: String) {
        if refusedReadOnly("Snapshot \(volume.shortName)") { return }
        if let refusal = DockerNewResource.refusal(name, kind: "volume", taken: docker.volumes.map(\.Name)) {
            error = refusal
            return
        }
        transfer("Taking a snapshot of \(volume.shortName)") { [weak self, docker] in
            guard let engine = docker.engine, let image = await self?.helperImage() else { throw DockerError.noHelperImage }
            let file = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-snapshot-\(UUID().uuidString).tar")
            defer { try? FileManager.default.removeItem(at: file) }
            let bytes = try await engine.export(volume: volume.Name, to: file, using: image)
            try await engine.import(
                volume: name, from: file, using: image, labels: DockerVolumeSnapshots.labels(of: volume.Name, at: Date(), bytes: bytes))
            docker.load(.volumes)
            return "\(volume.shortName)'s snapshot \(name): \(DockerBytes.string(bytes))."
        }
    }

    /// Restore…: asked with what is overwritten and what stops; then the
    /// running users — read again at the press, so one started meanwhile
    /// stops too — stopped, the volume emptied, the snapshot put back, they
    /// started again. A failure before the emptying starts them again; once
    /// the emptying has begun the import is tried twice, and if it still
    /// fails they are left stopped, said, so nothing writes into a partly
    /// emptied volume.
    package func restoreVolumeAsking(_ volume: VolumeSummary, from snapshot: DockerVolumeSnapshots.Snapshot) {
        if refusedReadOnly("Restore \(volume.shortName)") { return }
        let users = docker.containers(mounting: volume)
        let running = users.filter { $0.state.isUp }
        let question = DockerVolumeSnapshots.question(
            restoring: snapshot, into: volume.shortName, running: running.map(\.name), stopped: users.filter { !$0.state.isUp }.map(\.name))
        askDestroying(.remove, question.title, question.detail, "Restore") { [weak self] in
            guard let self else { return }
            self.restoreVolume(volume, from: snapshot, restarting: self.docker.containers(mounting: volume).filter { $0.state.isUp })
        }
    }

    private func restoreVolume(_ volume: VolumeSummary, from snapshot: DockerVolumeSnapshots.Snapshot, restarting running: [ContainerSummary]) {
        transfer("Restoring \(volume.shortName)") { [weak self, docker] in
            guard let engine = docker.engine, let image = await self?.helperImage() else { throw DockerError.noHelperImage }
            func start(_ containers: [ContainerSummary]) async -> [String] {
                var notStarted: [String] = []
                for container in containers {
                    do { try await engine.perform(.start, on: container.Id) } catch { notStarted.append(container.name) }
                }
                return notStarted
            }
            var stopped: [ContainerSummary] = []
            for container in running {
                do {
                    try await engine.perform(.stop, on: container.Id)
                    stopped.append(container)
                } catch {
                    _ = await start(stopped)
                    throw error
                }
            }
            var emptying = false
            var failure: Error?
            let file = FileManager.default.temporaryDirectory.appendingPathComponent("overterm-restore-\(UUID().uuidString).tar")
            defer { try? FileManager.default.removeItem(at: file) }
            do {
                // Its Files tab's helper would hold the old files' view.
                if let self, self.volumeFiles?.volume == volume.Name { await self.closeVolumeFiles()?.value }
                _ = try await engine.export(volume: snapshot.name, to: file, using: image)
                emptying = true
                try await engine.emptyVolume(volume.Name, using: image)
                try await engine.import(volume: volume.Name, from: file, using: image)
            } catch {
                failure = error
            }
            if emptying, failure != nil {
                do {
                    try await engine.import(volume: volume.Name, from: file, using: image)
                    failure = nil
                } catch {
                    failure = error
                }
            }
            self?.updateVolumeFiles()
            docker.load(.volumes)
            if emptying, let failure {
                throw DockerError(
                    status: 0,
                    message: DockerVolumeSnapshots.partlyEmptied(
                        volume.shortName, stopped: stopped.map(\.name), because: failure.localizedDescription))
            }
            let notStarted = await start(stopped)
            if let failure { throw failure }
            let started = stopped.isEmpty ? "" : " " + stopped.map(\.name).joined(separator: ", ") + " started again."
            let left = notStarted.isEmpty ? "" : " Couldn't start " + notStarted.joined(separator: ", ") + "."
            return "\(volume.shortName) restored from \(snapshot.name).\(started)\(left)"
        }
    }
}
