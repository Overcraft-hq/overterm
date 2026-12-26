import Foundation

/// What an object `d` was pressed on is, for its database: whose template
/// or pod names the image, what a forward goes to, and what a saved
/// connection remembers.
package struct KubeDatabasePlace {
    /// The pod, or a workload's template read as one.
    package var pod: [String: Any]
    /// The connection's name: the workload's, or the pod's own.
    package var name: String
    package var owner: DatabaseOrigin.Pod.Owner
    package var ownerName: String
    /// The pod pressed on, or a StatefulSet's to forward to.
    package var podName: String?
    /// A Service's object, for the port of its own that goes to the database's.
    package var service: [String: Any]?

    /// Read with GETs only; a refusal is thrown in words.
    @MainActor package static func find(_ ref: KubeObjectRef, _ object: [String: Any], namespace: String, client: KubeClient) async throws -> KubeDatabasePlace {
        switch ref.kind.fullName {
        case "deployments.apps":
            return KubeDatabasePlace(pod: KubeDatabase.podLike(object), name: ref.name, owner: .deployment, ownerName: ref.name)
        case "statefulsets.apps":
            let place = KubeDatabasePlace(pod: KubeDatabase.podLike(object), name: ref.name, owner: .statefulset, ownerName: ref.name)
            // One that runs no database is said so, not that it has no ready pod.
            guard KubeDatabase.detect(place.pod) != nil else { return place }
            var there = place
            there.podName = try await KubeDatabaseOrigin.readyMember(of: ref.name, preferring: nil, namespace: namespace, client: client)
            return there
        case "services":
            for name in try await KubeForwards.endpointPods(client, namespace: namespace, service: ref.name) {
                guard let pod = try await KubeForwards.objectJSON(client, .pods, namespace, name) else { continue }
                return KubeDatabasePlace(pod: pod, name: ref.name, owner: .service, ownerName: ref.name, podName: name, service: object)
            }
            throw DatabaseOriginRefusal("svc/\(ref.name) has no ready pod, so what runs behind it isn't known.")
        default:
            var place = KubeDatabasePlace(pod: object, name: ref.name, owner: .pod, ownerName: ref.name, podName: ref.name)
            switch KubeDatabase.controller(of: object) {
            case (.statefulset, let set)?:
                place.owner = .statefulset
                place.ownerName = set
            case (.deployment, let deployment)?:
                // A ReplicaSet of anything else (an Argo Rollout) leaves it the pod's.
                guard KubeDatabase.detect(object) != nil, (try? await KubeForwards.objectJSON(client, .deployments, namespace, deployment)) ?? nil != nil else {
                    break
                }
                place.owner = .deployment
                place.ownerName = deployment
                place.name = deployment
            default: break
            }
            return place
        }
    }

    /// What a forward goes to for `target`, and the port there; nil when a
    /// Service has no port that goes to the database's.
    package func end(for target: KubeDatabaseTarget, context: String, namespace: String) -> KubeDatabaseForward.End? {
        var port = target.port
        let to: KubeForwardTarget
        switch owner {
        case .deployment: to = .deployment(ownerName)
        case .statefulset, .pod: to = .pod(podName ?? ownerName)
        case .service:
            guard let service else { return nil }
            let offered = KubeForwardPortOption.offered(by: service, target: .service(ownerName)).map(\.port)
            guard let own = offered.first(where: { KubeForwardResolve.targetPort(service: service, port: $0, pod: pod) == target.port }) else { return nil }
            port = own
            to = .service(ownerName)
        }
        return KubeDatabaseForward.End(context: context, namespace: namespace, target: to, port: port)
    }
}

extension KubeDatabase {
    /// A workload's template read as a pod; a pod itself.
    package static func podLike(_ object: [String: Any]) -> [String: Any] {
        guard let template = (object["spec"] as? [String: Any])?["template"] as? [String: Any] else { return object }
        return template
    }

    /// What keeps a pod: its StatefulSet, or its Deployment by its
    /// ReplicaSet's name without the template's hash. Nil for any other. Pure.
    package static func controller(of pod: [String: Any]) -> (DatabaseOrigin.Pod.Owner, String)? {
        let metadata = pod["metadata"] as? [String: Any] ?? [:]
        guard let owner = (metadata["ownerReferences"] as? [[String: Any]] ?? []).first(where: { $0["controller"] as? Bool == true }),
            let name = owner["name"] as? String, !name.isEmpty
        else { return nil }
        switch owner["kind"] as? String {
        case "StatefulSet": return (.statefulset, name)
        case "ReplicaSet":
            guard let hash = (metadata["labels"] as? [String: Any])?["pod-template-hash"] as? String, name.hasSuffix("-" + hash) else { return nil }
            let deployment = String(name.dropLast(hash.count + 1))
            return deployment.isEmpty ? nil : (.deployment, deployment)
        default: return nil
        }
    }

    /// The kind a Service's ports look like, for offering the verb: only
    /// its pods' image says, which the press reads. Pure.
    package static func likely(service: [String: Any]) -> DatabaseKind? {
        let ports = KubeForwardPortOption.offered(by: service, target: .service(""))
        for kind in [DatabaseKind.postgres, .mysql, .clickhouse, .redis, .mongodb] {
            guard let usual = kind.defaultPort else { continue }
            if ports.contains(where: { $0.port == usual || $0.targetPort == String(usual) }) { return kind }
        }
        return nil
    }
}
