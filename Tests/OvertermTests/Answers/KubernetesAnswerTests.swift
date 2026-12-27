import Foundation
import XCTest

@testable import OvertermKubernetes

/// How Kubernetes' objects are, as Overterm says it, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): Argo CD's rules from a row's cells
/// (`KubeMarkedHealth.row`, `pod`, `replicaSet`) and from an object
/// (`KubeMarkedHealth.object`), and what a list says of its rows (a pod's
/// summary, a Deployment's hint, a Status' tone, which row is wrong). Every
/// name is made up.
final class KubernetesAnswerTests: XCTestCase {
    private typealias Case = SharedAnswers.Case

    private func orNull(_ value: Any?) -> Any { value ?? NSNull() }

    // MARK: Rows

    /// A row as a server's Table has it: the columns' names, and their cells.
    /// One that is shorter than its columns has no cell there.
    private struct Row {
        var group = ""
        var kind = ""
        var columns: [String]
        var cells: [Any]

        var input: [String: Any] { ["group": group, "kind": kind, "columns": columns, "cells": cells] }
        var row: KubeRow { KubeRow(id: KubeRowID(namespace: "acme", name: "shop"), cells: cells.map { KubeCell(json: $0) }) }
        var definitions: [KubeColumn] { columns.map { KubeColumn(name: $0, format: $0 == "Name" ? "name" : "") } }
    }

    private func rows(_ group: String, _ kind: String, _ columns: [String], _ cells: [[Any]]) -> [Row] {
        cells.map { Row(group: group, kind: kind, columns: ["Name"] + columns, cells: ["shop"] + $0) }
    }

    private static let podColumns = ["Ready", "Status", "Restarts"]

    private var workloads: [Row] {
        let deployment = ["Ready", "Up-to-date", "Available"]
        let daemonSet = ["Desired", "Current", "Ready", "Up-to-date", "Available"]
        let service = ["Type", "Cluster-IP", "External-IP"]
        var all: [Row] = []
        all += rows(
            "apps", "Deployment", deployment,
            [
                ["2/2", 2, 2], ["2/2", 2, 1], ["1/2", 2, 1], ["1/2", 2, 2], ["2/4", 2, 2], ["0/2", 0, 0], ["3/2", 2, 3], ["3/2", 3, 3], ["0/0", 0, 0], ["1/0", 1, 1],
                ["0/0", 0, 1], ["2/2", "2", "2"], ["2/2", "", ""], ["2/2", "x", "x"], [" 2 / 2 ", 2, 2], ["2", 2, 2], ["", 2, 2], ["x/2", 2, 2], ["2/2/2", 2, 2],
                ["2/", 2, 2], ["-1/2", 2, 2], ["2/2"], ["2/2", 2], [],
            ])
        all += rows("apps", "Deployment", ["READY", "up-to-date", "AVAILABLE"], [["1/2", 1, 1], ["2/2", 2, 2]])
        all += rows("apps", "Deployment", ["Images"], [["r.example/shop:1"]])
        all += rows("argoproj.io", "Rollout", ["Desired", "Current", "Up-to-date", "Available"], [[2, 2, 2, 2], [2, 2, 1, 1], []])
        all += rows("apps", "StatefulSet", ["Ready"], [["3/3"], ["0/3"], ["0/0"], ["1/0"], ["4/3"], [""], ["three"], []])
        all += rows(
            "apps", "DaemonSet", daemonSet,
            [
                [5, 5, 5, 5, 5], [5, 5, 3, 5, 3], [5, 5, 5, 4, 5], [5, 5, 5, 4, 3], [0, 0, 0, 0, 0], ["5", "5", "5", "5", "5"], [5, 5, 5], ["", 5, 5, 5, 5],
                ["many", 5, 5, 5, 5], [],
            ])
        all += rows("batch", "CronJob", ["Schedule", "Suspend", "Active"], [["* * * * *", "False", 0], ["* * * * *", "True", 1]])
        all += rows(
            "batch", "Job", ["Status", "Completions"],
            [
                ["Complete", "1/1"], ["Completed", "1/1"], ["Failed", "0/1"], ["Suspended", "0/1"], ["Running", "0/1"], ["Running", "1/1"], ["", "1/1"], ["", "0/1"],
                ["", "1 of 3"], ["FailureTarget", "0/1"], ["Terminating", "0/1"], [" Failed ", "0/1"],
            ])
        all += rows("batch", "Job", ["Completions", "Duration"], [["1/1", "5s"], ["0/1", "5s"], ["2/1", "5s"], ["0/1 of 3", "5s"]])
        all += rows(
            "", "Service", service,
            [
                ["ClusterIP", "10.0.0.1", "<none>"], ["LoadBalancer", "10.0.0.1", "<pending>"], ["LoadBalancer", "10.0.0.1", "<none>"], ["LoadBalancer", "10.0.0.1", ""],
                ["LoadBalancer", "10.0.0.1", "lb.shop.example"], ["ExternalName", "<none>", "shop.example"], ["", "", ""], ["LoadBalancer"],
            ])
        for group in ["networking.k8s.io", "extensions"] {
            all += rows(group, "Ingress", ["Class", "Hosts", "Address"], [["nginx", "shop.example", ""], ["nginx", "shop.example", "10.0.0.9"], ["nginx", "shop.example", "  "]])
        }
        all += rows(
            "", "PersistentVolumeClaim", ["Status"],
            [["Bound"], ["Pending"], ["Lost"], [""], ["Terminating"], ["Odd\nword"], [String(repeating: "long", count: 20)], []])
        all += rows("autoscaling", "HorizontalPodAutoscaler", ["Reference", "Targets"], [["Deployment/shop", "cpu: 5%/80%"], ["Deployment/shop", "cpu: <unknown>/80%"], ["Deployment/shop", ""]])
        all += rows("", "ConfigMap", ["Data"], [[3]])
        all += rows("shop.example", "Deployment", ["Ready"], [["1/2"]])
        return all
    }

