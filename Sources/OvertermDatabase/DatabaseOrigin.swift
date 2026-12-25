import Foundation

/// Where a saved connection came from: a compose service, a container, or
/// what a pod belongs to. Its address is looked up there at each connect,
/// for the port it was saved with moves: a container made again, a stack
/// brought up on free ports, a forward started again. Kept in
/// `connections.json` as an optional field an older version passes over;
/// names alone, never a secret. One this version can't read is written
/// back as it was, and connects to the address saved.
package struct DatabaseOrigin: Codable, Hashable, Sendable {
    package enum Place: Hashable, Sendable {
        /// `folder`: the project's working folder, `DatabaseCheckouts.key`; empty when its labels say none.
        case compose(project: String, service: String, folder: String)
        /// One of no compose project, by its name.
        case container(name: String)
        case pod(Pod)
    }

    /// What a database's pod belongs to, and the port it listens on there.
    package struct Pod: Hashable, Sendable {
        package enum Owner: String, Sendable, CaseIterable {
            case deployment, statefulset, service, pod
        }

        package var context: String
        package var namespace: String
        package var owner: Owner
        package var name: String
        /// A StatefulSet's: the pod it was made from, forwarded to while it is ready.
        package var pod: String?
        /// The pod's port, or the Service's.
        package var port: Int

        package init(context: String, namespace: String, owner: Owner, name: String, pod: String? = nil, port: Int) {
            self.context = context
            self.namespace = namespace
            self.owner = owner
            self.name = name
            self.pod = pod
            self.port = port
        }
    }

    /// As the file has it, and as it is written back.
    private let written: JSONValue
    /// Nil: written by a newer version, or by hand, in a way this one can't read.
    package let place: Place?
    /// The remote engine's host a container is on; nil for this Mac's.
    package let engine: String?

    package init(_ place: Place, engine: String? = nil) {
        var object: [String: JSONValue] = [:]
        switch place {
        case .compose(let project, let service, let folder):
            object = ["kind": "compose", "project": .string(project), "service": .string(service)]
            if !folder.isEmpty { object["folder"] = .string(folder) }
        case .container(let name): object = ["kind": "container", "name": .string(name)]
        case .pod(let pod):
            object = [
                "kind": "pod", "context": .string(pod.context), "namespace": .string(pod.namespace), "owner": .string(pod.owner.rawValue),
                "name": .string(pod.name), "port": .int(pod.port),
            ]
            if let name = pod.pod { object["pod"] = .string(name) }
        }
        if let engine { object["engine"] = .string(engine) }
        written = .object(object)
        self.place = place
        self.engine = engine
    }

    package init(from decoder: Decoder) throws {
        written = try JSONValue(from: decoder)
        (place, engine) = Self.read(written)
    }

    package func encode(to encoder: Encoder) throws { try written.encode(to: encoder) }

    private static func read(_ written: JSONValue) -> (Place?, String?) {
        guard case .object(let object) = written else { return (nil, nil) }
        func text(_ key: String) -> String? {
            guard case .string(let value)? = object[key], !value.isEmpty else { return nil }
            return value
        }
        var place: Place?
        switch text("kind") {
        case "compose":
            if let project = text("project"), let service = text("service") {
                place = .compose(project: project, service: service, folder: text("folder") ?? "")
            }
        case "container": place = text("name").map { .container(name: $0) }
        case "pod":
            if let context = text("context"), let namespace = text("namespace"), let owner = text("owner").flatMap(Pod.Owner.init(rawValue:)),
                let name = text("name"), case .int(let port)? = object["port"], (1...65535).contains(port)
            {
                place = .pod(Pod(context: context, namespace: namespace, owner: owner, name: name, pod: text("pod"), port: port))
            }
        default: break
        }
        return (place, text("engine"))
    }

    /// The same database: its project, service and folder, its container's
    /// name, or the pod's owner and port — whichever of the owner's pods.
    package func isSame(as other: DatabaseOrigin?) -> Bool {
        guard let place, let other, let theirs = other.place else { return false }
        if case .pod(var ours) = place, case .pod(var their) = theirs {
            ours.pod = nil
            their.pod = nil
            return ours == their
        }
        return place == theirs && engine == other.engine
    }

    /// The compose project's folder and service, for the checkout it is in — a remote engine's is no folder here.
    package var stack: (folder: String, service: String)? {
        guard engine == nil, case .compose(_, let service, let folder)? = place, !folder.isEmpty else { return nil }
        return (folder, service)
    }

    /// Reached through a port-forward, which only the person starts.
    package var isPod: Bool { if case .pod? = place { true } else { false } }

    /// Its name, as a row's help says it: "shop db", "deploy/db in shop · dev".
    package var said: String {
        let there = engine.map { " on \($0)" } ?? ""
        switch place {
        case .compose(let project, let service, _)?: return "\(project) \(service)\(there)"
        case .container(let name)?: return name + there
        case .pod(let pod)?:
            let word =
                switch pod.owner {
                case .deployment: "deploy/"
                case .statefulset: "sts/"
                case .service: "svc/"
                case .pod: "pod/"
                }
            return "\(word)\(pod.name) in \(pod.namespace) · \(pod.context)"
        case nil: return "a place only a newer Overterm knows"
        }
    }

    /// What the form says of it.
    package var formNote: String {
        switch place {
        case .pod?: "From \(said). Its port-forward is started again when you connect; another host or port here lets that go."
        case nil: "From \(said): it connects to the address here."
        default: "From \(said). Its port is looked up at each connect; another host or port here lets that go."
        }
    }

    /// Who looks a place up — Docker's feature and Kubernetes', at install,
    /// as the other hooks are. `byPerson`: the person's own connect, the
    /// only one that starts a port-forward or opens a remote engine's ssh.
    package typealias Resolver = @MainActor (_ connection: DatabaseConnection, _ byPerson: Bool) async throws -> DatabaseOriginAddress
    package nonisolated(unsafe) static var containerResolver: Resolver?
    package nonisolated(unsafe) static var podResolver: Resolver?

    /// The connection at its origin's address now — itself without one, or with one unread here.
    @MainActor package static func resolved(_ connection: DatabaseConnection, byPerson: Bool) async throws -> DatabaseConnection {
        guard let origin = connection.origin, let place = origin.place else { return connection }
        let resolver: Resolver?
        if case .pod = place { resolver = podResolver } else { resolver = containerResolver }
        guard let resolver else { throw DatabaseOriginRefusal("\(origin.said) can't be looked up in this build of Overterm.") }
        let address = try await resolver(connection, byPerson)
        var there = connection
        there.host = address.host
        there.port = address.port
        return there
    }
}

/// Where an origin's database answers now.
package struct DatabaseOriginAddress: Equatable, Sendable {
    package var host: String
    package var port: Int

    package init(host: String, port: Int) {
        self.host = host
        self.port = port
    }
}

/// Something to do about a database that can't be reached, beside Retry.
package struct DatabaseOriginStep: Equatable, Sendable {
    package let title: String
    /// Does it; `again` connects once more, called when it may answer now.
    package let perform: @MainActor @Sendable (_ again: @escaping @MainActor () -> Void) -> Void

    package init(_ title: String, perform: @escaping @MainActor @Sendable (_ again: @escaping @MainActor () -> Void) -> Void) {
        self.title = title
        self.perform = perform
    }

    package static func == (a: DatabaseOriginStep, b: DatabaseOriginStep) -> Bool { a.title == b.title }
}

/// Why an origin gives no address: a sentence, and what can be done.
package struct DatabaseOriginRefusal: LocalizedError, Equatable, Sendable {
    package let words: String
    package let steps: [DatabaseOriginStep]

    package init(_ words: String, steps: [DatabaseOriginStep] = []) {
        self.words = words
        self.steps = steps
    }

    package var errorDescription: String? { words }
}
