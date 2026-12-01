import Foundation

/// A named New Task preset of one repository (GIT-N10): what the sheet
/// says for a kind of task — From, the agent and arguments added to its
/// launch, the files copied, the setup command, the compose stack, the
/// Kubernetes context, the task's text and the layout — so it isn't typed
/// again each time. Yours: kept in Overterm's support folder by the
/// repository's path (`TaskPresetStore`), never read from the repository —
/// a committed setup command would be someone else's line run on your
/// machine (D-7 (a), as `TaskSetup`).
package struct TaskPreset: Codable, Equatable, Sendable, Identifiable {
    package var name: String
    /// From; empty: the sheet's own default (the setting, else the branch).
    package var base: String = ""
    /// What starts; nil: a shell only.
    package var agent: Agent?
    /// Added after Settings ▸ Agents' arguments for this agent, one line.
    package var arguments: String = ""
    /// Untracked files copied into the worktree, relative to the repository.
    package var copy: [String] = []
    /// Typed in the task's tab before its agent starts; one line.
    package var setupCommand: String = ""
    /// Its compose stack started, where the repository has one.
    package var startStack: Bool = false
    /// The context the task's tab is pinned to; nil: your current one.
    package var kubeContext: String?
    /// What the agent is to do; `{{branch}}` and `{{base}}` filled at Create.
    package var task: String = ""
    /// A saved layout opened beside the task's tab, by name.
    package var layout: String?

    package var id: String { name }

    package init(
        name: String, base: String = "", agent: Agent? = nil, arguments: String = "", copy: [String] = [], setupCommand: String = "",
        startStack: Bool = false, kubeContext: String? = nil, task: String = "", layout: String? = nil
    ) {
        self.name = name
        self.base = base
        self.agent = agent
        self.arguments = arguments
        self.copy = copy
        self.setupCommand = setupCommand
        self.startStack = startStack
        self.kubeContext = kubeContext
        self.task = task
        self.layout = layout
    }

    private enum CodingKeys: String, CodingKey {
        case name, base, agent, arguments, copy, setupCommand, startStack, kubeContext, task, layout
    }

    /// Every field but the name may be missing (a file edited by hand, an
    /// older one); an agent this version doesn't know is a shell.
    package init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        name = try c.decode(String.self, forKey: .name)
        base = try c.decodeIfPresent(String.self, forKey: .base) ?? ""
        agent = (try? c.decodeIfPresent(String.self, forKey: .agent)).flatMap { $0.flatMap(Agent.init(rawValue:)) }
        arguments = try c.decodeIfPresent(String.self, forKey: .arguments) ?? ""
        copy = try c.decodeIfPresent([String].self, forKey: .copy) ?? []
        setupCommand = try c.decodeIfPresent(String.self, forKey: .setupCommand) ?? ""
        startStack = try c.decodeIfPresent(Bool.self, forKey: .startStack) ?? false
        kubeContext = try c.decodeIfPresent(String.self, forKey: .kubeContext)
        task = try c.decodeIfPresent(String.self, forKey: .task) ?? ""
        layout = try c.decodeIfPresent(String.self, forKey: .layout)
    }

    package var setup: TaskSetup { TaskSetup(copy: copy, command: setupCommand) }

    /// The task's text with `{{branch}}` and `{{base}}` filled — the only
    /// two; any other `{{…}}` is left as typed. Pure.
    package func taskText(branch: String, base: String) -> String { Self.fill(task, branch: branch, base: base) }

    /// `text` with `{{branch}}` and `{{base}}` filled. Pure.
    package static func fill(_ text: String, branch: String, base: String) -> String {
        text.replacingOccurrences(of: "{{branch}}", with: branch).replacingOccurrences(of: "{{base}}", with: base)
    }

    /// One line of arguments, as the launch takes them. Pure.
    package static func argumentsLine(_ field: String) -> String {
        field.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }.joined(separator: " ")
    }

    /// Why `name` can't name a preset, or nil. A name already used is fine:
    /// saving replaces that preset. Pure.
    package static func nameProblem(_ name: String) -> String? {
        let name = name.trimmingCharacters(in: .whitespaces)
        if name.isEmpty { return "A preset needs a name." }
        if name.count > 60 { return "A preset’s name is at most 60 characters." }
        if name.contains(where: \.isNewline) { return "A preset’s name is one line." }
        return nil
    }

    /// What the sheet's fields become when the preset is picked, against
    /// what this sheet has: From empty keeps `defaultBase`; the stack only
    /// where there is a compose file; a layout or a context that is gone
    /// isn't picked, and is said. `contexts` nil: not read yet (the context
    /// is picked when they are). Pure.
    package struct Applied: Equatable, Sendable {
        package var base: String
        package var agent: Agent?
        package var arguments: String
        package var copyField: String
        package var setupCommand: String
        package var startStack: Bool
        package var kubeContext: String?
        package var task: String
        package var layout: String?
        package var notes: [String] = []
    }

    package func applied(defaultBase: String, hasCompose: Bool, contexts: [String]?, layouts: [String]) -> Applied {
        var notes: [String] = []
        var context: String?
        if let kubeContext {
            if let contexts {
                if contexts.contains(kubeContext) {
                    context = kubeContext
                } else {
                    notes.append("Its Kubernetes context “\(kubeContext)” isn’t offered here: your current context is used.")
                }
            }
        }
        var picked: String?
        if let layout {
            if layouts.contains(layout) { picked = layout } else { notes.append("Its layout “\(layout)” is no longer saved.") }
        }
        if startStack, !hasCompose { notes.append("It starts a compose stack, and this repository has no compose file.") }
        return Applied(
            base: base.isEmpty ? defaultBase : base, agent: agent, arguments: arguments, copyField: copy.joined(separator: ", "),
            setupCommand: setupCommand, startStack: startStack && hasCompose, kubeContext: context, task: task, layout: picked, notes: notes)
    }

    /// The ⌘K row's title.
    package var paletteTitle: String { "New Task: \(name)" }

    /// The palette's row: what it starts, briefly. Pure.
    package var summary: String {
        var parts: [String] = [agent?.name ?? "Shell only"]
        if !base.isEmpty { parts.append("from \(base)") }
        if !setupCommand.isEmpty { parts.append("runs \(setupCommand)") }
        if startStack { parts.append("compose") }
        if let kubeContext { parts.append("⎈ \(kubeContext)") }
        if let layout { parts.append(layout) }
        return parts.joined(separator: " · ")
    }
}

