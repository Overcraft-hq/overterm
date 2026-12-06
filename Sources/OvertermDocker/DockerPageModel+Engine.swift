import Foundation

/// What a write asks first on the engine Overterm is connected to
/// (DOCK-G1): nothing more on a local or remote engine that isn't
/// production; on production a plain question for stop and restart, the
/// engine's name typed for remove, down, Clean Up and a shell inside a
/// container; nothing at all where its `docker.engines` entry sets
/// `writable: false`.
extension DockerPageModel {
    /// The engine connected now, as its writes see it.
    package var engineGuard: DockerEngineGuard? { docker.engineGuard }

    /// Why nothing was done, said where the person looks: the page's
    /// banner while it shows, else an alert.
    func refuse(_ title: String, _ why: String) {
        if visible { error = why } else { actions?.alert(title, why) }
    }

    /// `then` once `write` may go: at once where nothing more is asked,
    /// after a plain question or the name typed on production, never on a
    /// read-only engine. `title`, `detail` and `button` are the question's.
    package func guarded(_ write: DockerWrite, _ title: String, _ detail: String, _ button: String, _ then: @escaping () -> Void) {
        guard let engine = engineGuard else { return then() }
        switch engine.gate(write) {
        case .none: then()
        case .refused(let why): refuse(title, why)
        case .plain: actions?.confirm(title, engine.questionScope + "\n" + detail, button, then)
        case .typed(let name):
            let destroys = write != .exec
            if let typed = actions?.confirmTyped {
                typed(title, detail, button, name, destroys, then)
            } else {
                actions?.confirmDestroying(title, engine.questionScope + "\n" + detail, button, then)
            }
        }
    }

    /// A deleting write's question: today's on an engine that isn't
    /// production (`confirmDestroying`, which says which engine), the
    /// name typed on production, refused on a read-only one.
    package func askDestroying(_ write: DockerWrite, _ title: String, _ detail: String, _ button: String, _ then: @escaping () -> Void) {
        guard let engine = engineGuard, engine.gate(write) != .none else {
            actions?.confirmDestroying(title, detail, button, then)
            return
        }
        guarded(write, title, detail, button, then)
    }

    /// A container verb through the engine, asked as its class says.
    package func guardedAct(
        _ action: DockerEngine.ContainerAction, on containers: [ContainerSummary], _ perform: @escaping (DockerEngine.ContainerAction) -> Void
    ) {
        guard !containers.isEmpty else { return }
        let subject = containers.count == 1 ? "“\(containers[0].name)”" : "\(containers.count) containers"
        let name = engineGuard?.name ?? ""
        let verb = action.rawValue.capitalized
        guarded(.of(action), "\(verb) \(subject) on \(name)?", "The engine \(name) is production.", verb) { perform(action) }
    }

    /// A command inside a container, in a terminal tab: on production its
    /// engine's name typed first.
    package func guardedExec(_ container: ContainerSummary, _ what: String, _ run: @escaping () -> Void) {
        let name = engineGuard?.name ?? ""
        guarded(.exec, "\(what) in “\(container.name)” on \(name)?", "It runs inside the container, on the production engine \(name).", "Open", run)
    }
}
