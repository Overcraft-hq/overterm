import Foundation

/// A rollout or a GitOps object followed until it settles (K8S-N1): one a
/// write started (a restart, a scale, a resume, an apply) or Follow Rollout
/// asked for, or the rail's "has this branch reached the cluster" line
/// following a Flux Kustomization or an Argo CD Application until it
/// applies the checkout's commit. When it settles the tab it began in is
/// marked — done, or failed with Ask Why —, and the follow ends. Pure.
package struct KubeFollow: Identifiable, Equatable, Sendable {
    package enum Target: Equatable, Sendable {
        /// Until the workload's rollout is complete (`KubeRollout`).
        case rollout
        /// Until the object applies `commit` (a whole SHA) or one after it,
        /// as `checkout`'s git says.
        case commit(String, checkout: String)
    }

    package var id: UUID
    package var ref: KubeObjectRef
    package var target: Target
    package var startedAt: Date
    /// When it stops waiting and says it didn't settle.
    package var deadline: Date
    /// The tab it was started from (`Tab.id`), which its end marks.
    package var origin: UUID?

    package init(id: UUID = UUID(), ref: KubeObjectRef, target: Target, startedAt: Date, deadline: Date? = nil, origin: UUID? = nil) {
        self.id = id
        self.ref = ref
        self.target = target
        self.startedAt = startedAt
        self.deadline = deadline ?? startedAt.addingTimeInterval(Self.longest(target))
        self.origin = origin
    }

    /// A rollout: 15 minutes (a Deployment's own progress deadline is ten
    /// by default, and says stuck itself). A commit: 30 — a GitOps tool
    /// polls its repository every few minutes.
    package static func longest(_ target: Target) -> TimeInterval {
        switch target {
        case .rollout: 15 * 60
        case .commit: 30 * 60
        }
    }

    /// How often it is read: a GET each time.
    package var interval: Duration {
        switch target {
        case .rollout: .seconds(3)
        case .commit: .seconds(10)
        }
    }

    /// The kinds whose rollout can be followed.
    package static func followsRollout(_ kind: KubeResourceKind) -> Bool {
        kind.group == "apps" && ["deployments", "statefulsets", "daemonsets"].contains(kind.resource)
    }

    /// `deploy/web`, `sts/db`, `ds/agent`, `Kustomization acme-apps`.
    package var object: String { Self.object(ref) }

    package static func object(_ ref: KubeObjectRef) -> String {
        switch (ref.kind.group, ref.kind.resource) {
        case ("apps", "deployments"): "deploy/" + ref.name
        case ("apps", "statefulsets"): "sts/" + ref.name
        case ("apps", "daemonsets"): "ds/" + ref.name
        case ("", "pods"): "pod/" + ref.name
        default: "\(ref.kind.kind) \(ref.name)"
        }
    }

    /// What it says while it goes: "Following deploy/web's rollout".
    package var said: String {
        switch target {
        case .rollout: "Following \(object)'s rollout"
        case .commit(let commit, _): "Following \(object) until it applies \(commit.prefix(7))"
        }
    }

    /// Where: `fake-dev · shop`.
    package var place: String { ref.context + (ref.namespace.map { " · " + $0 } ?? "") }

    /// Same object, same target: started again, it isn't started twice.
    package func sameAs(_ other: KubeFollow) -> Bool { ref == other.ref && target == other.target }
}

/// How a follow ended. `reason`, when there is one, makes the end a mark
/// Ask Why can ask about (a Deployment's, an Argo CD or Flux object's).
package struct KubeFollowEnd: Equatable, Sendable {
    package var text: String
    package var failed: Bool
    package var reason: String?

    package init(_ text: String, failed: Bool, reason: String? = nil) {
        self.text = text
        self.failed = failed
        self.reason = reason
    }

    /// Whether the end leaves something to ask an agent about.
    package var asksWhy: Bool { failed && reason != nil }

    /// A rollout read now; nil while it goes on (and before the deadline).
    package static func rollout(_ rollout: KubeRollout?, _ follow: KubeFollow, now: Date) -> KubeFollowEnd? {
        let where_ = " — \(follow.place)"
        guard let rollout else { return KubeFollowEnd("\(follow.object) has no rollout to follow\(where_)", failed: true) }
        switch rollout.state {
        case .complete:
            return KubeFollowEnd("\(follow.object) rolled out\(where_)", failed: false)
        case .stuck:
            return KubeFollowEnd("\(follow.object) rollout stuck: \(rollout.message)\(where_)", failed: true, reason: "ProgressDeadlineExceeded")
        case .paused:
            return KubeFollowEnd("\(follow.object) is paused: its rollout waits until it is resumed\(where_)", failed: true)
        case .notTracked:
            return KubeFollowEnd("\(follow.object): \(rollout.message)\(where_)", failed: true)
        case .progressing, .waitingForSpec:
            guard now >= follow.deadline else { return nil }
            let minutes = Int(follow.deadline.timeIntervalSince(follow.startedAt) / 60)
            return KubeFollowEnd(
                "\(follow.object) still rolling out after \(minutes) min: \(rollout.message)\(where_)", failed: true, reason: "RolloutNotFinished")
        }
    }

    /// Whether git says a commit holds the target: it, or one after it.
    package enum Holds: Equatable, Sendable { case yes, no, unknown }

    /// A GitOps object read now, given whether what it applied and what it
    /// tried hold the target; nil while it hasn't (and before the deadline).
    package static func commit(
        _ follow: KubeFollow, applied: Holds, appliedShown: String?, attempted: Holds?, attemptReason: String?, now: Date
    ) -> KubeFollowEnd? {
        guard case .commit(let commit, _) = follow.target else { return nil }
        let short = String(commit.prefix(7))
        let where_ = " — \(follow.place)"
        if applied == .yes { return KubeFollowEnd("\(follow.object) applied \(short)\(where_)", failed: false) }
        if attempted == .yes {
            let why = attemptReason.map { ": \($0)" } ?? ""
            return KubeFollowEnd(
                "\(follow.object) tried \(short) and failed\(why)\(appliedShown.map { "; \($0) is still applied" } ?? "")\(where_)", failed: true,
                reason: attemptReason ?? "Failed")
        }
        guard now >= follow.deadline else { return nil }
        let minutes = Int(follow.deadline.timeIntervalSince(follow.startedAt) / 60)
        return KubeFollowEnd(
            "\(follow.object) hasn't applied \(short) after \(minutes) min\(appliedShown.map { " (it has \($0))" } ?? "")\(where_)", failed: true,
            reason: "NotApplied")
    }

    /// The object went while it was followed.
    package static func gone(_ follow: KubeFollow) -> KubeFollowEnd {
        KubeFollowEnd("\(follow.object) was deleted while it was followed — \(follow.place)", failed: true)
    }

    /// It couldn't be read, again and again: the follow gives up.
    package static func unreadable(_ follow: KubeFollow, _ why: String) -> KubeFollowEnd {
        KubeFollowEnd("Stopped following \(follow.object): \(why) — \(follow.place)", failed: true)
    }
}
