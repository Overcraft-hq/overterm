import AppKit
import Foundation
import SwiftUI

/// A topic's records as a follower reads them (`LogFollower`, KAFKA-7):
/// each stream on a driver of its own (`KafkaDriver.sibling`), a fetch
/// round at a time from each partition's leader, by offset, as no consumer
/// group — nothing joined, nothing committed. It keeps its own place (each
/// partition's next offset), so a stream that dropped is followed again
/// from there: nothing twice, nothing missed. Shown again after it was
/// hidden, a partition far behind skips to its last records, said.
@MainActor
package final class KafkaTopicLogSource: LogSource {
    package enum Reading: Equatable {
        case starting
        case following
        /// It failed and is tried again from where it was.
        case reconnecting(String)
        /// Not followed any more, and why.
        case ended(String)
    }

    package let topic: String
    package let partition: Int32?
    package let start: KafkaTail.Start
    private let driver: KafkaDriver
    private let place = Place()
    package var onState: (Reading) -> Void = { _ in }
    /// The partitions followed, once the first stream knows them.
    package var onPartitions: ([Int32]) -> Void = { _ in }
    /// What it says besides: a partition skipped ahead, records retention took.
    package var onNote: (String) -> Void = { _ in }
    /// Followed again this many times after a failure.
    package private(set) var resumes = 0
    package var retryDelay: Duration = .milliseconds(300)
    package var maxRetryDelay: Duration = .seconds(5)
    private var backoff: Duration?

    package nonisolated var resumesItself: Bool { true }

    package init(driver: KafkaDriver, topic: String, partition: Int32?, start: KafkaTail.Start) {
        self.driver = driver
        self.topic = topic
        self.partition = partition
        self.start = start
    }

    /// Each partition's next offset, as read so far (the tests' look).
    package var positions: [Int32: Int64]? { place.positions }

    /// The next stream starts by catching up — shown again after hidden.
    package func catchUp() { place.setCatchUp() }

    package func follow(tail: Int, after: String?) async -> AsyncThrowingStream<[LogLine], any Error>? {
        guard !Task.isCancelled else { return nil }
        place.fail(nil)
        let base = driver
        let (topic, partition, start, place) = (topic, partition, start, place)
        let report: @Sendable (Event) async -> Void = { [weak self] event in await self?.heard(event) }
        return AsyncThrowingStream { continuation in
            let task = Task.detached {
                let driver = await base.sibling()
                do {
                    try await Self.read(driver, topic: topic, partition: partition, start: start, place: place, report: report) { continuation.yield($0) }
                    continuation.finish()
                } catch {
                    place.fail(error)
                    continuation.finish(throwing: error)
                }
                await driver.close()
            }
            continuation.onTermination = { @Sendable _ in task.cancel() }
        }
    }

    /// What a stream tells the tab, on the main actor.
    package enum Event: Sendable {
        case started([Int32])
        case note(String)
        case round
    }

    private func heard(_ event: Event) {
        switch event {
        case .started(let partitions):
            onPartitions(partitions)
            onState(.following)
        case .note(let text): onNote(text)
        case .round: backoff = nil
        }
    }

    /// One stream: the topic read, where to start (or go on), then fetch
    /// rounds until it is cancelled or fails. Off the main actor.
    nonisolated private static func read(
        _ driver: KafkaDriver, topic name: String, partition: Int32?, start: KafkaTail.Start, place: Place, report: @Sendable (Event) async -> Void,
        yield: ([LogLine]) -> Void
    ) async throws {
        try await driver.connect()
        var topic = try await driver.tailTopic(name, partition: partition)
        var positions: [Int32: Int64]
        if let kept = place.positions {
            positions = kept
            // A partition met for the first time (the topic grew): from its end.
            let fresh = topic.partitions.map(\.index).filter { kept[$0] == nil }
            if !fresh.isEmpty {
                let ends = try await driver.tailEnds(topic)
                for p in fresh { positions[p] = ends[p] }
            }
            if place.takeCatchUp() {
                let ends = try await driver.tailEnds(topic)
                let caught = KafkaTail.caughtUp(positions, latest: ends, keep: KafkaTail.keep(partitions: positions.count))
                positions = caught.positions
                if caught.skipped > 0 { await report(.note("\(caught.skipped) records came while it wasn't shown — skipped to the newest.")) }
            }
        } else {
            positions = try await driver.tailStarts(topic, from: start.resolved(now: Date()))
        }
        place.set(positions)
        let many = topic.partitions.count > 1
        await report(.started(topic.partitions.map(\.index).sorted()))
        var sizes: [Int32: Int32] = [:]
        while !Task.isCancelled {
            let round = try await driver.tailRound(topic, from: positions, sizes: sizes)
            guard !Task.isCancelled else { return }
            positions = round.next
            sizes = round.sizes
            if !round.outOfRange.isEmpty {
                let first = try await driver.tailEnds(topic, earliest: true)
                let ends = try await driver.tailEnds(topic)
                for p in round.outOfRange {
                    guard let at = positions[p], let earliest = first[p], let end = ends[p] else { continue }
                    let to = KafkaTail.outOfRange(at, earliest: earliest, latest: end)
                    positions[p] = to
                    await report(.note("Partition \(p) no longer has offset \(at) (retention?) — from \(to)."))
                }
            }
            place.set(positions)
            if !round.records.isEmpty { yield(KafkaTail.lines(round.records, many: many)) }
            await report(.round)
            if round.moved {
                try? await Task.sleep(for: .milliseconds(200))
                topic = try await driver.tailTopic(name, partition: partition)
            }
        }
    }

    /// A stream ended: followed again from where it was, waiting longer
    /// each time, unless the topic is gone or the broker refused.
    package func followsAgain() async -> Bool {
        let reason = place.failure.map { ($0 as? LocalizedError)?.errorDescription ?? $0.localizedDescription } ?? "The connection closed."
        guard KafkaTail.retries(after: reason) else {
            onState(.ended(reason))
            return false
        }
        onState(.reconnecting(reason))
        let delay = backoff ?? retryDelay
        backoff = min(delay * 2, maxRetryDelay)
        try? await Task.sleep(for: delay)
        guard !Task.isCancelled else { return false }
        resumes += 1
        onState(.starting)
        return true
    }

    /// Where it is, across the stream's task and the main actor.
    private final class Place: @unchecked Sendable {
        private let lock = NSLock()
        private var at: [Int32: Int64]?
        private var error: Error?
        private var catchingUp = false

        var positions: [Int32: Int64]? { lock.withLock { at } }
        func set(_ positions: [Int32: Int64]) { lock.withLock { at = positions } }
        var failure: Error? { lock.withLock { error } }
        func fail(_ error: Error?) { lock.withLock { self.error = error } }
        func setCatchUp() { lock.withLock { catchingUp = at != nil } }
        func takeCatchUp() -> Bool {
            lock.withLock {
                defer { catchingUp = false }
                return catchingUp
            }
        }
    }
}

