import Combine
import Foundation

/// A health check a person has accepted (K8S-G11): Ignore This Check for
/// one object, or for every object of a namespace, on one context. Its
/// findings leave the rows and the counts and are said as "N ignored";
/// Stop Ignoring brings them back. Kept per context in
/// `Kubernetes/health-ignores.json` under the support folder, never in a
/// setting nor the cluster: names and a code, never a value read.
package struct KubeHealthIgnore: Codable, Equatable, Hashable, Identifiable, Sendable {
    package enum Scope: String, Codable, Sendable {
        /// One object: its kind, namespace and name.
        case object
        /// Every object of a namespace.
        case namespace
    }

    package var context: String
    /// The check's code (`K101`).
    package var code: String
    package var scope: Scope
    package var namespace: String?
    /// The object's kind and name; nil for a namespace's.
    package var kind: String?
    package var name: String?

    package var id: String { [context, code, scope.rawValue, namespace ?? "", kind ?? "", name ?? ""].joined(separator: "\u{0}") }

    /// For `finding`'s object alone.
    package static func object(_ finding: KubeHealth.Finding, context: String) -> KubeHealthIgnore {
        KubeHealthIgnore(
            context: context, code: finding.check.code, scope: .object, namespace: finding.subject.namespace, kind: finding.subject.kind, name: finding.subject.name)
    }

    /// For every object of `finding`'s namespace; nil for a cluster-wide object.
    package static func namespace(_ finding: KubeHealth.Finding, context: String) -> KubeHealthIgnore? {
        guard let namespace = finding.subject.namespace else { return nil }
        return KubeHealthIgnore(context: context, code: finding.check.code, scope: .namespace, namespace: namespace)
    }

    /// Whether it hides `finding`, found on `context`.
    package func matches(_ finding: KubeHealth.Finding, context: String) -> Bool {
        guard self.context == context, code == finding.check.code, namespace == finding.subject.namespace else { return false }
        switch scope {
        case .namespace: return true
        case .object: return kind == finding.subject.kind && name == finding.subject.name
        }
    }

    /// `K101 for deployment/web in shop`, `K101 in namespace shop`.
    package var said: String {
        let title = KubeHealth.Check(rawValue: code).map { "\(code) (\($0.title))" } ?? code
        switch scope {
        case .namespace: return "\(title) in namespace \(namespace ?? "")"
        case .object:
            let object = "\((kind ?? "").lowercased())/\(name ?? "")"
            return "\(title) for \(object)" + (namespace.map { " in \($0)" } ?? "")
        }
    }
}

/// The ignores applied: pure.
package enum KubeHealthIgnores {
    /// `findings` on `context`, those `rules` hide apart.
    package static func split(_ findings: [KubeHealth.Finding], rules: [KubeHealthIgnore], context: String?) -> (shown: [KubeHealth.Finding], ignored: [KubeHealth.Finding]) {
        guard let context, rules.contains(where: { $0.context == context }) else { return (findings, []) }
        var shown: [KubeHealth.Finding] = []
        var ignored: [KubeHealth.Finding] = []
        for finding in findings {
            if rules.contains(where: { $0.matches(finding, context: context) }) { ignored.append(finding) } else { shown.append(finding) }
        }
        return (shown, ignored)
    }

    /// The report as shown: its findings less those ignored — the counts
    /// follow; what ran, what was checked and the notes as read.
    package static func apply(_ report: KubeHealth.Report, rules: [KubeHealthIgnore], context: String?) -> (report: KubeHealth.Report, ignored: [KubeHealth.Finding]) {
        let (shown, ignored) = split(report.findings, rules: rules, context: context)
        var applied = report
        applied.findings = shown
        return (applied, ignored)
    }

    /// The rules of `context` that hide one of `ignored`: what Stop Ignoring lists.
    package static func matching(_ ignored: [KubeHealth.Finding], rules: [KubeHealthIgnore], context: String?) -> [KubeHealthIgnore] {
        guard let context else { return [] }
        return rules.filter { rule in rule.context == context && ignored.contains { rule.matches($0, context: context) } }
    }

    /// `3 ignored`.
    package static func said(_ count: Int) -> String { "\(count) ignored" }
}

/// The ignores kept: the support folder's file, read once.
@MainActor
package final class KubeHealthIgnoreStore: ObservableObject {
    package static let shared = KubeHealthIgnoreStore(file: defaultFile)

    /// The support folder's (an isolated run's own, a unit test's too).
    package static var defaultFile: URL { AppEnvironment.supportDirectory.appendingPathComponent("Kubernetes/health-ignores.json") }

    package let file: URL
    @Published package private(set) var rules: [KubeHealthIgnore] = []
    /// What couldn't be written, said plainly.
    @Published package private(set) var problem: String?

    package init(file: URL) {
        self.file = file
        load()
    }

    package func rules(on context: String) -> [KubeHealthIgnore] { rules.filter { $0.context == context } }

    package func add(_ rule: KubeHealthIgnore) {
        guard !rules.contains(rule) else { return }
        rules.append(rule)
        write()
    }

    package func remove(_ rule: KubeHealthIgnore) {
        guard rules.contains(rule) else { return }
        rules.removeAll { $0 == rule }
        write()
    }

    private func load() {
        guard FileManager.default.fileExists(atPath: file.path) else { return }
        if let data = try? Data(contentsOf: file), let read = try? JSONDecoder().decode([KubeHealthIgnore].self, from: data) {
            rules = read
        } else {
            // Set aside: the next save would write over what was in it.
            UnreadableFile.setAside(file)
        }
    }

    private func write() {
        do {
            try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            let encoder = JSONEncoder()
            encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
            try encoder.encode(rules).write(to: file, options: .atomic)
            problem = nil
        } catch {
            problem = "Couldn't save the ignored checks to \(file.path): \(error.localizedDescription)"
        }
    }
}
