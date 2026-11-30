import Foundation

/// Fix in Checkout (K8S-N3): a health finding about an object the bound
/// checkout's committed manifests name, handed to an agent to fix there —
/// the finding, the object as the cluster has it (masked), the files that
/// name it as committed. The fix is the agent's edit in the checkout, seen
/// in the changes pane; nothing is written to the cluster, and the brief
/// tells the agent not to. Pure: what is offered, which files, the words.
package enum KubeFixInCheckout {
    /// The checks a manifest's edit fixes: the containers' (probes,
    /// resources, the image's tag) and an Ingress's backends.
    package static let checks: Set<KubeHealth.Check> = [
        .noReadinessProbe, .noLivenessProbe, .noRequests, .noLimits, .latestImage, .ingressMissingService, .ingressMissingPort,
    ]

    /// How many files that name the object are handed over (overlays, a
    /// base and its environments), and how much of each.
    package static let maxFiles = 3
    package static let maxFileBytes = 16 << 10

    package static func offers(_ finding: KubeHealth.Finding) -> Bool { checks.contains(finding.check) }

    /// The committed files that name `subject`: its group, kind and name, in
    /// its namespace — or in none, when the binding's namespace is its own
    /// (kustomize's or Argo CD's destination gives it one).
    package static func files(for subject: KubeHealth.Subject, in read: KubeCheckoutManifests.Read, boundNamespace: String) -> [String] {
        var found: [String] = []
        for (identity, paths) in read.definedIn.sorted(by: { $0.key < $1.key })
        where identity.group == subject.group && identity.kind == subject.kind && identity.name == subject.name
            && (identity.namespace == subject.namespace || (identity.namespace == nil && subject.namespace == boundNamespace))
        {
            for path in paths where !found.contains(path) { found.append(path) }
        }
        return found
    }

    /// Why nothing was handed over: no committed manifest names it — said
    /// with what the read couldn't compare (templates, prefixes, a cut).
    package static func notFound(_ subject: KubeHealth.Subject, checkout: String, read: KubeCheckoutManifests.Read) -> String {
        if let failed = read.failed { return "Couldn't look in \(checkout): \(failed)." }
        var said = "No committed manifest in \(checkout) names \(subject.kind) \(subject.namespace.map { "\($0)/" } ?? "")\(subject.name)"
        var why: [String] = []
        if read.templates > 0 { why.append("\(read.templates) Helm template\(read.templates == 1 ? "" : "s") not rendered") }
        if read.prefixed > 0 { why.append("\(read.prefixed) kustomization\(read.prefixed == 1 ? "" : "s") with a name prefix or suffix") }
        if let cut = read.cut { why.append(cut.said(plain: true)) }
        if !why.isEmpty { said += " (" + why.joined(separator: "; ") + ")" }
        return said + "."
    }

    // MARK: The object as the cluster has it

    /// What of the object the finding is about, as YAML: a workload's pod
    /// template (a CronJob's job's), a pod's spec, an Ingress's spec —
    /// env values and arguments that look secret masked; bounded.
    package static func shown(_ object: [String: Any]) -> (title: String, text: String)? {
        let kind = object["kind"] as? String ?? ""
        let spec = KubeAgentText.map(object["spec"])
        switch kind {
        case "Ingress":
            guard !spec.isEmpty else { return nil }
            return ("its spec as the cluster has it", cut(KubeYAML.text(["spec": spec])))
        case "Pod":
            guard !spec.isEmpty else { return nil }
            return ("its spec as the cluster has it (masked)", cut(KubeAgentText.templateYAML(["spec": spec])))
        case "CronJob":
            let template = KubeAgentText.map(KubeAgentText.map(KubeAgentText.map(spec["jobTemplate"])["spec"])["template"])
            guard !template.isEmpty else { return nil }
            return ("its job's pod template as the cluster has it (masked)", cut(KubeAgentText.templateYAML(template)))
        default:
            let template = KubeAgentText.map(spec["template"])
            guard !template.isEmpty else { return nil }
            return ("its pod template as the cluster has it (masked)", cut(KubeAgentText.templateYAML(template)))
        }
    }

    private static func cut(_ text: String) -> String {
        text.utf8.count > KubeAgentText.maxTemplateBytes ? DockerAgentText.cut(text, bytes: KubeAgentText.maxTemplateBytes) + "\n… the rest left out" : text
    }

    // MARK: A committed file

    /// A committed file's text as the brief carries it: nil when one of its
    /// documents is a Secret (its values are never handed over — the agent
    /// reads the file in its checkout if it must); else bounded.
    package static func fileText(_ text: String) -> String? {
        if let documents = KubeCheckoutManifests.documents(text), documents.contains(where: { $0.kind == "Secret" && ($0.apiVersion ?? "v1") == "v1" }) {
            return nil
        }
        if KubeCheckoutManifests.documents(text) == nil, text.range(of: #"(?m)^kind:\s*["']?Secret["']?\s*$"#, options: .regularExpression) != nil { return nil }
        return text.utf8.count > maxFileBytes ? DockerAgentText.cut(text, bytes: maxFileBytes) + "\n… the rest left out" : text
    }

    /// `git show`'s argument for a committed file: HEAD's copy of a path the
    /// manifests' listing gave — relative, never an option.
    package static func showArgument(_ path: String) -> String? {
        guard !path.isEmpty, !path.hasPrefix("/"), !path.hasPrefix("-"), !path.split(separator: "/").contains("..") else { return nil }
        return "HEAD:" + path
    }

    // MARK: The brief

    /// What the fix looks like, for each check.
    package static func hint(_ check: KubeHealth.Check) -> String {
        switch check {
        case .noReadinessProbe: "Add a readinessProbe that fits what the container serves (an HTTP path or a TCP port it listens on)."
        case .noLivenessProbe: "Add a livenessProbe — conservative timings, so a slow start isn't killed."
        case .noRequests: "Set resources.requests (cpu and memory) from what it uses; don't guess wildly."
        case .noLimits: "Set resources.limits (at least memory), above its requests."
        case .latestImage: "Pin the image to a version tag or a digest instead of :latest."
        case .ingressMissingService: "Point the backend at a Service that exists, or add the missing Service, whichever the repository means."
        case .ingressMissingPort: "Make the backend's port one the Service exposes (by number or name)."
        default: "Fix what the finding says."
        }
    }

    /// The brief for `finding`, for the agent of `checkout`: the question,
    /// the finding and the rules, the object masked, the files. Every word
    /// through `scrub`.
    package static func brief(
        _ finding: KubeHealth.Finding, context: KubeBriefContext, checkout: String, checkoutName: String, files: [(path: String, text: String?)],
        moreFiles: Int, object: (title: String, text: String)?, scrub: (String) -> String
    ) -> KubeAgentBrief {
        let subject = finding.subject
        let place = subject.namespace.map { "namespace \($0), " } ?? ""
        let said = "\(subject.kind.lowercased())/\(subject.name)"
        let message = "Fix \(finding.check.code) (\(finding.check.title.lowercased())) on \(said) in this checkout's manifests — not in the cluster."
        var lines = [
            "Health check \(finding.check.code) (\(finding.check.title)) on \(said) — \(place)context \(context.name)\(context.production ? " (PRODUCTION)" : ""):",
            finding.sentence + ".",
            "",
            hint(finding.check),
            "Change only what this finding needs, in the committed manifest\(files.count == 1 ? "" : "s") named below, keeping the file's style; leave the change uncommitted for review.",
            "Never apply it to the cluster: no kubectl apply, edit, patch or scale, no helm install or upgrade, no argocd or flux sync. It reaches the cluster the way this repository deploys, after review.",
            "",
            "Files in \(checkoutName) that name it: " + files.map(\.path).joined(separator: ", ") + (moreFiles > 0 ? " (and \(moreFiles) more)" : ""),
        ]
        if files.count > 1 { lines.append("Several files name it (a base and its overlays, perhaps): change the one that should carry the fix.") }
        var parts: [AskAgentModel.Part] = []
        if let shown = object { parts.append(.init(title: "\(said) — \(shown.title)", text: scrub(shown.text))) }
        for file in files {
            parts.append(
                .init(
                    title: "\(file.path) at HEAD",
                    text: file.text.map(scrub) ?? "Not included: it holds a Secret, or couldn't be read at HEAD. It is in the checkout."))
        }
        return KubeAgentBrief(
            message: scrub(message), subject: scrub("\(said) \(finding.check.code)"), text: scrub(lines.joined(separator: "\n")), parts: parts,
            production: context.production, context: context.name, namespace: subject.namespace, checkout: checkout)
    }
}