    func testHowAnObjectIsByItsRow() {
        var cases: [Case] = []
        for row in workloads {
            let kind = KubeMarkedKind(group: row.group, kind: row.kind)
            let verdict = KubeMarkedHealth.row(kind, row.row, columns: row.definitions, marks: nil, now: Date(timeIntervalSince1970: 0))
            cases.append(Case(row.input, orNull(verdict.map(said))))
        }
        // What is being deleted needs no rule, nor a kind that has one.
        var marks = KubeMarkWire()
        marks.deleting = true
        for row in [workloads[0]] + rows("shop.example", "Till", ["Ready"], [["1/2"]]) {
            let verdict = KubeMarkedHealth.row(KubeMarkedKind(group: row.group, kind: row.kind), row.row, columns: row.definitions, marks: marks, now: Date(timeIntervalSince1970: 0))
            cases.append(Case(row.input.merging(["deleting": true]) { $1 }, orNull(verdict.map(said))))
        }
        SharedAnswers.check("kubernetes", "health-row", cases)
    }

    private func said(_ verdict: KubeMarkedHealth.Verdict) -> [String: Any] {
        [
            "health": orNull(verdict.status?.word), "why": verdict.sentence, "from-row": verdict.fromRow, "unread": verdict.unread,
            "scaled-to-zero": verdict.scaledToZero, "since": orNull(verdict.since.map { Int($0.timeIntervalSince1970) }), "since-what": orNull(verdict.sinceSaid),
            "detail": orNull(verdict.detail),
        ]
    }

