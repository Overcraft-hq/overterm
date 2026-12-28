import Foundation

/// A root's settings in one place, from its card (SET-U9): its
/// `terraform.roots` entry — the name it is shown by, a class set by hand
/// (production — the only way it is, beside the pattern and accounts of
/// Settings — or remote), and
/// `writable`. Edited here, written back through `Settings.set`, so
/// settings.json is edited in place by `SettingsJSON` — its comments, the
/// entry's other fields (ones this build doesn't know included) and every
/// other root's entry kept —, checked by `SettingsSchema` first, as
/// Kubernetes' context form is (`KubeContextSettingsDraft`). A production
/// root made less strict — its `class: production` taken off, or a
/// plan-only root made writable — needs the root's name typed. Pure.
package struct TerraformRootSettingsDraft: Equatable, Sendable, Identifiable {
    /// The root's key in `terraform.roots`: its path, "." for the top.
    package let key: String
    /// The name the card shows, the one typed to make it less strict.
    package let rootName: String
    /// The root's path, as its card has it ("" for the top).
    package let path: String
    /// The class the root has now, and why — its own mark, or another's:
    /// followed while the form is open (`follow`), so a root that became
    /// production meanwhile is judged as production by the sheet and Save.
    package private(set) var currentClass: TerraformClass
    package private(set) var reason: String

    /// Nil: not set.
    package var rootClass: TerraformClass?
    package var displayName: String
    /// Nil: writable, the default on every class.
    package var writable: Bool?
    /// Why Save didn't write, until something is changed.
    package var problem: String?
    /// Save asked for the name, a production root being made less strict.
    package var confirmingLessStrict = false
    /// The name typed for it.
    package var typedName = ""
    /// What its fields said when the form opened: one left as it was is
    /// the file's to keep, a value this build can't read included.
    package private(set) var opened: [String: SettingValue?] = [:]
    private let savedClass: TerraformClass?
    /// The root's entry as Save last read it from the file (as it opened,
    /// until then): what `asksForName` judges against.
    package var checkedEntry: [String: SettingValue]?

    package static let rootsKey = "terraform.roots"

    package var id: String { key }

    /// The key a root's entry has in `roots`, as it is written there; for
    /// one that has none, its path, or "." for the top folder (the card's
    /// path "").
    package static func key(for path: String, in roots: SettingValue?) -> String {
        TerraformRootSettings.key(for: path, among: (roots?.entries ?? [:]).keys) ?? (path.isEmpty ? "." : path)
    }

    /// The draft of `card` as `roots` (`terraform.roots`, as the file has it) holds it now.
    package init(card: TerraformRootCard, roots: SettingValue?) {
        let key = Self.key(for: card.path, in: roots)
        let fields = roots?.entries?[key] ?? [:]
        self.key = key
        path = card.path
        rootName = card.name
        currentClass = card.rootClass
        reason = card.verdict.reason
        rootClass = fields["class"]?.string.flatMap(TerraformClass.init(rawValue:))
        savedClass = rootClass
        displayName = fields["displayName"]?.string ?? ""
        writable = fields["writable"]?.bool
        checkedEntry = roots?.entries?[key]
        opened = self.fields
    }

    /// The root's card as the panel has it now: its class and why.
    package mutating func follow(_ card: TerraformRootCard) {
        guard card.path == path else { return }
        currentClass = card.rootClass
        reason = card.verdict.reason
    }

    /// The entry's fields the form holds, as the draft says them now: nil
    /// takes the field out.
    package var fields: [String: SettingValue?] {
        let name = displayName.trimmingCharacters(in: .whitespaces)
        let rootClass: SettingValue? = self.rootClass.map { .string($0.rawValue) }
        let displayName: SettingValue? = name.isEmpty ? nil : .string(name)
        let writable: SettingValue? = self.writable.map { .bool($0) }
        return ["class": rootClass, "displayName": displayName, "writable": writable]
    }

    /// Whether the root is production now, or by its own entry.
    package var isProduction: Bool { currentClass == .production || savedClass == .production }

    /// What writable means for it, as the card and an apply will treat it.
    package var writableSaid: String {
        guard writable ?? true else { return "Plan only: Overterm shows plans here and applies none." }
        var said = "Writable" + (writable == nil ? " (the default)" : "") + ": each apply of a shown plan is asked first"
        said += isProduction || rootClass == .production ? ", with the root's name typed." : "."
        if writable == nil, currentClass == .remote { said += " An agent's test with real providers needs it set Writable." }
        return said
    }

    /// Whether the form changes `name` from what it said when it opened:
    /// only such a field is written (`applied`).
    private func changes(_ name: String) -> Bool {
        let now: SettingValue? = fields[name] ?? nil
        return opened[name] != .some(now)
    }

    /// Whether saving makes a production root less strict, judged on the
    /// fields the form writes against what `entry` (the root's entry as
    /// the file has it now) says of them: a `class: production` the form
    /// takes off, or a plan-only root the form makes writable. A field the
    /// form leaves as it opened is kept as the file has it, so it never
    /// counts. The one judgement both Save and the sheet use.
    package func lessStrict(entry: [String: SettingValue]?) -> Bool {
        let wasProduction = entry?["class"]?.string == TerraformClass.production.rawValue
        guard currentClass == .production || wasProduction else { return false }
        return classLowered(entry: entry) || writableRaised(entry: entry)
    }

    private func classLowered(entry: [String: SettingValue]?) -> Bool {
        changes("class") && entry?["class"]?.string == TerraformClass.production.rawValue && rootClass != .production
    }

    private func writableRaised(entry: [String: SettingValue]?) -> Bool {
        changes("writable") && entry?["writable"]?.bool == false && (writable ?? true)
    }

    /// Whether the name typed is the root's: both trimmed — a display name
    /// " Prod " is typed as "Prod" —, then matched exactly. Save's check
    /// and the sheet's button both.
    package var nameTyped: Bool {
        typedName.trimmingCharacters(in: .whitespaces) == rootName.trimmingCharacters(in: .whitespaces)
    }

    /// Whether the sheet asks for the name: Save found it less strict
    /// against the entry it read (`checkedEntry`), and it still is.
    package var asksForName: Bool { confirmingLessStrict && lessStrict(entry: checkedEntry) }

    /// What making it less strict leads to, said before the name is typed.
    package var lessStrictSaid: String {
        var said: [String] = []
        if classLowered(entry: checkedEntry) {
            said.append(
                currentClass == .production && !reason.contains("terraform.roots")
                    ? "its own class is taken off (your production names, accounts or a marked Kubernetes context still make it production)"
                    : "it is no longer production by hand — its applies stop asking for its name, and the red band goes")
        }
        if writableRaised(entry: checkedEntry) { said.append("it is no longer plan only: shown plans can be applied") }
        let what = said.isEmpty ? "it is less strict" : said.joined(separator: "; ")
        return "\(rootName) is production. Saved this way, \(what). Type \(rootName) to confirm."
    }

    /// `terraform.roots` with the draft in it: this root's entry changed —
    /// its other fields, and every other root's entry, as they were; an
    /// entry left empty taken out. A failure says why, and nothing is written.
    package func applied(roots: SettingValue?) -> Result<SettingValue, Refusal> {
        var entries = roots?.entries ?? [:]
        var fields = entries[key] ?? [:]
        if lessStrict(entry: entries[key]), !nameTyped {
            return .failure(Refusal(reason: "\(rootName) is production: making it less strict needs its name typed. Nothing was written."))
        }
        var said: [String: SettingValue] = [:]
        for (name, value) in self.fields where opened[name] != .some(value) {
            fields[name] = value
            if let value { said[name] = value }
        }
        entries[key] = fields.isEmpty ? nil : fields
        let value = SettingValue.entries(entries)
        if let spec = SettingsSchema.byKey[Self.rootsKey] {
            if let problem = spec.problem(with: value) { return .failure(Refusal(reason: problem)) }
            let (_, problems) = spec.fitted(.entries([key: said]))
            if let first = problems.first { return .failure(Refusal(reason: first)) }
        }
        return .success(value)
    }

    /// Why a draft wasn't written.
    package struct Refusal: Error, Equatable, Sendable {
        package let reason: String
    }
}
