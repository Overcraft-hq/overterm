import Foundation
import XCTest

@testable import OvertermKubernetes

/// What Overterm makes of a cluster's numbers, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): the request it suggests after
/// seven days, when a volume is full, how hot a node was, and what stands
/// beside a chart. Every name here is made up.
final class KubernetesChartAnswerTests: XCTestCase {
    private static let now = Date(timeIntervalSince1970: 1_800_000_000)
    private static let mega = 1_048_576.0

    private func orNull(_ value: Any?) -> Any { value ?? NSNull() }

    private static func series(_ labels: [String: String], _ value: Double) -> KubeSeries {
        KubeSeries(labels: labels, points: [KubeSeriesPoint(time: now, value: value)])
    }

    // MARK: A request

    /// A suggestion, in the words of a manifest.
    func testSuggestions() {
        var cases: [SharedAnswers.Case] = []
        for cores in [0, 0.0001, 0.004, 0.00434, 0.1, 0.2130, 0.5, 0.999, 1, 2.5, 13.37, 64] {
            for bytes in [0, 1, 4096, Self.mega, 40 * Self.mega, 41_943_041, 123_456_789, 7.5e9, 2.2e12] {
                let one = KubeSizing.suggestion(KubeSizingFigures(container: "app", cpu95: cores, memoryMax: bytes))
                let answer: [String: Any] = [
                    "cpu": orNull(one.cpuRequest), "memory": orNull(one.memoryRequest), "limit": orNull(one.memoryLimit), "cores": KubeSizing.cpuRequest(p95: cores),
                    "bytes": KubeSizing.memory(max: bytes),
                ]
                cases.append(SharedAnswers.Case(["cpu95": cores, "memoryMax": bytes], answer))
            }
        }
        SharedAnswers.check("kubernetes", "sizing-suggestion", cases)
    }

    /// Each container's highest pod.
    func testFigures() {
        let answers: [[String: [[Any]]]] = [
            [:],
            ["cpu50": [["app", 0.1], ["proxy", 0.01]], "cpu95": [["proxy", 0.02], ["app", 0.2]], "cpuMax": [["app", 0.9]], "memory95": [["app", 1e8]], "memoryMax": [["app", 2e8]]],
            // Twice the same, one of nobody, and what is no number.
            ["cpu95": [["app", 0.2], ["app", 0.3], ["app", 0.1], ["", 9.0]], "oom": [["app", 1.0], ["proxy", 1.0]]], ["oom": [["app", 1.0]]],
            ["memoryMax": [["b", 5.0], ["a", 0.0], ["c", 1e300]]],
        ]
        let cases = answers.map { answers -> SharedAnswers.Case in
            var read: [KubeSizingMeasure: [KubeSeries]] = [:]
            for (measure, series) in answers {
                read[KubeSizingMeasure(rawValue: measure)!] = series.map { Self.series(["container": $0[0] as! String], $0[1] as! Double) }
            }
            let figures = KubeSizing.figures(read).map { one -> [String: Any] in
                var said: [String: Any] = ["container": one.container, "oom": one.lastOOMKilled]
                for measure in KubeSizingMeasure.allCases where measure != .oom { said[measure.rawValue] = orNull(one[measure]) }
                return said
            }
            return SharedAnswers.Case(answers, figures)
        }
        SharedAnswers.check("kubernetes", "sizing-figures", cases)
    }

    /// Over how long it was read, as it is said.
    func testWindows() {
        let cases = [nil, 604_800, 604_799, 604_801, 200_000, 172_800, 86_400, 86_399, 7_200, 3_600, 3_599, 0, -60].map { kept -> SharedAnswers.Case in
            var profile = KubePromProfile.unknown
            profile.retention = kept.map { Self.now.addingTimeInterval(-TimeInterval($0)) }
            let window = KubeSizing.window(profile, now: Self.now)
            return SharedAnswers.Case(["kept": orNull(kept)], orNull(window.map { ["window": Int($0), "said": KubeSizing.said(window: $0)] as [String: Any] }))
        }
        SharedAnswers.check("kubernetes", "sizing-window", cases)
    }

