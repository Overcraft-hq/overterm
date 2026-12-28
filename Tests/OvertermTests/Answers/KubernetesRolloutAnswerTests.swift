import Foundation
import XCTest

@testable import OvertermCore

/// A workload's rollout as Overterm says it, for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md): `KubeRollout.of` — `kubectl
/// rollout status`'s reading and words — over Deployments, StatefulSets and
/// DaemonSets in every state, with numbers written as text, missing, or of
/// the wrong type. Every name is made up.
final class KubernetesRolloutAnswerTests: XCTestCase {
    private typealias Case = SharedAnswers.Case

    private static func object(_ kind: String, name: Any? = "web", generation: Any? = 2, spec: [String: Any] = [:], status: [String: Any] = [:]) -> [String: Any] {
        var metadata: [String: Any] = [:]
        if let name { metadata["name"] = name }
        if let generation { metadata["generation"] = generation }
        return ["kind": kind, "apiVersion": "apps/v1", "metadata": metadata, "spec": spec, "status": status]
    }

    private static func deployment(
        generation: Any? = 2, observed: Any? = 2, wanted: Any? = 3, updated: Any? = 3, total: Any? = 3, available: Any? = 3, paused: Any? = nil,
        conditions: [[String: Any]]? = [["type": "Progressing", "status": "True", "reason": "NewReplicaSetAvailable"]]
    ) -> [String: Any] {
        var status: [String: Any] = [:]
        for (key, value) in [("observedGeneration", observed), ("updatedReplicas", updated), ("replicas", total), ("availableReplicas", available)] {
            if let value { status[key] = value }
        }
        if let conditions { status["conditions"] = conditions }
        var spec: [String: Any] = [:]
        if let wanted { spec["replicas"] = wanted }
        if let paused { spec["paused"] = paused }
        return object("Deployment", generation: generation, spec: spec, status: status)
    }

    private static func statefulSet(
        generation: Any? = 2, observed: Any? = 2, wanted: Any? = 3, ready: Any? = 3, updated: Any? = 3, current: Any? = 3, strategy: Any? = nil,
        partition: Any? = nil, updateRevision: Any? = "db-7d9", currentRevision: Any? = "db-7d9"
    ) -> [String: Any] {
        var status: [String: Any] = [:]
        for (key, value) in [
            ("observedGeneration", observed), ("readyReplicas", ready), ("updatedReplicas", updated), ("currentReplicas", current),
            ("updateRevision", updateRevision), ("currentRevision", currentRevision),
        ] {
            if let value { status[key] = value }
        }
        var spec: [String: Any] = [:]
        if let wanted { spec["replicas"] = wanted }
        var updateStrategy: [String: Any] = [:]
        if let strategy { updateStrategy["type"] = strategy }
        if let partition { updateStrategy["rollingUpdate"] = ["partition": partition] }
        if strategy != nil || partition != nil { spec["updateStrategy"] = updateStrategy }
        return object("StatefulSet", name: "db", generation: generation, spec: spec, status: status)
    }

    private static func daemonSet(
        generation: Any? = 2, observed: Any? = 2, desired: Any? = 4, updated: Any? = 4, available: Any? = 4, strategy: Any? = nil
    ) -> [String: Any] {
        var status: [String: Any] = [:]
        for (key, value) in [("observedGeneration", observed), ("desiredNumberScheduled", desired), ("updatedNumberScheduled", updated), ("numberAvailable", available)] {
            if let value { status[key] = value }
        }
        var spec: [String: Any] = [:]
        if let strategy { spec["updateStrategy"] = ["type": strategy] }
        return object("DaemonSet", name: "logs", generation: generation, spec: spec, status: status)
    }