    private var pods: [Row] {
        let statuses = [
            "Running", "Completed", "Succeeded", "Pending", "ContainerCreating", "PodInitializing", "CrashLoopBackOff", "ImagePullBackOff", "ErrImagePull", "Error",
            "OOMKilled", "Evicted", "Failed", "ContainerCannotRun", "DeadlineExceeded", "NodeLost", "Shutdown", "Terminating", "Unknown", "Init:0/1",
            "Init:CrashLoopBackOff", "Init:Error", "Init:ExitCode:1", "ExitCode:137", "Signal:9", "CreateContainerConfigError", "InvalidImageName", "StartError",
            "PostStartHookError", "NotReady", "SchedulingGated", "", "running", "Odd\nword",
        ]
        var cells: [[Any]] = statuses.map { ["0/1", $0, 0] }
        cells += [
            ["1/1", "Running", 0], ["1/1", "Running", 5], ["1/2", "Running", 0], ["1/2", "Running", 1], ["1/2", "Running", "3 (2m ago)"], ["2/1", "Running", 0], ["0/0", "Running", 0],
            ["", "Running", 0], ["1", "Running", 2], ["1/1", "Running", "many"], ["1/1", "Running", "12 (3d ago) (x)"], ["1/1", "Running", "4 )2m("], ["1/1", "Running"], ["1/1"],
            ["1/1", "Completed", 0], [" 1/1 ", "Running", " 7 (1h ago)"], ["1/1", "Running", 1.5], ["1/1", "Running", true],
        ]
        return rows("", "Pod", Self.podColumns, cells)
    }

    func testHowAPodIsByItsRow() {
        SharedAnswers.check(
            "kubernetes", "health-pod", pods.map { Case($0.input, said(KubeMarkedHealth.pod($0.row, columns: $0.definitions))) })
    }

    func testHowAReplicaSetIsByItsRow() {
        let all = rows("apps", "ReplicaSet", ["Desired", "Current", "Ready"], [[2, 2, 2], [2, 2, 1], [0, 0, 0], [2, 2], ["2", "2", "2"], ["", "", ""], [2, 2, 3], []])
        SharedAnswers.check(
            "kubernetes", "health-replica-set", all.map { Case($0.input, orNull(KubeMarkedHealth.replicaSet($0.row, columns: $0.definitions).map(said))) })
    }

    // MARK: Objects

    /// Of `apiVersion` and `kind`, which has been looked at since it changed.
    private func object(_ version: String, _ kind: String, metadata: [String: Any] = ["generation": 2], spec: Any? = nil, status: Any? = nil) -> [String: Any] {
        var object: [String: Any] = ["apiVersion": version, "kind": kind, "metadata": ["name": "shop", "namespace": "acme"].merging(metadata) { $1 }]
        if let spec { object["spec"] = spec }
        if let status { object["status"] = status }
        return object
    }

    private func condition(_ type: String, _ status: String, _ reason: String? = nil, since: String? = "2026-11-14T09:00:00Z", _ message: String? = nil) -> [String: Any] {
        var condition: [String: Any] = ["type": type, "status": status]
        if let reason { condition["reason"] = reason }
        if let since { condition["lastTransitionTime"] = since }
        if let message { condition["message"] = message }
        return condition
    }