    /// The suggestion as a manifest has it.
    func testManifests() {
        typealias Resources = KubeContainerResources
        let suggested: [[Resources]] = [
            [Resources(name: "app", cpuRequest: "245m", memoryRequest: "46Mi", memoryLimit: "46Mi")],
            [
                Resources(name: "app", cpuRequest: "245m", memoryRequest: "46Mi", memoryLimit: "46Mi"), Resources(name: "proxy", cpuRequest: "5m"),
                Resources(name: "log", memoryRequest: "1Mi", memoryLimit: "1Mi"),
            ],
        ]
        var cases: [SharedAnswers.Case] = []
        for suggestions in suggested {
            for limit in [nil, 0.2, 0.245, 2] as [Double?] {
                for window in [604_800, 86_400] {
                    let text = KubeSizing.resourcesYAML(
                        suggestions, containers: [KubePodCharts.Container(name: "app", cpuLimit: limit)], window: TimeInterval(window))
                    let said = suggestions.map { ["name": $0.name, "cpu": orNull($0.cpuRequest), "memory": orNull($0.memoryRequest)] as [String: Any] }
                    cases.append(SharedAnswers.Case(["suggested": said, "limit": orNull(limit), "window": window], text))
                }
            }
        }
        SharedAnswers.check("kubernetes", "sizing-manifest", cases)
    }

    /// A namespace's workloads, by how much more they ask for than they need.
    func testRows() {
        let owners: [[String]] = [["api-1", "Deployment", "api"], ["api-2", "Deployment", "api"], ["db-0", "StatefulSet", "db"], ["alone", "", ""], ["", "Job", "x"]]
        let of: [[String: [[Any]]]] = [
            [:],
            [
                "cpu95": [["api-1", "app", 0.1], ["api-2", "app", 0.2], ["api-1", "proxy", 0.01], ["db-0", "db", 1.0], ["alone", "app", 0.3], ["gone", "app", 0.1]],
                "memoryMax": [["api-1", "app", 5e8], ["db-0", "db", 1e9], ["alone", "POD", 1.0], ["alone", "", 1.0]],
                "cpuRequest": [["api-1", "app", 1.0], ["api-2", "app", 0.5], ["db-0", "db", 1.0], ["db-0", "backup", 1.0], ["alone", "app", 0.3]],
                "memoryRequest": [["api-1", "app", 5e8], ["db-0", "db", 4e9]],
            ], ["memoryMax": [["b", "app", 1e8], ["a", "app", 1e8]]],
        ]
        let cases = of.map { answers -> SharedAnswers.Case in
            let read = answers.mapValues { $0.map { Self.series(["pod": $0[0] as! String, "container": $0[1] as! String], $0[2] as! Double) } }
            let rows = KubeSizingTable.rows(
                owners: owners.map { Self.series(["pod": $0[0], "workload_type": $0[1].lowercased(), "workload": $0[2]], 1) }, answers: read)
            return SharedAnswers.Case(
                ["owners": owners, "answers": answers],
                [
                    "cpu": KubeSizingTable.csv(rows, order: .cpu), "memory": KubeSizingTable.csv(rows, order: .memory), "said": rows.map(\.said),
                    "total": orNull(KubeSizingTable.total(rows)),
                ])
        }
        SharedAnswers.check("kubernetes", "sizing-rows", cases)
    }

    // MARK: A cluster

    /// When a volume is full.
    func testVolumes() {
        var cases: [SharedAnswers.Case] = []
        for rate in [nil, 0, -5, 1e-6, 1000, 1e6] as [Double?] {
            for available in [nil, 0, 5e4, 3.7e6, 1.728e8, 1.8e8, 8.6e10, 4e12, -1] as [Double?] {
                let chip = KubeVolumeForecast.chip(available: available, rate: rate)
                cases.append(
                    SharedAnswers.Case(
                        ["available": orNull(available), "rate": orNull(rate)], orNull(chip.map { ["said": $0.text, "is_alert": $0.alert] as [String: Any] })))
            }
        }
        for (value, rate, capacity, ahead) in [(50, 1, 100, 20), (50, 1, 100, 50), (50, 1, 100, 200), (50, 0, 100, 20), (100, 1, 100, 20), (50, 1, 100, 0)] {
            let last = KubeSeriesPoint(time: Self.now, value: Double(value))
            let line = KubeVolumeForecast.projection(from: last, rate: Double(rate), capacity: Double(capacity), until: Self.now.addingTimeInterval(TimeInterval(ahead)))
            let end = line?.points.last.map { [Int($0.time.timeIntervalSince(Self.now)), $0.value] as [Any] }
            cases.append(SharedAnswers.Case(["value": value, "rate": rate, "capacity": capacity, "ahead": ahead], orNull(end)))
        }
        SharedAnswers.check("kubernetes", "volume-forecast", cases)
    }