    private static var objects: [[String: Any]] {
        let late = ["type": "Progressing", "status": "False", "reason": "ProgressDeadlineExceeded"]
        let going = ["type": "Progressing", "status": "True", "reason": "ReplicaSetUpdated"]
        var all: [[String: Any]] = []
        // A Deployment: done, going each way, stuck, paused, unseen.
        all += [
            deployment(), deployment(updated: 1, available: 1), deployment(total: 5), deployment(available: 2), deployment(updated: 0, total: 0, available: 0),
            deployment(wanted: 0, updated: 0, total: 0, available: 0), deployment(wanted: 0, updated: 0, total: 2, available: 0), deployment(wanted: nil, updated: 2, total: 2),
            deployment(wanted: nil, updated: 2, total: 3, available: 2), deployment(wanted: 2, updated: 4, total: 4, available: 4), deployment(generation: 3, observed: 2),
            deployment(generation: 2, observed: 3), deployment(generation: nil, observed: nil), deployment(generation: 1, observed: nil), deployment(conditions: [late]),
            deployment(updated: 1, conditions: [going, late]), deployment(conditions: [late, going]), deployment(conditions: [["type": "Available", "reason": "ProgressDeadlineExceeded"]]),
            deployment(generation: 3, observed: 2, conditions: [late]), deployment(paused: true), deployment(paused: false), deployment(updated: 1, paused: true),
            deployment(paused: true, conditions: [late]), deployment(paused: "true"), deployment(paused: 1), deployment(conditions: nil), deployment(conditions: []),
        ]
        // Numbers as text, fractions, signs, booleans, nonsense.
        all += [
            deployment(wanted: "3", updated: "1", total: "3", available: "1"), deployment(generation: "3", observed: "2"), deployment(wanted: "x"),
            deployment(updated: 2.9), deployment(wanted: 3.5, updated: 3), deployment(updated: true), deployment(wanted: " 3", updated: 1),
            deployment(wanted: "+3", updated: 1), deployment(wanted: -1, updated: 0, total: 0, available: 0), deployment(updated: NSNull()),
            deployment(total: [1]), deployment(generation: 1.5, observed: 1),
        ]
        all.append(object("Deployment", name: nil, generation: nil))
        all.append(object("Deployment", name: 7, spec: ["replicas": 2], status: ["observedGeneration": 2, "updatedReplicas": 1]))
        all.append(["kind": "Deployment"])
        all.append(["kind": "Deployment", "metadata": "web", "spec": [1], "status": "ok"])
        all.append(["kind": "Deployment", "metadata": ["name": "wéb \"quoted\""], "status": ["conditions": "none"]])
        // A StatefulSet.
        all += [
            statefulSet(), statefulSet(ready: 1), statefulSet(observed: 0), statefulSet(observed: nil), statefulSet(generation: 3), statefulSet(wanted: nil, ready: 0),
            statefulSet(updated: 1, updateRevision: "db-8e0"), statefulSet(updateRevision: nil, currentRevision: nil), statefulSet(updateRevision: "db-8e0", currentRevision: nil),
            statefulSet(updated: 1, partition: 1), statefulSet(updated: 2, partition: 1), statefulSet(updated: 0, partition: 5), statefulSet(updated: 1, partition: 0),
            statefulSet(wanted: nil, updated: 0, partition: 2), statefulSet(updated: 1, partition: "1"), statefulSet(updated: 1, partition: -1), statefulSet(strategy: "OnDelete"),
            statefulSet(strategy: "RollingUpdate"), statefulSet(strategy: "rollingupdate"), statefulSet(strategy: 1), statefulSet(observed: 0, strategy: "OnDelete"),
            statefulSet(ready: 1, strategy: "OnDelete", partition: 1), statefulSet(current: nil), statefulSet(ready: "1"), statefulSet(updateRevision: 7, currentRevision: 7),
        ]
        all.append(object("StatefulSet", spec: ["updateStrategy": "OnDelete"], status: ["observedGeneration": 2]))
        all.append(object("StatefulSet", spec: ["updateStrategy": ["rollingUpdate": "1"]], status: ["observedGeneration": 2]))
        // A DaemonSet.
        all += [
            daemonSet(), daemonSet(updated: 2), daemonSet(available: 3), daemonSet(updated: 2, available: 1), daemonSet(generation: 3), daemonSet(observed: nil),
            daemonSet(generation: nil, observed: nil), daemonSet(desired: 0, updated: 0, available: 0), daemonSet(desired: nil), daemonSet(updated: 5, available: 5),
            daemonSet(strategy: "OnDelete"), daemonSet(strategy: "RollingUpdate"), daemonSet(desired: "4", updated: "3"),
        ]
        // Not a workload with a rollout.
        all += [
            object("Pod"), object("ReplicaSet"), object("Rollout"), object("deployment"), ["metadata": ["name": "web"]],
            ["kind": 1, "spec": ["replicas": 1]],
        ]
        return all
    }

    private static func said(_ state: KubeRollout.State) -> String {
        switch state {
        case .complete: "complete"
        case .progressing: "progressing"
        case .waitingForSpec: "waiting-for-spec"
        case .stuck: "stuck"
        case .paused: "paused"
        case .notTracked: "not-tracked"
        }
    }

    func testRolloutsAreSaidAsOvertermSaysThem() {
        let cases = Self.objects.map { object -> Case in
            let answer: Any = KubeRollout.of(object).map { ["state": Self.said($0.state), "message": $0.message, "problem": $0.isProblem] } ?? NSNull()
            return Case(object, answer)
        }
        SharedAnswers.check("kubernetes", "rollout", cases)
    }
}