    private var deployments: [[String: Any]] {
        func one(_ replicas: Int?, _ counts: [Int], observed: Any = 2, paused: Any? = nil, conditions: [[String: Any]] = []) -> [String: Any] {
            var spec: [String: Any] = [:]
            if let replicas { spec["replicas"] = replicas }
            if let paused { spec["paused"] = paused }
            let names = ["replicas", "updatedReplicas", "readyReplicas", "availableReplicas"]
            var status: [String: Any] = ["observedGeneration": observed, "conditions": conditions]
            for (name, count) in zip(names, counts) { status[name] = count }
            return object("apps/v1", "Deployment", spec: spec, status: status)
        }
        let progresses = condition("Progressing", "True", "ReplicaSetUpdated")
        return [
            one(2, [2, 2, 2, 2]), one(nil, [1, 1, 1, 1]), one(0, []), one(0, [1, 0, 1, 1]), one(2, [2, 1, 2, 2], conditions: [progresses]), one(2, [3, 2, 3, 3], conditions: [progresses]),
            one(2, [4, 2, 4, 4]), one(2, [2, 2, 1, 1], conditions: [progresses]), one(2, [2, 2, 1, 1]), one(2, []), one(2, [2, 2, 2, 2], observed: 1), one(2, [2, 2, 2, 2], observed: 3),
            one(2, [2, 2, 2, 2], paused: true), one(2, [2, 2, 2, 2], paused: false),
            one(2, [2, 1, 2, 2], conditions: [condition("Progressing", "False", "ProgressDeadlineExceeded", "ReplicaSet \"shop-7f\" has timed out progressing.")]),
            one(2, [2, 1, 2, 2], conditions: [condition("Progressing", "False", "ProgressDeadlineExceeded", since: "yesterday", "")]),
            one(2, [2, 1, 2, 2], conditions: [condition("Progressing", "False", "ProgressDeadlineExceeded", since: nil)]),
            one(2, [2, 1, 2, 2], conditions: [condition("Available", "False", "ProgressDeadlineExceeded")]),
            object("apps/v1", "Deployment", metadata: ["generation": 1]), object("apps/v1", "Deployment", metadata: [:]),
            object("apps/v1", "Deployment", metadata: ["deletionTimestamp": "2026-11-14T09:00:00Z"], status: ["observedGeneration": 2]),
            object("extensions/v1beta1", "Deployment", spec: ["replicas": 1]), object("v1", "Deployment", spec: ["replicas": 1]),
        ]
    }

    private var statefulSets: [[String: Any]] {
        func one(_ replicas: Int?, _ ready: Int?, updated: Int? = nil, strategy: [String: Any]? = nil, revisions: (String?, String?) = ("a", "a"), observed: Int? = 2) -> [String: Any] {
            var spec: [String: Any] = [:]
            if let replicas { spec["replicas"] = replicas }
            if let strategy { spec["updateStrategy"] = strategy }
            var status: [String: Any] = [:]
            if let ready { status["readyReplicas"] = ready }
            if let updated { status["updatedReplicas"] = updated }
            if let current = revisions.0 { status["currentRevision"] = current }
            if let update = revisions.1 { status["updateRevision"] = update }
            if let observed { status["observedGeneration"] = observed }
            return object("apps/v1", "StatefulSet", spec: spec, status: status)
        }
        let parted: (Int) -> [String: Any] = { ["type": "RollingUpdate", "rollingUpdate": ["partition": $0]] }
        return [
            one(3, 3), one(3, 2), one(nil, nil), one(nil, 1), one(0, nil), one(3, 3, revisions: ("a", "b")), one(3, 3, revisions: ("a", nil)), one(3, 3, revisions: (nil, nil)),
            one(3, 3, observed: nil), one(3, 3, observed: 0), one(3, 3, observed: 1), one(3, 3, updated: 1, strategy: parted(2)), one(3, 3, updated: 0, strategy: parted(2)),
            one(3, 3, updated: 0, strategy: parted(5)), one(3, 3, updated: 3, strategy: parted(0)), one(3, 3, updated: 1, strategy: parted(0)), one(0, 0, updated: 0, strategy: parted(0)),
            one(3, 3, strategy: ["type": "OnDelete"], revisions: ("a", "b")), one(0, 0, strategy: ["type": "OnDelete"]), one(3, 3, strategy: ["type": "RollingUpdate"]),
            one(3, 3, strategy: ["type": "RollingUpdate", "rollingUpdate": ["maxUnavailable": 1]]),
        ]
    }