    /// A row of sixty cells, by when a sample was and how much of all it is.
    func testStrips() {
        var cases: [SharedAnswers.Case] = []
        func said(_ strip: KubeHeatStrip?) -> Any {
            orNull(
                strip.map { strip in
                    let cells = strip.percents.enumerated().compactMap { at, percent in percent.map { [at, Int(($0 * 1000).rounded())] } }
                    return ["cells": cells, "end": Int(strip.end.timeIntervalSince(Self.now))] as [String: Any]
                })
        }
        let points = [[-3600, 1], [-3599, 1], [-3540, 2], [-1800, 3], [-1790, 1], [-60, 3.9], [-59, 0], [0, 2], [1, 9]]
        for whole in [nil, 0, 4, 2] as [Double?] {
            let line = points.map { KubeSeriesPoint(time: Self.now.addingTimeInterval($0[0]), value: $0[1]) }
            let strip = KubeHeatStrip.of(line, .cpu, allocatable: whole, start: Self.now.addingTimeInterval(-3600), end: Self.now)
            cases.append(SharedAnswers.Case(["points": points, "whole": orNull(whole), "length": 3600], said(strip)))
        }
        let runs: [[[[Double]]]] = [
            [], [[]], [[[-10, 1]]], [[[-895, 1], [-880, 2], [-865, 1]], [[-60, 3], [0, 2]]], [[[-1000, 4], [-900, 3], [-840, 1]], [[-30, 1], [-29, 2], [-15, 0]]],
            [[[-5000, 4], [0, 1]]],
        ]
        for runs in runs {
            let segments = runs.map { $0.map { KubeUsagePoint(time: Self.now.addingTimeInterval($0[0]), usage: KubeUsage(cpu: 0, memory: $0[1])) } }
            cases.append(SharedAnswers.Case(["runs": runs, "whole": 4], said(KubeHeatStrip.of(segments, .memory, allocatable: 4))))
        }
        SharedAnswers.check("kubernetes", "heat-strip", cases)
    }

    // MARK: A chart

    /// How much of what was asked for and is allowed something uses.
    func testShares() {
        var cases: [SharedAnswers.Case] = []
        func said(_ chips: [KubeChartChip]) -> [[Any]] { chips.map { [$0.text, $0.alert] } }
        for used in [nil, 0, 0.5, 0.8949, 0.9, 1.5] as [Double?] {
            for request in [nil, 0, 0.25] as [Double?] {
                for limit in [nil, 0, 1] as [Double?] {
                    let answer: [String: Any] = [
                        "cpu": said(KubePodCharts.cpuChips(used, request: request, limit: limit)), "memory": said(KubePodCharts.memoryChips(used, request: request, limit: limit)),
                    ]
                    cases.append(SharedAnswers.Case(["used": orNull(used), "request": orNull(request), "limit": orNull(limit)], answer))
                }
            }
        }
        SharedAnswers.check("kubernetes", "usage-shares", cases)
    }

    /// What an agent is told of a line: its lowest, its middle, its highest.
    func testLines() {
        let lines: [[Double]] = [
            [], [3], [1, 2], [5, 1, 4, 2, 3], [2, 2, 2], (1...100).map { Double($0) }, (1...19).map { Double(20 - $0) }, [0, -1, 7, -1, 7], [1e300, 1e-300],
        ]
        let cases = lines.map { values -> SharedAnswers.Case in
            let points = values.enumerated().map { KubeSeriesPoint(time: Self.now.addingTimeInterval(TimeInterval($0.offset)), value: $0.element) }
            func at(_ point: KubeSeriesPoint) -> [Any] { [Int(point.time.timeIntervalSince(Self.now)), point.value] }
            return SharedAnswers.Case(
                values,
                orNull(
                    KubeMetricsText.figures(points).map { ["min": at($0.min), "p50": $0.p50, "p95": $0.p95, "max": at($0.max), "last": at($0.last)] as [String: Any] }))
        }
        SharedAnswers.check("kubernetes", "line-figures", cases)
    }

    /// By which of its labels a line of the person's own query is told from the others.
    func testNames() {
        let labels: [[[String: String]]] = [
            [], [["pod": "a"]], [["pod": "a"], ["pod": "b"]], [["pod": "a", "code": "200"], ["pod": "a", "code": "500"]],
            [["pod": "a", "code": "200"], ["pod": "b", "code": "500"], ["code": "500"]], [["pod": "a"], ["pod": "a"]], [["__name__": "x"], ["__name__": "y"]],
            [["pod": "a"], [:]],
        ]
        SharedAnswers.check("kubernetes", "series-names", labels.map { SharedAnswers.Case($0, KubeSavedCharts.names($0)) })
    }
}
