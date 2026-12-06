import AppKit

/// Production environments (API-G1): which ones are, the hand mark, and
/// the person's question before a request or a run that changes
/// something there — the environment's name typed. Anywhere else nothing
/// changes: no question.
extension APIWorkspace {
    /// Production by its name, or marked so by hand (`APIEnvironmentMarks`).
    package func isProduction(_ environment: String, in collection: BrunoCollection) -> Bool {
        APIEnvironmentClass.isProduction(environment, marked: marks.isMarked(environment, collection: collection.name))
    }

    /// Marked by hand; production by name is so whatever the mark says.
    package func isMarkedProduction(_ environment: String, in collection: BrunoCollection) -> Bool {
        marks.isMarked(environment, collection: collection.name)
    }

    /// The hand mark, kept in Overterm's folder — the collection's files
    /// are left as they are.
    package func setProduction(_ on: Bool, environment: String, in collection: BrunoCollection) {
        objectWillChange.send()
        marks.setMarked(on, environment: environment, collection: collection.name)
        environmentPicked.send()
    }

    /// The environment Send would use for the request at `url`, when it
    /// is production; nil otherwise.
    package func productionEnvironment(for url: URL) -> (environment: String, collection: BrunoCollection)? {
        guard let collection = collection(containing: url), case .named(let name) = fixed(.panel, for: collection),
            isProduction(name, in: collection)
        else { return nil }
        return (name, collection)
    }

    /// The question a person's Send is asked first, if any: a request
    /// that may change something, to production.
    package func sendQuestion(_ file: BruFile, at url: URL) -> (WriteConfirmation, environment: String)? {
        guard !APIEnvironmentClass.reads(file.method), let target = productionEnvironment(for: url) else { return nil }
        let question = APIEnvironmentClass.sendQuestion(
            method: file.method, request: file.name, environment: target.environment, collection: target.collection.name)
        return (question, target.environment)
    }

    /// The question a person's gRPC Send is asked first, if any: every
    /// call to production — its method says nothing of whether it writes.
    package func grpcQuestion(_ file: BruFile, at url: URL) -> (WriteConfirmation, environment: String)? {
        guard file.isGRPC, let target = productionEnvironment(for: url) else { return nil }
        let question = APIEnvironmentClass.grpcQuestion(
            method: file.grpcMethod, request: file.name.isEmpty ? url.lastPathComponent : file.name, environment: target.environment,
            collection: target.collection.name)
        return (question, target.environment)
    }

    /// Sends the gRPC call in `file`: on production only once it is
    /// confirmed, the environment's name typed, then to the environment
    /// it was asked about.
    package func sendGRPC(_ file: BruFile, at url: URL) {
        guard let (question, environment) = grpcQuestion(file, at: url) else { return dispatchGRPC(file, at: url) }
        guard let confirm = actions?.confirm else { return NSSound.beep() }
        confirm(question) { [weak self] typed in
            guard DestructiveKeys.arms(typed, name: environment) else { return NSSound.beep() }
            self?.dispatchGRPC(file, at: url, environment: .named(environment))
        }
    }

    /// A person's run of `items` in `collection`, asked first on
    /// production when it is a folder or changes something; `go` once
    /// allowed, with the environment fixed as it was asked.
    package func confirmRun(_ items: [APIItem], title: String, in collection: BrunoCollection, go: @escaping (String?) -> Void) {
        let pinned: String? = if case .named(let name) = fixed(.panel, for: collection) { name } else { nil }
        guard let environment = pinned, isProduction(environment, in: collection), APIEnvironmentClass.runAsks(items) else { return go(pinned) }
        let question = APIEnvironmentClass.runQuestion(
            title: title, requests: items.flatMap(\.allRequests), environment: environment, collection: collection.name)
        guard let confirm = actions?.confirm else { return NSSound.beep() }
        confirm(question) { typed in
            guard DestructiveKeys.arms(typed, name: environment) else { return NSSound.beep() }
            go(environment)
        }
    }
}
