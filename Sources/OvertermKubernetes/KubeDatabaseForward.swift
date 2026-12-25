import Foundation

/// A database's port-forward, as `d` starts it and as a saved connection's
/// connect starts it again: one already forwarding there is used, one that
/// stopped begun again on its own port, else a new one — through
/// `KubeForwards`, its process check and can-i. Two that ask at once wait
/// for the one start.
@MainActor
package enum KubeDatabaseForward {
    /// What it goes to, and the port there.
    package struct End: Hashable, Sendable {
        package var context: String
        package var namespace: String
        package var target: KubeForwardTarget
        package var port: Int

        package init(context: String, namespace: String, target: KubeForwardTarget, port: Int) {
            self.context = context
            self.namespace = namespace
            self.target = target
            self.port = port
        }

        package var said: String { "\(target):\(port)" }
    }

    /// The forwards there are to it, the one that forwards first.
    package static func existing(_ end: End, in forwards: KubeForwards) -> [KubeForward] {
        func rank(_ forward: KubeForward) -> Int { forward.isForwarding ? 0 : forward.state.isStopped ? 2 : 1 }
        return forwards.forwards.filter {
            $0.spec.context == end.context && $0.spec.namespace == end.namespace && $0.spec.target == end.target && $0.spec.remotePort == end.port
        }.sorted { rank($0) < rank($1) }
    }

    private struct Key: Hashable {
        var forwards: ObjectIdentifier
        var end: End
    }

    private static var coming: [Key: Task<Result<Int, DatabaseOriginRefusal>, Never>] = [:]

    /// The local port it forwards on, once it does; why not, thrown.
    /// `preferred`: the local port to take while it is free. `mayStart`
    /// is asked before kubectl is started where none runs — production's question.
    package static func up(
        _ end: End, context: KubeContext, forwards: KubeForwards, preferred: Int, pod: String? = nil, tab: UUID? = nil,
        isPortBound: @escaping (Int) -> Bool = { ListeningPorts.isBound($0) }, mayStart: @escaping @MainActor () async -> Bool = { true }
    ) async throws(DatabaseOriginRefusal) -> Int {
        let key = Key(forwards: ObjectIdentifier(forwards), end: end)
        let task =
            coming[key]
            ?? Task {
                await start(end, context: context, forwards: forwards, preferred: preferred, pod: pod, tab: tab, isPortBound: isPortBound, mayStart: mayStart)
            }
        coming[key] = task
        let result = await task.value
        if coming[key] == task { coming[key] = nil }
        return try result.get()
    }

    private static func start(
        _ end: End, context: KubeContext, forwards: KubeForwards, preferred: Int, pod: String?, tab: UUID?, isPortBound: (Int) -> Bool,
        mayStart: @MainActor () async -> Bool
    ) async -> Result<Int, DatabaseOriginRefusal> {
        let id: UUID
        let known = existing(end, in: forwards)
        if let running = known.first(where: { !$0.state.isStopped }) {
            id = running.id
            if running.isForwarding { await forwards.freshen(id) }
            // Waiting for the page to show, or its backoff out.
            if case .restarting? = forwards.forward(id)?.state { forwards.startNow(id) }
        } else {
            guard await mayStart() else {
                return .failure(DatabaseOriginRefusal("Not connected: no port-forward was started to \(end.said) in \(end.context), which is production."))
            }
            if let stopped = known.first(where: {
                forwards.canStartAgain($0.id)
                    && KubeForwardPortChoice.problem($0.spec.localPort, taken: forwards.takenPorts, isBound: isPortBound) == nil
            }) {
                id = stopped.id
                forwards.startAgain(id)
            } else {
                guard let local = KubeForwardPortChoice.free(preferred: preferred, taken: forwards.takenPorts, isBound: isPortBound) else {
                    return .failure(DatabaseOriginRefusal("No free local port came up."))
                }
                id = forwards.start(
                    KubeForwardSpec(
                        context: end.context, namespace: end.namespace, target: end.target, remotePort: end.port, localPort: local, forDatabase: true, tab: tab),
                    in: context, preferring: pod)
            }
        }
        for _ in 0..<300 {
            guard let forward = forwards.forward(id) else { return .failure(DatabaseOriginRefusal("The forward to \(end.said) was stopped.")) }
            if case .stopped(let why) = forward.state { return .failure(DatabaseOriginRefusal("The forward to \(end.said) stopped — \(why)")) }
            if forward.isForwarding { return .success(forward.spec.localPort) }
            try? await Task.sleep(for: .milliseconds(100))
        }
        var why = ""
        if case .restarting(let said)? = forwards.forward(id)?.state { why = " (\(said))" }
        return .failure(DatabaseOriginRefusal("The forward to \(end.said) didn't come up in 30 seconds\(why)."))
    }
}

