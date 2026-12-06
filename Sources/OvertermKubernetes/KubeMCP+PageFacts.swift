import Foundation

/// What the Kubernetes page already works out, for agents (K8S-G10):
/// `k8s_health` (the Overview's checks: findings in the scope), `k8s_tree`
/// (a detail's dependency tree: what an object owns, what it uses — a
/// Secret by its name alone — and what reaches it) and `k8s_helm` (Helm's
/// releases, and one revision's values masked).
///
/// **What the page holds first** (`KubePageFacts`): the report, the tree
/// or the release list a page has of the same cluster and user, under five
/// minutes old — the health report only of the very scope asked, a Helm
/// list of a scope covering it — said with its age, nothing read for it.
/// **Else one read of its own**, as the page reads: the checks' bounded
/// lists (never a Secret or a ConfigMap; `KubeHealthSession.read`), the
/// object's GET and its tree's lists (names only for Secrets, ConfigMaps,
/// claims and accounts; `KubeTreeSession.build`), Helm's records'
/// metadata (`KubeClient.helmRecords`) — through the context's agent proxy
/// (`Target.client`), within `readTimeout`, no watch. A revision's values
/// are one GET of its record, decoded and masked as the page masks them
/// (`KubeHelm.decodeOffPool`, `KubeHelmMask`); never on a production
/// context unless its person allowed Helm's or Secrets' reading there this
/// session (`KubeSecretConsent`, which an agent never grants). Never a
/// write. Every word through `Secrets` (`KubeMCPText.finished`).
extension KubeMCP {
    package static let defaultFindings = 100
    package static let maxFindings = 500
    /// A tree's lines; the rest counted.
    package nonisolated static let treeLines = 300
    /// A release list's lines.
    package static let defaultReleases = 100
    package static let maxReleases = 500
    /// A revision's values, in characters.
    package static let valuesCharacters = 20_000

    // MARK: k8s_health

    package static func health(_ call: Call, _ target: Target, kubernetes: KubernetesModel, now: Date) async throws -> String {
        let limit = call.int("limit", default: defaultFindings, in: 1...maxFindings)
        let errorsOnly = call.bool("errors_only")
        let code = call.string("check")?.uppercased()
        if let code, KubeHealth.Check(rawValue: code) == nil {
            throw BrowserMCP.ToolError(message: "“check” is a code: \(KubeHealth.Check.allCases.map(\.code).joined(separator: ", ")).")
        }
        let report: KubeHealth.Report
        let source: String
        if let kept = kubernetes.pageFacts.health(of: target.context, scope: target.scope, now: now) {
            report = kept.value
            source = "From the Kubernetes page's Overview, checked \(ago(now.timeIntervalSince(kept.at))): nothing read for this answer."
        } else {
            let discovery = try await discovery(for: target, kubernetes: kubernetes)
            let kinds = KubeHealthSession.kinds(discovery)
            let client = target.client
            let scope = target.scope
            guard let read = try await within({ await KubeHealthSession.read(kinds, scope: scope, client: client) }) else {
                throw BrowserMCP.ToolError.result(message: "The checks were stopped before they finished.")
            }
            report = read
            source = "Read for this answer: the checks' lists, each bounded (no Secret or ConfigMap)."
        }
        return KubeMCPText.finished(
            KubeMCPFactsText.health(report, header: target.header(), source: source, limit: limit, errorsOnly: errorsOnly, check: code))
    }

    // MARK: k8s_tree

