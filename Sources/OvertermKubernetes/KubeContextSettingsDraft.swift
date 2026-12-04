import Foundation

/// A context's settings in one place (the context card, the sidebar
/// context row's menu): its `kubernetes.contexts` entry — class, writable,
/// metrics and the Prometheus Service, the node shell and its image, the
/// default namespace, the name it is shown by and its favourite
/// namespaces (K8S-U7) —, whether `kubernetes.agentWrites` names it, and
/// `applyOnProduction`. Edited here, written back as settings.json's two
/// keys (`Settings.set`, through `SettingsJSON` — in place, the file's
/// comments kept, an entry's with it), the fields it writes checked by
/// `SettingsSchema` first. Built on the file's own values
/// (`Settings.fileValue`, not fitted), so the entry's other fields
/// (debugImage, accessibleNamespaces…, and fields this build
/// doesn't know) and every other entry are kept as they are. A production
/// context made less strict — its class by name or by its entry
/// production, saved as another — needs its name typed (`typedName`).
/// Writes are on by default on every class, production too; `writable`
/// set to no makes the context read-only (the owner's decision). Pure.
package struct KubeContextSettingsDraft: Equatable, Sendable {
    package let context: String
    /// The class its name gives, for "Unset: by name (…)".
    package let classByName: KubeContextClass

    /// Nil: its name decides.
    package var contextClass: KubeContextClass?
    /// Nil: writable, on every class.
    package var writable: Bool?
    package var metrics: KubeMetricsSource?
    package var prometheus: String
    /// The saved Loki and Tempo connections' names (K8S-N7); empty: none.
    package var loki: String
    package var tempo: String
    package var nodeShell: Bool
    package var nodeShellImage: String
    package var defaultNamespace: String
    /// The name the page, its tabs and the picker show it by; empty: its own.
    package var displayName: String
    /// First in the namespace picker, marked: comma- or space-separated.
    package var favouriteNamespaces: String
    package var agentWrites: Bool
    package var applyOnProduction: Bool
    /// Why Save didn't write, until something is changed.
    package var problem: String?
    /// Save asked for the name, a production context being made less strict.
    package var confirmingLessStrict = false
    /// The name typed for it.
    package var typedName = ""
    /// Its entry's class when the sheet opened.
    package let savedClass: KubeContextClass?
    /// What its fields said when the sheet opened (`fields`): one the sheet
    /// leaves as it was is the file's to keep, a value this build can't
    /// read included.
    package private(set) var opened: [String: SettingValue?] = [:]

    package static let contextsKey = "kubernetes.contexts"
    package static let agentWritesKey = "kubernetes.agentWrites"

    /// The draft of `context` as the settings hold it now: `contexts`,
    /// `kubernetes.contexts`'s value; `agentWrites`, the list's.
    package init(context: KubeContext, contexts: SettingValue?, agentWrites: [String]) {
        self.context = context.name
        classByName = KubeClassifier.classify(context: context.name, cluster: context.cluster, set: nil)
        let settings = KubeContextSettings(fields: contexts?.entries?[context.name] ?? [:])
        contextClass = settings.contextClass
        savedClass = settings.contextClass
        writable = settings.writable
        metrics = settings.metrics
        prometheus = settings.prometheus ?? ""
        loki = settings.loki ?? ""
        tempo = settings.tempo ?? ""
        nodeShell = settings.nodeShell ?? false
        nodeShellImage = settings.nodeShellImage ?? ""
        defaultNamespace = settings.defaultNamespace ?? ""
        displayName = settings.displayName ?? ""
        favouriteNamespaces = settings.favouriteNamespaces.joined(separator: ", ")
        self.agentWrites = agentWrites.contains(context.name)
        applyOnProduction = settings.applyOnProduction ?? false
        opened = fields
    }

    /// The entry's fields the sheet holds, as the draft says them now: nil
    /// takes the field out.
    package var fields: [String: SettingValue?] {
        func text(_ value: String) -> SettingValue? {
            let trimmed = value.trimmingCharacters(in: .whitespaces)
            return trimmed.isEmpty ? nil : .string(trimmed)
        }
        var said: [String: SettingValue?] = [
            "class": contextClass.map { .string($0.rawValue) },
            "metrics": metrics.map { .string($0.rawValue) },
            "prometheus": text(prometheus),
            "loki": text(loki),
            "tempo": text(tempo),
            "nodeShell": nodeShell ? .bool(true) : nil,
            "nodeShellImage": text(nodeShellImage),
            "defaultNamespace": text(defaultNamespace),
            "displayName": text(displayName),
            "favouriteNamespaces": favourites.isEmpty ? nil : .list(favourites),
            "applyOnProduction": applyOnProduction ? .bool(true) : nil,
        ]
        said["writable"] = .some(writable.map { .bool($0) })
        return said
    }

    /// The favourite namespaces typed, in order, each once.
    package var favourites: [String] {
        var names: [String] = []
        for name in favouriteNamespaces.split(whereSeparator: { $0 == "," || $0.isWhitespace }).map(String.init) where !names.contains(name) {
            names.append(name)
        }
        return names
    }

    /// The class it will have.
    package var resolvedClass: KubeContextClass { contextClass ?? classByName }
    package var isProduction: Bool { resolvedClass == .production }

    /// What writable means for it, as the page will treat it.
    package var writableSaid: String {
        let production = resolvedClass == .production
        guard writable ?? true else {
            return "Read-only: Overterm changes nothing here, and its socket refuses every write."
        }
        var said = "Writable" + (writable == nil ? " (the default)." : ".")
        if production { said += " Production: each change is asked, naming the context, and a destructive one asks for its name." }
        if resolvedClass != .local, writable == nil {
            said += " Agents write here only with Writable set, as well as Agents below."
        }
        return said
    }

    /// Whether saving makes a production context — by its name, or by
    /// `entry`'s class (the one opened, or as the file has it now) —
    /// something else: what Section 5 lets only an explicit act do, so it
    /// is asked in red with the name typed, as rule 4 asks it.
    package func lessStrict(entry: [String: SettingValue]?) -> Bool {
        guard resolvedClass != .production else { return false }
        return classByName == .production || savedClass == .production || entry?["class"]?.string == KubeContextClass.production.rawValue
    }

    /// What making it less strict leads to, said before the name is typed.
    package var lessStrictSaid: String {
        let becomes = resolvedClass.title.lowercased()
        let writes =
            (writable ?? true)
            ? "its changes are no longer asked as production's — no name typed for a delete or a scale to 0"
            : "it stays read-only until Writes says otherwise"
        return "\(context) is production. Saved as \(becomes), it no longer is: \(writes), its page and tabs lose the red band"
            + (agentWrites ? ", and agents may change it (kubernetes.agentWrites)" : "")
            + ". Type \(context) to confirm."
    }

    /// Why the draft won't do, before anything is written; nil when it will.
    package var validation: String? {
        let prometheus = prometheus.trimmingCharacters(in: .whitespaces)
        if !prometheus.isEmpty, KubePrometheusService(setting: prometheus) == nil {
            return "The Prometheus Service is namespace/service:port — \(prometheus) isn't."
        }
        let image = nodeShellImage.trimmingCharacters(in: .whitespaces)
        if !image.isEmpty, DockerImageReference(image) == nil { return "\(image) isn't an image reference (name[:tag][@digest])." }
        let namespace = defaultNamespace.trimmingCharacters(in: .whitespaces)
        if !namespace.isEmpty, let problem = KubeNamespaceName.problem(namespace) { return "Default namespace: \(problem)" }
        for name in favourites {
            if let problem = KubeNamespaceName.problem(name) { return "Favourite namespaces: \(problem)" }
        }
        return nil
    }

    /// The two settings with the draft in them: `kubernetes.contexts` with
    /// this context's entry changed — its other fields, and every other
    /// entry, as they were; an entry left empty taken out — and
    /// `kubernetes.agentWrites` naming it or not. A failure says why, and
    /// nothing is written.
    package func applied(contexts: SettingValue?, agentWrites: [String]) -> Result<(contexts: SettingValue, agentWrites: [String]), KubeCommands.Refused> {
        if let validation { return .failure(KubeCommands.Refused(reason: validation)) }
        var entries = contexts?.entries ?? [:]
        var fields = entries[context] ?? [:]
        if lessStrict(entry: fields), typedName.trimmingCharacters(in: .whitespaces) != context {
            return .failure(
                KubeCommands.Refused(
                    reason: "\(context) is production: making it \(resolvedClass.title.lowercased()) needs its name typed. Nothing was written."))
        }
        // The fields the draft changed, checked below; the others are the file's, as they were.
        var said: [String: SettingValue] = [:]
        for (name, value) in self.fields where opened[name] != .some(value) {
            fields[name] = value
            if let value { said[name] = value }
        }
        if fields.isEmpty { entries[context] = nil } else { entries[context] = fields }
        let value = SettingValue.entries(entries)
        // SettingsSchema's own check of this entry: what the page and the file are held to.
        if let spec = SettingsSchema.byKey[Self.contextsKey] {
            if let problem = spec.problem(with: value) { return .failure(KubeCommands.Refused(reason: problem)) }
            let (_, problems) = spec.fitted(.entries([context: said]))
            if let first = problems.first { return .failure(KubeCommands.Refused(reason: first)) }
        }
        var names = agentWrites.filter { $0 != context }
        if self.agentWrites {
            names = agentWrites.contains(context) ? agentWrites : agentWrites + [context]
        }
        if let spec = SettingsSchema.byKey[Self.agentWritesKey], let problem = spec.problem(with: .list(names)) {
            return .failure(KubeCommands.Refused(reason: problem))
        }
        return .success((value, names))
    }
}