/// Where a pod's saved connection answers now (`DatabaseOrigin.podResolver`):
/// its forward's local port. Only the person's connect starts one; for
/// anyone else — an agent, a console opened again at launch, a page's
/// timer — a forward already up is used, or none is.
@MainActor
package enum KubeDatabaseOrigin {
    /// Asked before a forward is started to a context marked production;
    /// nil, or refused: none is. Set by the shell.
    package static var askProduction: ((_ what: String, KubeContext) async -> Bool)?

    package static func address(
        of connection: DatabaseConnection, model: KubernetesModel, forwards: KubeForwards, byPerson: Bool,
        isPortBound: @escaping (Int) -> Bool = { ListeningPorts.isBound($0) }
    ) async throws -> DatabaseOriginAddress {
        guard let origin = connection.origin, case .pod(let pod)? = origin.place else {
            return DatabaseOriginAddress(host: connection.host, port: connection.port ?? 0)
        }
        if !byPerson {
            guard let forward = running(pod, in: forwards) else {
                throw DatabaseOriginRefusal(
                    "It is reached through a port-forward to \(origin.said), which isn't running: only you start one — connect from the Database panel.")
            }
            return DatabaseOriginAddress(host: KubeForwardAddress.host(for: forward.spec.address), port: forward.spec.localPort)
        }
        guard model.enabled else { throw DatabaseOriginRefusal("\(origin.said) is in a cluster, and Kubernetes is off in Settings ▸ Kubernetes.") }
        if !model.contextsRead {
            model.reloadContexts()
            for _ in 0..<100 where !model.contextsRead { try await Task.sleep(for: .milliseconds(50)) }
        }
        guard let context = model.contexts.context(named: pod.context) else {
            throw DatabaseOriginRefusal("\(pod.context) is no longer in the kubeconfig, so \(origin.said) can't be reached.")
        }
        if let refused = KubeProcessCheck.rule(.portForward, for: context).refused { throw DatabaseOriginRefusal(refused) }
        let target: KubeForwardTarget
        switch pod.owner {
        case .deployment: target = .deployment(pod.name)
        case .service: target = .service(pod.name)
        case .pod: target = .pod(pod.name)
        case .statefulset: target = .pod(try await member(pod, context: context, model: model))
        }
        let port = try await KubeDatabaseForward.up(
            KubeDatabaseForward.End(context: pod.context, namespace: pod.namespace, target: target, port: pod.port), context: context, forwards: forwards,
            preferred: connection.port ?? pod.port, pod: pod.pod, isPortBound: isPortBound,
            mayStart: {
                guard context.isProduction else { return true }
                return await askProduction?("\(target):\(pod.port) in \(pod.namespace)", context) ?? false
            })
        return DatabaseOriginAddress(host: KubeForwardAddress.loopback, port: port)
    }

    /// One already forwarding to it — for a StatefulSet's, to any of its pods.
    package static func running(_ pod: DatabaseOrigin.Pod, in forwards: KubeForwards) -> KubeForward? {
        forwards.forwards.first { forward in
            guard forward.isForwarding, forward.spec.context == pod.context, forward.spec.namespace == pod.namespace, forward.spec.remotePort == pod.port else {
                return false
            }
            switch (pod.owner, forward.spec.target) {
            case (.deployment, .deployment(let name)), (.service, .service(let name)), (.pod, .pod(let name)): return name == pod.name
            case (.statefulset, .pod(let name)): return isMember(name, of: pod.name)
            default: return false
            }
        }
    }

    /// `db-0`, `db-12` of `db`.
    package nonisolated static func isMember(_ pod: String, of set: String) -> Bool {
        pod.hasPrefix(set + "-") && pod.dropFirst(set.count + 1).allSatisfy(\.isNumber) && pod.count > set.count + 1
    }

    /// A StatefulSet's pod to forward to: the one it was made from while it is ready, else its first that is.
    private static func member(_ pod: DatabaseOrigin.Pod, context: KubeContext, model: KubernetesModel) async throws -> String {
        guard let client = model.client(for: context.name) else { throw DatabaseOriginRefusal("Kubernetes is off, or \(context.name) is gone.") }
        do {
            return try await readyMember(of: pod.name, preferring: pod.pod, namespace: pod.namespace, client: client)
        } catch let refusal as DatabaseOriginRefusal {
            throw refusal
        } catch {
            throw DatabaseOriginRefusal("Couldn't read sts/\(pod.name) in \(pod.namespace): \(KubernetesModel.said(error))")
        }
    }

    package static func readyMember(of set: String, preferring pod: String?, namespace: String, client: KubeClient) async throws -> String {
        guard let object = try await KubeForwards.objectJSON(client, .statefulSets, namespace, set) else {
            throw DatabaseOriginRefusal("sts/\(set) is gone from \(namespace).")
        }
        guard let selector = KubeForwardResolve.labelSelector((object["spec"] as? [String: Any])?["selector"] as? [String: Any]) else {
            throw DatabaseOriginRefusal("sts/\(set) has no selector Overterm can read.")
        }
        let pods = try await KubeForwards.items(client, KubeResourceKind.pods.path(namespace: namespace), labelSelector: selector)
        let ready = KubeForwardResolve.readyPods(pods).filter { isMember($0, of: set) }
        func ordinal(_ name: String) -> Int { Int(name.dropFirst(set.count + 1)) ?? .max }
        guard let found = KubeForwardResolve.pick(ready.sorted { ordinal($0) < ordinal($1) }, previous: pod) else {
            throw DatabaseOriginRefusal("sts/\(set) has no ready pod.")
        }
        return found
    }
}