/// The presets, a list a repository (by its standardized path), in
/// `AppEnvironment.taskPresetsFile`, 0600. Never in the repository.
package enum TaskPresetStore {
    package static func load(file: URL = AppEnvironment.taskPresetsFile) -> [String: [TaskPreset]] {
        guard let data = try? Data(contentsOf: file) else { return [:] }
        return (try? JSONDecoder().decode([String: [TaskPreset]].self, from: data)) ?? [:]
    }

    /// The repository's presets, by name.
    package static func presets(for repo: URL, file: URL = AppEnvironment.taskPresetsFile) -> [TaskPreset] {
        (load(file: file)[TaskSetupStore.key(repo)] ?? []).sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    /// Saved under its name — one already called that is replaced — and
    /// the repository's presets returned.
    @discardableResult
    package static func save(_ preset: TaskPreset, for repo: URL, file: URL = AppEnvironment.taskPresetsFile) throws -> [TaskPreset] {
        var preset = preset
        preset.name = preset.name.trimmingCharacters(in: .whitespaces)
        if let problem = TaskPreset.nameProblem(preset.name) { throw Problem(message: problem) }
        var all = load(file: file)
        var list = all[TaskSetupStore.key(repo)] ?? []
        list.removeAll { $0.name == preset.name }
        list.append(preset)
        all[TaskSetupStore.key(repo)] = list
        try write(all, to: file)
        return presets(for: repo, file: file)
    }

    /// The preset called `name` forgotten; the repository's presets returned.
    @discardableResult
    package static func delete(_ name: String, for repo: URL, file: URL = AppEnvironment.taskPresetsFile) throws -> [TaskPreset] {
        var all = load(file: file)
        var list = all[TaskSetupStore.key(repo)] ?? []
        list.removeAll { $0.name == name }
        all[TaskSetupStore.key(repo)] = list.isEmpty ? nil : list
        try write(all, to: file)
        return presets(for: repo, file: file)
    }

    private static func write(_ all: [String: [TaskPreset]], to file: URL) throws {
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        try encoder.encode(all).write(to: file, options: .atomic)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file.path)
    }

    package struct Problem: LocalizedError {
        package let message: String
        package init(message: String) { self.message = message }
        package var errorDescription: String? { message }
    }
}