    package static func tree(_ call: Call, _ target: Target, kubernetes: KubernetesModel, now: Date) async throws -> String {
        let name = try call.objectName("name", "the object's name, from k8s_get")
        let kind = try await kind(call, target, kubernetes: kubernetes)
        guard !KubeMCPText.isSecret(kind), let root = KubeTree.Root.of(kind) else {
            throw BrowserMCP.ToolError(
                message:
                    "k8s_tree is a pod's, a workload's (deployment, statefulset, daemonset, replicaset, job, cronjob), a Service's, an Ingress's, an HTTPRoute's, or an Argo CD Application's, a Flux Kustomization's or HelmRelease's."
            )
        }
        let namespace = kind.namespaced ? try target.oneNamespace("k8s_tree") : nil
        let header = target.header(namespace.map { .namespace($0) }, kind: kind)
        let what = "\(kind.kind.lowercased())/\(name)"
        if let kept = kubernetes.pageFacts.tree(of: target.context, kind: kind, namespace: namespace, name: name, now: now) {
            let source = "From the object's detail on the Kubernetes page, read \(ago(now.timeIntervalSince(kept.at))): nothing read for this answer."
            return KubeMCPText.finished(KubeMCPFactsText.tree(kept.value.tree, findings: kept.value.findings, of: what, header: header, source: source))
        }
        let client = target.client
        let discovery = try await discovery(for: target, kubernetes: kubernetes)
        let path = kind.path(namespace: namespace, name: name)
        let object = try await within { try KubeObject(data: try await client.get(path).body) }
        guard let built = try await within({ await KubeTreeSession.build(root, object: object, client: client, discovery: discovery) }) else {
            throw BrowserMCP.ToolError.result(message: "The tree's reads were stopped before they finished.")
        }
        let source = "Read for this answer: the object, then the lists its tree needs in its namespace, bounded; Secrets, ConfigMaps, claims and accounts by name only."
        return KubeMCPText.finished(KubeMCPFactsText.tree(built.0, findings: built.1, of: what, header: header, source: source))
    }

    // MARK: k8s_helm

    package static func helm(_ call: Call, _ target: Target, kubernetes: KubernetesModel, now: Date) async throws -> String {
        let wanted = call.string("release")
        if let wanted, !KubeMCPText.isName(wanted) { throw BrowserMCP.ToolError(message: "“\(wanted)” isn't a release's name.") }
        let revision = call.arguments["revision"] == nil ? nil : call.int("revision", default: 0, in: 0...1_000_000)
        let computed = call.bool("computed")
        let limit = call.int("limit", default: defaultReleases, in: 1...maxReleases)
        let header = target.header(kind: KubeHelm.secrets)

        var listed: KubePageFacts.Helm
        var source: String
        if let kept = kubernetes.pageFacts.helm(of: target.context, scope: target.scope, now: now) {
            listed = kept.value
            listed.releases = listed.releases.filter { target.scope.includes($0.namespace) }
            source = "From the Helm section on the Kubernetes page, listed \(ago(now.timeIntervalSince(kept.at))): nothing read for the list."
        } else {
            listed = try await helmList(target)
            source = "Listed for this answer, from Helm's records' labels (metadata only)."
        }
        guard let wanted else {
            return KubeMCPText.finished(KubeMCPFactsText.releases(listed, header: header, source: source, limit: limit))
        }
        let matches = listed.releases.filter { $0.name == wanted }
        guard let release = matches.first else {
            let refused = [listed.secretsRefused, listed.unlisted].compactMap { $0 }
            return KubeMCPText.finished(
                ([header, source, "No release “\(wanted)” listed here."] + refused).joined(separator: "\n"))
        }
        guard matches.count == 1 else {
            throw BrowserMCP.ToolError(
                message: "“\(wanted)” is a release in \(matches.map(\.namespace).joined(separator: ", ")): name its “namespace”.")
        }
        let record: KubeHelmRecord
        if let revision {
            guard let found = release.history.first(where: { $0.revision == revision }) else {
                throw BrowserMCP.ToolError.result(
                    message: "\(wanted) keeps revisions \(release.history.map { String($0.revision) }.joined(separator: ", ")), not \(revision).")
            }
            record = found
        } else {
            record = release.latest
        }
        var lines = [header, source] + KubeMCPFactsText.history(release, chart: listed.charts[release.id], now: now)
        if let reason = valuesRefusal(record, target: target, kubernetes: kubernetes) {
            lines.append(reason)
            return KubeMCPText.finished(lines.joined(separator: "\n"))
        }
        let client = target.client
        let detail = try await within { try await client.helmRelease(record) }
        lines += KubeMCPFactsText.revision(detail, computed: computed, max: valuesCharacters)
        return KubeMCPText.finished(lines.joined(separator: "\n"))
    }

