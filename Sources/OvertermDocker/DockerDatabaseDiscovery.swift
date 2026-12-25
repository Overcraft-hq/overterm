import Combine
import Foundation

/// The database containers among the engine's, for the Database panel's
/// Found Here (`DatabaseModel.discoveryStorage`): from the list alone, by
/// Open in Database's own rule (`DockerDatabaseGuess`) — an inspect waits
/// for the press. What only an inspect could tell — an image listed by its
/// ID, one built under a name and a service that say nothing — isn't
/// listed; `d` on the container still opens it.
package enum DockerDatabaseDiscovery {
    /// Pure. A one-off (`compose run`) and a Kubernetes pod's containers
    /// (Docker Desktop's cluster) are nobody's database to connect to here.
    package static func found(_ containers: [ContainerSummary], endpoint: DockerEndpoint? = nil) -> [FoundDatabase] {
        containers.compactMap { container in
            guard !container.isOneOff, container.labels["io.kubernetes.pod.name"] == nil, let (kind, _) = DockerDatabaseGuess.kind(of: container) else {
                return nil
            }
            var address: DatabaseConnection?
            let state: FoundDatabase.State
            switch DockerDatabaseGuess.find(container, env: [], endpoint: endpoint) {
            case .success(let guess):
                address = guess.connection
                // No connection's: the same list twice is the same.
                address?.id = UUID(uuid: (0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0))
                state = .running
            case .failure(.notRunning(.paused)): state = .paused
            case .failure(.notRunning(.restarting)): state = .restarting
            case .failure(.notRunning): state = .stopped
            case .failure(.notPublished(_, let port, let instead)): state = .notPublished(instead.isEmpty ? nil : port)
            case .failure(.network), .failure(.hostLoopback): state = .notPublished(nil)
            case .failure(.notADatabase): return nil
            }
            let files = container.labels["com.docker.compose.project.config_files"]?.split(separator: ",").map(String.init) ?? []
            return FoundDatabase(
                id: container.Id, name: DockerDatabaseGuess.connectionName(container), kind: kind, title: DockerDatabaseGuess.title(kind), state: state,
                folders: container.composeProject == nil ? [] : ([container.composeWorkingDir].compactMap { $0 } + files).map(DatabaseCheckouts.key),
                address: address, origin: DockerDatabaseGuess.origin(of: container, endpoint: endpoint))
        }
    }

    /// The model's containers, now and at each change, while the panel
    /// shows. It only looks (`DockerModel.look`): no poll, no VM woken, no
    /// ssh opened, and an engine that isn't there is an empty list.
    @MainActor package static func follow(_ docker: DockerModel, _ tell: @escaping @MainActor ([FoundDatabase]) -> Void) -> AnyCancellable {
        docker.look()
        // @Published fires before the value lands: the emitted ones.
        let changes = docker.$containers.combineLatest(docker.$endpoint)
            .removeDuplicates { $0.0 == $1.0 && $0.1 == $1.1 }
            .sink { containers, endpoint in MainActor.assumeIsolated { tell(found(containers, endpoint: endpoint)) } }
        return AnyCancellable {
            changes.cancel()
            MainActor.assumeIsolated { docker.endLook() }
        }
    }
}
