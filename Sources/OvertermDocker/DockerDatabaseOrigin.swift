import AppKit

/// Where a saved connection's container answers now
/// (`DatabaseOrigin.containerResolver`): found again by its compose service
/// and folder, or its name — never by the port it was saved with, which
/// another project's may hold by now. One that is gone, stopped or
/// publishes nothing is said, with what can be done, and nothing is
/// connected to instead.
package enum DockerDatabaseOrigin {
    /// Start and Unpause from the refusal, asked as Docker's page asks:
    /// the shell's front window (`guardedAct`). `done` once it ran.
    @MainActor package static var act: ((DockerEngine.ContainerAction, ContainerSummary, _ done: @escaping @MainActor () -> Void) -> Void)?

    /// Which of the containers an origin is: running ones first — a
    /// scaled service's, one left from before —, then the newest. Pure.
    package static func container(of origin: DatabaseOrigin, in containers: [ContainerSummary]) -> ContainerSummary? {
        let own = containers.filter { container in
            guard !container.isOneOff else { return false }
            switch origin.place {
            case .compose(let project, let service, let folder):
                guard container.composeProject == project, container.composeService == service else { return false }
                let there = DockerDatabaseGuess.composeFolder(of: container)
                return folder.isEmpty || there.isEmpty || folder == there
            case .container(let name): return container.name == name
            case .pod, nil: return false
            }
        }
        func rank(_ container: ContainerSummary) -> Int {
            container.state != .running ? 2 : PublishedPort.of(container.Ports ?? []).isEmpty ? 1 : 0
        }
        return own.min { rank($0) == rank($1) ? $0.Created > $1.Created : rank($0) < rank($1) }
    }

    /// What is said when no container is the origin's. Pure.
    package static func gone(_ origin: DatabaseOrigin, in containers: [ContainerSummary]) -> String {
        guard case .compose(let project, let service, let folder) = origin.place else {
            return "The container \(origin.said) is gone from Docker, so its database can't be reached: make it again under that name, or edit the connection."
        }
        let elsewhere = containers.first { $0.composeProject == project && $0.composeService == service && !$0.isOneOff }
        if let elsewhere {
            let there = (DockerDatabaseGuess.composeFolder(of: elsewhere) as NSString).abbreviatingWithTildeInPath
            return "The \(origin.said) running now is \(there)'s, not \((folder as NSString).abbreviatingWithTildeInPath)'s, which this connection is of."
        }
        let at = folder.isEmpty ? "" : " in \((folder as NSString).abbreviatingWithTildeInPath)"
        return "\(project) has no \(service) container now, so its database can't be reached: bring it up (docker compose up -d)\(at), then connect again."
    }

    @MainActor package static func address(of connection: DatabaseConnection, docker: DockerModel, byPerson: Bool) async throws -> DatabaseOriginAddress {
        guard let origin = connection.origin else { return DatabaseOriginAddress(host: connection.host, port: connection.port ?? 0) }
        guard let target = docker.target else {
            throw DatabaseOriginRefusal("\(origin.said) is a container, and Docker is off in Settings ▸ Docker, so its port can't be looked up.")
        }
        guard target.remoteHost == origin.engine else {
            let there = origin.engine.map { "the engine on \($0)" } ?? "this Mac's engine"
            throw DatabaseOriginRefusal(
                "\(origin.said) is on \(there), and Overterm is on \(target.remoteHost.map { "the one on \($0)" } ?? "this Mac's"): switch engines on Docker's page, then connect again.")
        }
        if case .ssh = target.address, !byPerson, !docker.isWatching {
            throw DatabaseOriginRefusal("The Docker engine \(origin.said) is on isn't connected: connect from the Database panel, or open Docker's page.")
        }
        // The list alone, while this looks: no poll, no VM woken.
        docker.look()
        defer { docker.endLook() }
        let engine = try await engine(docker, for: origin, byPerson: byPerson)
        let containers: [ContainerSummary]
        do {
            containers = try await engine.containers(all: true)
        } catch {
            throw DatabaseOriginRefusal("Docker's containers couldn't be read, so \(origin.said) can't be found: \(error.localizedDescription)")
        }
        guard let container = container(of: origin, in: containers) else { throw DatabaseOriginRefusal(gone(origin, in: containers)) }
        let detail: ContainerDetail
        do {
            detail = try await engine.container(container.Id)
        } catch {
            throw DatabaseOriginRefusal("Couldn't read \(container.name): \(error.localizedDescription)")
        }
        switch DockerDatabaseGuess.find(container, env: detail.env, endpoint: target, reference: detail.Config.Image, detail: detail) {
        case .success(let guess):
            guard family(guess.connection.kind) == family(connection.kind), let port = guess.connection.port else {
                throw DatabaseOriginRefusal(
                    "\(container.name) runs \(DockerDatabaseGuess.title(guess.connection.kind)) now, not \(DockerDatabaseGuess.title(connection.kind)).")
            }
            return DatabaseOriginAddress(host: guess.connection.host, port: port)
        case .failure(let refusal):
            throw DatabaseOriginRefusal(
                refusal.said(of: container, place: target.remoteHost ?? "this Mac", keys: false), steps: refusal.steps(for: container).compactMap { step($0, container, docker) })
        }
    }

    /// MariaDB answers as MySQL, and an image may go from one to the other.
    private static func family(_ kind: DatabaseKind) -> DatabaseKind { kind == .mariadb ? .mysql : kind }

    /// The engine, once it answers: waited for while it connects. A remote
    /// one's ssh is opened for the person alone.
    @MainActor private static func engine(_ docker: DockerModel, for origin: DatabaseOrigin, byPerson: Bool) async throws -> DockerEngine {
        if byPerson {
            // One given up on is asked again now, not at its next retry.
            if case .down = docker.connection { docker.reconnect() } else if !docker.isWatching { docker.start() }
        }
        let deadline = ContinuousClock.now + .seconds(12)
        while true {
            if docker.connection.isRunning, let engine = docker.engine { return engine }
            if case .down(let why) = docker.connection {
                throw DatabaseOriginRefusal("\(why) \(origin.said) is a container there: start Docker, then connect again.")
            }
            guard ContinuousClock.now < deadline else {
                throw DatabaseOriginRefusal("Docker didn't answer, so \(origin.said) can't be found: start it, then connect again.")
            }
            try await Task.sleep(for: .milliseconds(50))
        }
    }

    @MainActor private static func step(_ step: DockerDatabaseGuess.Step, _ container: ContainerSummary, _ docker: DockerModel) -> DatabaseOriginStep? {
        switch step {
        case .start, .unpause:
            guard act != nil else { return nil }
            return DatabaseOriginStep(step.title) { again in
                act?(step == .start ? .start : .unpause, container) {
                    Task {
                        await settled(container.Id, docker)
                        again()
                    }
                }
            }
        case .copyPorts(let line):
            return DatabaseOriginStep(step.title) { _ in
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(line, forType: .string)
            }
        case .client: return nil
        }
    }

    /// Started: until its healthcheck, where it has one, says it answers.
    @MainActor private static func settled(_ id: String, _ docker: DockerModel) async {
        docker.look()
        defer { docker.endLook() }
        for _ in 0..<60 {
            await docker.reload()
            if let now = docker.container(id), now.state == .running, now.health != "starting" { return }
            try? await Task.sleep(for: .milliseconds(500))
        }
    }
}