    /// Why a revision's values aren't read for an agent: Tiller's record
    /// (a protobuf, never decoded), or production without the person's
    /// leave this session.
    package static func valuesRefusal(_ record: KubeHelmRecord, target: Target, kubernetes: KubernetesModel) -> String? {
        if record.storage == .tiller { return "Its record is Helm 2's (Tiller's): listed, never decoded." }
        if kubernetes.secretConsent.needsAsking(target.context.name, production: target.context.isProduction) {
            return
                "Values not read: \(target.context.name) is production, and reading a release there is reading a Secret — the user opens it on the Kubernetes page's Helm section first (asked once a session), or runs helm in a terminal."
        }
        return nil
    }

    /// Helm's releases in the target's scope, as the Helm section lists
    /// them: a storage refused or failing said, the others listed.
    package static func helmList(_ target: Target) async throws -> KubePageFacts.Helm {
        let client = target.client
        let scope = target.scope
        var records: [KubeHelmRecord] = []
        var refused: String?
        var failures: [(KubeHelmStorage, Error)] = []
        for storage in KubeHelmSession.storages(scope) {
            do {
                records += try await within { try await client.helmRecords(storage, in: scope) }
            } catch let error as KubeAPIError where error.isForbidden {
                if storage == .secret { refused = KubeHelmSession.refusal(scope) }
            } catch let error as BrowserMCP.ToolError {
                throw error
            } catch {
                failures.append((storage, error))
            }
        }
        if let failure = failures.first, records.isEmpty, refused == nil {
            throw BrowserMCP.ToolError.result(message: "Helm's records couldn't be listed: \(said(failure.1))")
        }
        return KubePageFacts.Helm(
            releases: KubeHelm.releases(records), secretsRefused: refused, unlisted: failures.isEmpty ? nil : KubeHelmSession.unlisted(failures), charts: [:])
    }

    /// `just now`, `4m ago`.
    package static func ago(_ seconds: TimeInterval) -> String { seconds < 60 ? "just now" : "\(KubeAge.format(max(0, seconds))) ago" }
}