    private var otherObjects: [[String: Any]] {
        func daemonSet(_ counts: [Int], observed: Int = 2, strategy: String? = nil) -> [String: Any] {
            var status: [String: Any] = ["observedGeneration": observed]
            for (name, count) in zip(["desiredNumberScheduled", "updatedNumberScheduled", "numberAvailable"], counts) { status[name] = count }
            return object("apps/v1", "DaemonSet", spec: strategy.map { ["updateStrategy": ["type": $0]] } ?? [:], status: status)
        }
        func rollout(_ phase: String?, observed: Any? = "2", _ message: String? = nil) -> [String: Any] {
            var status: [String: Any] = [:]
            if let phase { status["phase"] = phase }
            if let observed { status["observedGeneration"] = observed }
            if let message { status["message"] = message }
            return object("argoproj.io/v1alpha1", "Rollout", spec: ["replicas": 2], status: status)
        }
        func cronJob(_ status: [String: Any]?, suspend: Bool? = nil, name: String = "shop") -> [String: Any] {
            object("batch/v1", "CronJob", metadata: ["name": name], spec: suspend.map { ["suspend": $0] } ?? [:], status: status)
        }
        func job(_ conditions: [[String: Any]]?) -> [String: Any] { object("batch/v1", "Job", status: conditions.map { ["conditions": $0] } ?? [:]) }
        func autoscaler(_ conditions: [[String: Any]]?) -> [String: Any] {
            object("autoscaling/v2", "HorizontalPodAutoscaler", status: conditions.map { ["conditions": $0] } ?? [:])
        }
        let (early, late) = ("2026-11-14T09:00:00Z", "2026-11-14T10:00:00Z")
        let metrics = "the HPA was unable to compute the replica count"
        return [
            daemonSet([5, 5, 5]), daemonSet([5, 5, 3]), daemonSet([5, 4, 5]), daemonSet([0, 0, 0]), daemonSet([]), daemonSet([5, 5, 5], observed: 1), daemonSet([5, 1, 1], strategy: "OnDelete"),
            daemonSet([5, 5, 3], strategy: "RollingUpdate"), rollout("Healthy"), rollout("Paused", "CanaryPauseStep"), rollout("Degraded", "ProgressDeadlineExceeded: shop"), rollout("Progressing"),
            rollout(nil), rollout("Odd"), rollout("Healthy", observed: "1"), rollout("Healthy", observed: 2), rollout("Healthy", observed: nil), rollout("Healthy", observed: "abc"),
            object("argoproj.io/v1alpha1", "Rollout"), cronJob(nil), cronJob([:]), cronJob([:], suspend: true), cronJob(["active": [["name": "a"]]]), cronJob(["active": []]),
            cronJob(["lastScheduleTime": late]), cronJob(["lastScheduleTime": late, "lastSuccessfulTime": early]), cronJob(["lastScheduleTime": early, "lastSuccessfulTime": late]),
            cronJob(["lastScheduleTime": late, "lastSuccessfulTime": late]), cronJob(["lastSuccessfulTime": early]), cronJob(["lastScheduleTime": "soon"]),
            cronJob(["lastScheduleTime": late, "lastSuccessfulTime": early], name: "nightly-report"), job(nil), job([]), job([condition("Complete", "True")]),
            job([condition("Failed", "True", "BackoffLimitExceeded", "Job has reached the specified backoff limit")]), job([condition("Failed", "False")]), job([condition("Suspended", "True")]),
            job([condition("Suspended", "False"), condition("Complete", "True")]), autoscaler(nil), autoscaler([condition("AbleToScale", "True", "ReadyForNewScale")]),
            autoscaler([condition("AbleToScale", "False", "FailedGetScale", "no scale")]), autoscaler([condition("AbleToScale", "False", "FailedUpdateScale")]),
            autoscaler([condition("AbleToScale", "True"), condition("ScalingActive", "False", "FailedGetResourceMetric", metrics)]),
            autoscaler([condition("AbleToScale", "True"), condition("ScalingActive", "False", "InvalidSelector")]),
            autoscaler([condition("AbleToScale", "True"), condition("ScalingActive", "False", "ScalingDisabled")]),
            autoscaler([condition("AbleToScale", "False", "BackoffBoth"), condition("ScalingLimited", "True", "TooFewReplicas")]), autoscaler([condition("AbleToScale", "False", "BackoffBoth")]),
            object("v1", "Service"), object("networking.k8s.io/v1", "Ingress"), object("v1", "PersistentVolumeClaim", status: ["phase": "Lost"]), object("shop.example/v1", "Till"),
            object("shop.example/v1", "Till", metadata: ["deletionTimestamp": early]),
        ]
    }