/// A TAIL's tab in the console: the feed its follower fills, read only
/// while the tab shows (`show`/`hide`) and stopped when it closes.
@MainActor
package final class KafkaTopicTail: ObservableObject, Identifiable {
    package let id = UUID()
    package let topic: String
    package let partition: Int32?
    package let start: KafkaTail.Start
    package let feed = LogFeed()
    @Published package private(set) var reading: KafkaTopicLogSource.Reading = .starting
    /// The partitions followed, as the pane's picker names them.
    @Published package private(set) var sources: [String] = []
    @Published package var picked: String?
    @Published package private(set) var notes: [String] = []
    package let source: KafkaTopicLogSource
    private let follower: LogFollower
    private var shown = false
    private var stopped = false
    private var everShown = false

    package init(driver: KafkaDriver, topic: String, partition: Int32?, start: KafkaTail.Start) {
        self.topic = topic
        self.partition = partition
        self.start = start
        source = KafkaTopicLogSource(driver: driver, topic: topic, partition: partition, start: start)
        follower = LogFollower(source: source, feed: feed, merging: true)
        source.onState = { [weak self] in self?.reading = $0 }
        source.onPartitions = { [weak self] partitions in
            guard let self else { return }
            let named = partitions.count > 1 ? partitions.map(KafkaTail.source) : []
            if named != self.sources { self.sources = named }
        }
        source.onNote = { [weak self] note in self?.notes = Array(((self?.notes ?? []) + [note]).suffix(3)) }
        follower.onChange = { [weak self] in self?.feed.following = self?.follower.following ?? false }
    }

    /// The header's sentence.
    package var said: String { KafkaTail.said(topic: topic, partitions: max(sources.count, 1), partition: partition, start: start) }

    /// The tab shows: followed — again from where it was.
    package func show() {
        guard !shown, !stopped else { return }
        shown = true
        if case .ended = reading { return }
        if everShown { source.catchUp() }
        everShown = true
        reading = .starting
        follower.start(tail: 0)
    }

    /// The tab is hidden: the stream closes, its place kept.
    package func hide() {
        guard shown else { return }
        shown = false
        follower.stop()
    }

    /// Its tab closed: nothing is read again.
    package func stop() {
        hide()
        stopped = true
        if case .ended = reading {} else { reading = .ended("Stopped.") }
    }

    package var isShown: Bool { shown }
}

/// A TAIL's tab: the topic and where it reads from, then the records as a
/// log — filtered, a partition picked, newest first if asked.
package struct KafkaTailView: View {
    @ObservedObject package var tail: KafkaTopicTail
    @ObservedObject package var theme: ChromeTheme

    package init(tail: KafkaTopicTail, theme: ChromeTheme) {
        self.tail = tail
        self.theme = theme
    }

    package var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 6) {
                Image(systemName: "dot.radiowaves.left.and.right").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                Text(verbatim: tail.said).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2).lineLimit(1).truncationMode(.middle)
                Spacer(minLength: 4)
                Text(verbatim: state).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(problem ? theme.orangeText : theme.text3).lineLimit(1)
                    .help(state)
                    .accessibilityIdentifier("kafka.tail.state")
            }
            .padding(.horizontal, 12)
            .frame(height: ChromeMetrics.row(24))
            ForEach(tail.notes, id: \.self) { note in
                Text(verbatim: note).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.orangeText).lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 12)
            }
            Rectangle().fill(theme.border.opacity(0.6)).frame(height: 1)
            LogsPane(
                feed: tail.feed, theme: theme, identifier: "kafka", runInTerminal: { _ in }, sources: tail.sources, source: $tail.picked, noun: "partition",
                save: { text in save(text) }, stoppedHelp: "Not followed now: shown again, it goes on from the last offset read")
        }
        .onAppear { tail.show() }
        .onDisappear { tail.hide() }
    }

    private var problem: Bool {
        switch tail.reading {
        case .reconnecting, .ended: true
        default: false
        }
    }

    private var state: String {
        switch tail.reading {
        case .starting: "Starting…"
        case .following: tail.isShown ? "Following" : "Stopped"
        case .reconnecting(let why): "Reconnecting — \(why)"
        case .ended(let why): why
        }
    }

    private func save(_ text: String) {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = "\(tail.topic).log"
        guard panel.runModal() == .OK, let url = panel.url else { return }
        try? text.write(to: url, atomically: true, encoding: .utf8)
    }
}