/// What `k8s_health`, `k8s_tree` and `k8s_helm` say. Pure; the caller
/// scrubs and bounds (`KubeMCPText.finished`).
package enum KubeMCPFactsText {
    package static func health(_ report: KubeHealth.Report, header: String, source: String, limit: Int, errorsOnly: Bool, check: String?) -> String {
        var lines = [header, source, "\(report.said) (\(report.checked) object\(report.checked == 1 ? "" : "s") checked)."]
        let shown = report.findings.filter { (!errorsOnly || $0.severity == .error) && (check == nil || $0.check.code == check) }
        if shown.isEmpty, !report.findings.isEmpty { lines.append("None of them is \(check ?? "an error").") }
        for finding in shown.prefix(limit) {
            let place = finding.subject.namespace.map { " in \($0)" } ?? ""
            let severity = finding.severity == .error ? "problem" : "warning"
            lines.append("- \(finding.check.code) \(severity) \(finding.subject.said)\(place): \(finding.sentence) (\(finding.check.title))")
        }
        if shown.count > limit { lines.append("… \(shown.count - limit) more left out (limit).") }
        let found = Set(report.findings.map(\.check))
        let passed = KubeHealth.Check.allCases.filter { report.ran.contains($0) && !found.contains($0) }
        if !passed.isEmpty { lines.append("Passed, over lists read whole: " + passed.map { "\($0.code) \($0.title)" }.joined(separator: "; ") + ".") }
        let unsaid = KubeHealth.Check.allCases.filter { !report.ran.contains($0) && !found.contains($0) }
        if !unsaid.isEmpty {
            lines.append("Not checked (a list not served, refused or cut short): " + unsaid.map(\.code).joined(separator: ", ") + ".")
        }
        lines += report.notes
        return lines.joined(separator: "\n")
    }

    package static func tree(_ tree: KubeTree, findings: [KubeHealth.Finding], of what: String, header: String, source: String) -> String {
        var lines = [header, source]
        let problems = tree.problems
        lines.append(
            problems.isEmpty
                ? "The tree of \(what): nothing red."
                : "The tree of \(what): \(problems.count) red — " + problems.prefix(10).map { node($0) }.joined(separator: "; ") + ".")
        let rows = tree.rows
        for (depth, row) in rows.prefix(KubeMCP.treeLines) {
            lines.append(String(repeating: "  ", count: depth) + "- " + line(row))
        }
        if rows.count > KubeMCP.treeLines { lines.append("… \(rows.count - KubeMCP.treeLines) more nodes left out.") }
        for finding in findings { lines.append("Finding \(finding.check.code) \(finding.subject.said): \(finding.sentence)") }
        lines += tree.notes
        return lines.joined(separator: "\n")
    }

    /// `secret/web-db (uses: env DB_PASSWORD) — not found [Missing]`.
    package static func line(_ node: KubeTreeNode) -> String {
        var text = self.node(node)
        let how = [node.relation == .root ? nil : node.relation.rawValue, node.how].compactMap { $0 }.joined(separator: ": ")
        if !how.isEmpty { text += " (\(how))" }
        if let status = node.status, !status.isEmpty { text += " — \(status)" }
        return text + " [\(node.health.word)]"
    }

    /// `deployment/web`, `container app`, `pod/web-1 in shop`.
    package static func node(_ node: KubeTreeNode) -> String {
        node.apiVersion == nil ? "\(node.kind.lowercased()) \(node.name)" : "\(node.kind.lowercased())/\(node.name)"
    }

    package static func releases(_ helm: KubePageFacts.Helm, header: String, source: String, limit: Int) -> String {
        var lines = [header, source]
        lines += [helm.secretsRefused, helm.unlisted].compactMap { $0 }
        let releases = helm.releases.sorted { a, b in a.isFailing != b.isFailing ? a.isFailing : (a.namespace, a.name) < (b.namespace, b.name) }
        lines.append(releases.isEmpty ? "No Helm release listed." : "\(releases.count) Helm release\(releases.count == 1 ? "" : "s"), failing first:")
        for release in releases.prefix(limit) {
            var line = "- \(release.name) in \(release.namespace): revision \(release.revision), \(release.status)"
            if let chart = helm.charts[release.id]?.said { line += ", chart \(chart)" }
            if let updated = release.updated { line += ", updated \(KubeMCPText.rfc3339(updated))" }
            if release.storage != .secret { line += " (kept in \(release.storage.said)s)" }
            lines.append(line)
        }
        if releases.count > limit { lines.append("… \(releases.count - limit) more left out (limit).") }
        return lines.joined(separator: "\n")
    }

    /// A release's revisions, newest first.
    package static func history(_ release: KubeHelmRelease, chart: KubeHelmChart?, now: Date) -> [String] {
        var lines = ["Release \(release.name) in \(release.namespace)\(chart?.said.map { ", chart \($0)" } ?? ""): revision \(release.revision), \(release.status)."]
        lines.append("History, newest first:")
        for record in release.history.prefix(20) {
            lines.append("- v\(record.revision) \(record.status)\(record.updated.map { ", \(KubeMCPText.rfc3339($0))" } ?? "")")
        }
        if release.history.count > 20 { lines.append("… \(release.history.count - 20) older revisions.") }
        return lines
    }

    /// One revision decoded: its chart, Helm's word on it, its values masked.
    package static func revision(_ detail: KubeHelmDetail, computed: Bool, max: Int) -> [String] {
        var lines = ["Revision \(detail.revision) (\(detail.status)): chart \(detail.chart.said ?? "unknown")\(detail.chart.appVersion.map { ", app version \($0)" } ?? "")."]
        if let summary = detail.summary { lines.append("Helm said: \(summary)") }
        if let deployed = detail.lastDeployed { lines.append("Last deployed \(KubeMCPText.rfc3339(deployed)).") }
        let values = computed ? detail.computedValues : detail.userValues
        let masked = computed ? detail.maskedComputedValues : detail.maskedUserValues
        lines.append(
            (computed ? "Computed values (the chart's defaults with the user's over them)" : "User-supplied values")
                + ", what looks secret masked (\(masked) masked):")
        let shown = values.trimmingCharacters(in: .whitespacesAndNewlines)
        lines.append(shown.isEmpty ? "(none)" : KubeMCPText.bounded(shown, max: max))
        return lines
    }
}