    func testHowAnObjectIs() throws {
        let cases = try (deployments + statefulSets + otherObjects).map { object -> Case in
            let wire = try KubeMarkedWorkloadWire.decode(JSONSerialization.data(withJSONObject: object))
            return Case(object, orNull(KubeMarkedHealth.object(wire).map(said)))
        }
        SharedAnswers.check("kubernetes", "health-object", cases)
    }

    // MARK: A list's rows

    private static let resources = [
        "Pod": "pods", "Deployment": "deployments", "StatefulSet": "statefulsets", "ReplicaSet": "replicasets", "DaemonSet": "daemonsets", "Job": "jobs", "Node": "nodes",
        "Namespace": "namespaces", "PersistentVolumeClaim": "persistentvolumeclaims", "PersistentVolume": "persistentvolumes", "Service": "services", "Till": "tills",
    ]

    @MainActor func testWhatAListSaysOfItsRows() {
        var all = pods
        all += workloads.filter { ["Deployment", "StatefulSet", "DaemonSet", "Job", "Service"].contains($0.kind) }
        all += rows("apps", "ReplicaSet", ["Desired", "Current", "Ready"], [[2, 2, 2], [2, 2, 1], [0, 0, 0], ["", "", ""]])
        all += rows("apps", "Deployment", ["Ready", "Status"], [["1/2", "Odd"]])
        all += rows(
            "", "Node", ["Status", "Roles"],
            [
                ["Ready", "worker"], ["Ready,SchedulingDisabled", "worker"], ["NotReady", "worker"], ["NotReady,SchedulingDisabled", "worker"],
                ["Unknown", ""], ["", ""],
            ])
        all += rows("", "Namespace", ["Status"], [["Active"], ["Terminating"], ["Odd"]])
        all += rows("", "PersistentVolumeClaim", ["Status"], [["Bound"], ["Pending"], ["Lost"], ["Terminating"], ["Odd"]])
        all += rows("", "PersistentVolume", ["Status"], [["Bound"], ["Available"], ["Released"], ["Failed"], ["Pending"], ["Terminating"], ["Odd"]])
        all += rows("shop.example", "Till", ["Status"], [["Ready"], ["Failed"]])
        SharedAnswers.check(
            "kubernetes", "row-status",
            all.map { row in
                let kind = KubeResourceKind(
                    group: row.group, version: "v1", resource: Self.resources[row.kind]!, kind: row.kind, singular: row.kind.lowercased(), namespaced: true, verbs: ["list"])
                return Case(row.input.merging(["resource": kind.resource]) { $1 }, listed(row.row, row.definitions, kind))
            })
    }

    @MainActor private func listed(_ row: KubeRow, _ columns: [KubeColumn], _ kind: KubeResourceKind) -> [String: Any] {
        let summary = kind.fullName == "pods" ? KubePodSummary(row: row, columns: columns) : nil
        let hint = KubeDeploymentHint.applies(to: kind, columns: columns) ? KubeDeploymentHint(row: row, columns: columns) : nil
        let status = row.cell("Status", in: columns)?.text
        let tone = summary.map { KubeStatusTone($0) } ?? hint.map { KubeStatusTone($0) } ?? status.flatMap { KubeStatusTone(status: $0, of: kind) }
        var said: [String: Any] = [
            "tone": orNull(tone.map { "\($0)" }), "status": hint?.text ?? status ?? row.cell("Type", in: columns)?.text ?? "",
            "wrong": summary?.isFailing ?? KubernetesPageModel.isWrong(row, columns: columns, kind: kind),
        ]
        if let summary {
            said["pod"] = [
                "why": orNull(summary.exitReason), "ready": summary.isReady, "completed": summary.isCompleted,
                "containers": orNull(summary.containers.flatMap { all in summary.ready.map { [$0, all] } }), "restarts": orNull(summary.restarts), "last-restart": orNull(summary.lastRestart),
            ]
        }
        return said
    }
}
