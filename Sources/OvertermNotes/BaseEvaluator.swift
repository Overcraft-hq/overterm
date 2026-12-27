import Foundation

/// Why an expression has no value: a function Overterm doesn't run (said
/// "not supported here", never guessed at), or one used wrongly.
package enum BaseFailure: Error, Equatable, Sendable {
    case unsupported(String)
    case invalid(String)
}

/// Runs Bases' expressions over the vault's index — a note's properties as
/// its frontmatter says (`NotesIndex`), a file's fields, `this`, formulas —
/// with the documented functions (help.obsidian.md/bases/functions) that
/// `supported` lists. Anything else throws `.unsupported`: a cell says so,
/// a filter shows no rows rather than wrong ones. One a run; not shared
/// across threads. Pure.
package final class BaseEvaluator {
    let index: NotesIndex
    /// The file `this` is: the base opened, or the note a base is embedded in.
    let this: String?
    let now: Date
    /// Whether a file may be named — an agent's open folders; a file not
    /// shown is a link to nothing, its properties unread.
    let shows: (String) -> Bool
    let formulas: [String: Result<BaseExpr, BaseFailure>]
    /// The unsupported functions met, by their written name.
    private(set) var unsupported: Set<String> = []
    private var formulaCache: [String: Result<BaseValue, BaseFailure>] = [:]
    private var formulaStack: Set<String> = []
    private var cachedRow: String?
    private var calendar: Calendar = {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .current
        return calendar
    }()
    /// How deep evaluation goes: a formula's list of lists of lists.
    private var depth = 0

    package init(index: NotesIndex, this: String?, now: Date, formulas: [String: String], shows: @escaping (String) -> Bool = { _ in true }) {
        self.index = index
        self.this = this
        self.now = now
        self.shows = shows
        var read: [String: Result<BaseExpr, BaseFailure>] = [:]
        for (name, source) in formulas {
            read[name] = Result { try BaseExpr.parse(source) }.mapError { .invalid("formula.\(name): \($0.localizedDescription)") }
        }
        self.formulas = read
    }

    /// One row's names: the file, and a lambda's `value`, `index`, `acc`.
    package struct Scope {
        package var path: String
        package var locals: [String: BaseValue] = [:]

        package init(path: String, locals: [String: BaseValue] = [:]) {
            self.path = path
            self.locals = locals
        }
    }

    // MARK: Properties and fields

    /// `note.X`/`X` of the file at `path`: the frontmatter's value, a
    /// wikilink as a link, a date's text as a date. Exact key first, then
    /// any case.
    package func property(_ key: String, of path: String) -> BaseValue {
        guard shows(path), let doc = index.document(path) else { return .null }
        let found = doc.properties[key] ?? doc.properties.first { $0.key.caseInsensitiveCompare(key) == .orderedSame }?.value
        guard let found else { return .null }
        return value(of: found, from: path)
    }

    private func value(of property: PropertyValue, from path: String) -> BaseValue {
        switch property {
        case .null: return .null
        case .bool(let b): return .bool(b)
        case .number(let n): return .number(n)
        case .text(let t): return typed(t, from: path)
        case .list(let items): return .list(items.map { typed($0, from: path) })
        }
    }

    /// A property's text: `[[Note]]` a link, `2025-01-02` a date, else text.
    private func typed(_ text: String, from path: String) -> BaseValue {
        let trimmed = text.trimmingCharacters(in: .whitespaces)
        if trimmed.hasPrefix("[["), trimmed.hasSuffix("]]"), trimmed.count > 4 {
            let inner = String(trimmed.dropFirst(2).dropLast(2))
            if !inner.contains("[[") && !inner.contains("]]") { return link(inner, from: path) }
        }
        if let date = BaseValue.date(trimmed) { return date }
        return .string(text)
    }

    /// `Target#heading|Alias` from `source`, resolved as Obsidian resolves it.
    package func link(_ inner: String, from source: String, display: String? = nil) -> BaseValue {
        var target = inner
        var alias = display
        if let bar = target.firstIndex(of: "|") {
            if alias == nil { alias = String(target[target.index(after: bar)...]) }
            target = String(target[..<bar])
        }
        if let hash = target.firstIndex(of: "#") { target = String(target[..<hash]) }
        target = target.trimmingCharacters(in: .whitespaces)
        let resolved = index.resolver.resolve(target, from: source).flatMap { shows($0) ? $0 : nil }
        return .link(path: resolved, target: resolved == nil && !shown(target, from: source) ? "a note not open to agents" : target, display: alias)
    }

    /// Whether a target that didn't resolve may still be named as written.
    private func shown(_ target: String, from source: String) -> Bool {
        guard let path = index.resolver.resolve(target, from: source) else { return true }
        return shows(path)
    }

    private func basename(_ path: String) -> String { ((path as NSString).lastPathComponent as NSString).deletingPathExtension }

    /// A file's field (`name`, `mtime`…), else — `this.status` — its property.
    package func field(_ name: String, of path: String) -> BaseValue {
        let doc = shows(path) ? index.document(path) : nil
        let facts = index.facts[path]
        switch name {
        case "file": return .file(path)
        case "name": return .string((path as NSString).lastPathComponent)
        case "basename": return .string(basename(path))
        case "path": return .string(path)
        case "folder":
            let folder = (path as NSString).deletingLastPathComponent
            return .string(folder.isEmpty ? "/" : folder)
        case "ext": return .string((path as NSString).pathExtension)
        case "size": return facts?.size.map { .number(Double($0)) } ?? .null
        case "ctime": return facts?.created.map { .date($0, time: true) } ?? .null
        case "mtime":
            if let modified = facts?.modified ?? index.notes[path]?.modified, modified != .distantPast { return .date(modified, time: true) }
            return .null
        case "tags": return .list((doc?.allTags ?? []).map { .string("#" + $0) })
        case "links": return .list(outgoing(of: path, embeds: false))
        case "embeds": return .list(outgoing(of: path, embeds: true))
        case "backlinks":
            var seen = Set<String>()
            return .list(
                index.backlinks(of: path).compactMap { backlink in
                    guard shows(backlink.source), seen.insert(backlink.source).inserted else { return nil }
                    return .link(path: backlink.source, target: basename(backlink.source), display: nil)
                })
        case "properties":
            guard let doc else { return .object([], [:]) }
            let keys = NoteRenderPayload.properties(doc).map(\.0)
            var values: [String: BaseValue] = [:]
            for key in keys { values[key] = property(key, of: path) }
            return .object(keys, values)
        default: return property(name, of: path)
        }
    }

    /// The file's links (or embeds) in its body, then its frontmatter's.
    private func outgoing(of path: String, embeds: Bool) -> [BaseValue] {
        guard shows(path), let doc = index.document(path) else { return [] }
        var out: [BaseValue] = []
        for link in doc.links where link.isEmbed == embeds && !link.target.isEmpty {
            out.append(self.link(link.target, from: path, display: link.alias))
        }
        if !embeds {
            for value in doc.properties.values {
                for text in value.strings {
                    if case .link = typed(text, from: path) { out.append(typed(text, from: path)) }
                }
            }
        }
        return out
    }

    /// The paths a file links to, embeds included — `hasLink`'s.
    private func linkedPaths(of path: String) -> Set<String> {
        var paths = Set<String>()
        for value in outgoing(of: path, embeds: false) + outgoing(of: path, embeds: true) {
            if case .link(let target?, _, _) = value { paths.insert(target) }
        }
        return paths
    }

    // MARK: Evaluating

    package func evaluate(_ expression: BaseExpr, _ scope: Scope) throws(BaseFailure) -> BaseValue {
        depth += 1
        defer { depth -= 1 }
        guard depth < 200 else { throw .invalid("The expression nests too deep.") }
        switch expression {
        case .literal(let value): return value
        case .regex(let pattern, let flags):
            guard (try? NSRegularExpression(pattern: pattern)) != nil else { throw .invalid("/\(pattern)/ isn't a regular expression.") }
            return .regex(pattern: pattern, flags: flags)
        case .list(let items):
            var values: [BaseValue] = []
            for item in items { values.append(try evaluate(item, scope)) }
            return .list(values)
        case .name(let name): return try resolve(name, scope)
        case .member(.name("formula"), let name) where scope.locals["formula"] == nil: return try formula(name, scope)
        case .member(.name("note"), let name) where scope.locals["note"] == nil: return property(name, of: scope.path)
        case .member(let base, let name): return member(try evaluate(base, scope), name)
        case .index(.name("formula"), let key) where scope.locals["formula"] == nil:
            return try formula(try evaluate(key, scope).display, scope)
        case .index(.name("note"), let key) where scope.locals["note"] == nil:
            return property(try evaluate(key, scope).display, of: scope.path)
        case .index(let base, let key): return subscripted(try evaluate(base, scope), try evaluate(key, scope))
        case .call(.name(let name), let arguments) where scope.locals[name] == nil: return try global(name, arguments, scope)
        case .call(.member(let receiver, let name), let arguments): return try method(name, on: receiver, arguments, scope)
        case .call: throw .invalid("Only a function or a method can be called.")
        case .unary("!", let inner): return .bool(!(try evaluate(inner, scope)).isTruthy)
        case .unary(_, let inner):
            switch try evaluate(inner, scope) {
            case .number(let n): return .number(-n)
            case .duration(let months, let seconds): return .duration(months: -months, seconds: -seconds)
            case .null: return .null
            case let other: throw .invalid("A \(other.typeName) can't be negative.")
            }
        case .binary("&&", let a, let b):
            let left = try evaluate(a, scope)
            return left.isTruthy ? try evaluate(b, scope) : left
        case .binary("||", let a, let b):
            let left = try evaluate(a, scope)
            return left.isTruthy ? left : try evaluate(b, scope)
        case .binary(let op, let a, let b): return try binary(op, try evaluate(a, scope), try evaluate(b, scope))
        }
    }

    private func resolve(_ name: String, _ scope: Scope) throws(BaseFailure) -> BaseValue {
        if let local = scope.locals[name] { return local }
        switch name {
        case "file": return .file(scope.path)
        case "this": return this.map { .file($0) } ?? .null
        case "note": return field("properties", of: scope.path)
        case "formula":
            var values: [String: BaseValue] = [:]
            for name in formulas.keys { values[name] = try formula(name, scope) }
            return .object(formulas.keys.sorted(), values)
        default: return property(name, of: scope.path)
        }
    }

    /// `formula.name` for this row: once, and never through itself.
    package func formula(_ name: String, _ scope: Scope) throws(BaseFailure) -> BaseValue {
        guard let expression = formulas[name] else { throw .invalid("There's no formula “\(name)”.") }
        // A formula sees the row, not a lambda's locals around it: one value a row.
        if cachedRow != scope.path {
            cachedRow = scope.path
            formulaCache = [:]
        }
        if let cached = formulaCache[name] { return try cached.get() }
        guard formulaStack.insert(name).inserted else { throw .invalid("formula.\(name) refers to itself.") }
        defer { formulaStack.remove(name) }
        let result: Result<BaseValue, BaseFailure>
        switch expression {
        case .failure(let failure): result = .failure(failure)
        case .success(let expression):
            result = Result { () throws(BaseFailure) -> BaseValue in try evaluate(expression, Scope(path: scope.path)) }
        }
        // Back on its row: a formula reading another file's may have moved it.
        if cachedRow == scope.path { formulaCache[name] = result }
        return try result.get()
    }

    private func member(_ value: BaseValue, _ name: String) -> BaseValue {
        switch value {
        case .file(let path): return field(name, of: path)
        case .object(_, let values): return values[name] ?? .null
        case .link(let path?, _, _) where name == "file": return .file(path)
        case .date(let date, _):
            let parts = calendar.dateComponents([.year, .month, .day, .hour, .minute, .second, .nanosecond], from: date)
            switch name {
            case "year": return .number(Double(parts.year ?? 0))
            case "month": return .number(Double(parts.month ?? 0))
            case "day": return .number(Double(parts.day ?? 0))
            case "hour": return .number(Double(parts.hour ?? 0))
            case "minute": return .number(Double(parts.minute ?? 0))
            case "second": return .number(Double(parts.second ?? 0))
            case "millisecond": return .number(Double((parts.nanosecond ?? 0) / 1_000_000))
            default: return .null
            }
        case .string(let s) where name == "length": return .number(Double(s.count))
        case .list(let l) where name == "length": return .number(Double(l.count))
        default: return .null
        }
    }

    private func subscripted(_ value: BaseValue, _ key: BaseValue) -> BaseValue {
        switch (value, key) {
        case (.list(let items), .number(let n)):
            guard n == n.rounded(), n >= 0, n < Double(items.count) else { return .null }
            return items[Int(n)]
        case (.object(_, let values), _): return values[key.display] ?? .null
        case (.file, _): return member(value, key.display)
        case (.string(let s), .number(let n)):
            guard n == n.rounded(), n >= 0, n < Double(s.count) else { return .null }
            return .string(String(s[s.index(s.startIndex, offsetBy: Int(n))]))
        default: return .null
        }
    }

    // MARK: Operators

    private func binary(_ op: String, _ a: BaseValue, _ b: BaseValue) throws(BaseFailure) -> BaseValue {
        switch op {
        case "==": return .bool(equal(a, b))
        case "!=": return .bool(!equal(a, b))
        case "<", ">", "<=", ">=":
            guard let order = compare(a, b) else { return .bool(false) }
            switch op {
            case "<": return .bool(order == .orderedAscending)
            case ">": return .bool(order == .orderedDescending)
            case "<=": return .bool(order != .orderedDescending)
            default: return .bool(order != .orderedAscending)
            }
        case "+": return try add(a, b, sign: 1)
        case "-": return try add(a, b, sign: -1)
        case "*", "/", "%":
            switch (a, b) {
            case (.null, _), (_, .null): return .null
            case (.number(let x), .number(let y)):
                if op == "*" { return .number(x * y) }
                guard y != 0 else { return .null }
                return .number(op == "/" ? x / y : x.truncatingRemainder(dividingBy: y))
            case (.duration(let months, let seconds), .number(let n)) where op != "%":
                let factor = op == "*" ? n : (n == 0 ? .nan : 1 / n)
                guard factor.isFinite, abs(Double(months) * factor) < 1e7 else { return .null }
                return .duration(months: Int((Double(months) * factor).rounded()), seconds: seconds * factor)
            default: throw .invalid("\(a.typeName) \(op) \(b.typeName) isn't defined.")
            }
        default: throw .invalid("“\(op)” isn't an operator.")
        }
    }

    private func asDuration(_ value: BaseValue) -> (months: Int, seconds: Double)? {
        switch value {
        case .duration(let months, let seconds): return (months, seconds)
        case .string(let s): if case .duration(let months, let seconds)? = BaseValue.duration(s) { return (months, seconds) }
        default: break
        }
        return nil
    }

    private func asDate(_ value: BaseValue) -> (Date, Bool)? {
        switch value {
        case .date(let date, let time): return (date, time)
        case .string(let s): if case .date(let date, let time)? = BaseValue.date(s) { return (date, time) }
        default: break
        }
        return nil
    }

    private func add(_ a: BaseValue, _ b: BaseValue, sign: Double) throws(BaseFailure) -> BaseValue {
        switch (a, b) {
        case (.number(let x), .number(let y)): return .number(x + sign * y)
        case (.date(let date, let time), _):
            if sign < 0, let other = asDate(b) {
                return .duration(months: 0, seconds: date.timeIntervalSince(other.0))
            }
            guard let duration = asDuration(b) else {
                if case .null = b { return .null }
                throw .invalid("A date takes a duration: date + \"1d\".")
            }
            let (months, seconds) = (duration.months, duration.seconds)
            let s = Int(sign)
            var moved = calendar.date(byAdding: .month, value: s * months, to: date) ?? date
            moved = moved.addingTimeInterval(sign * seconds)
            let whole = seconds.truncatingRemainder(dividingBy: 86_400) == 0
            return .date(moved, time: time || !whole)
        case (.duration(let m1, let s1), _):
            guard let other = asDuration(b) else { break }
            return .duration(months: m1 + Int(sign) * other.months, seconds: s1 + sign * other.seconds)
        case (.list(let x), .list(let y)) where sign > 0: return .list(x + y)
        case (.null, _), (_, .null):
            if sign > 0, case .string(let s) = a { return .string(s) }
            if sign > 0, case .string(let s) = b { return .string(s) }
            return .null
        case (.string, _) where sign > 0, (_, .string) where sign > 0:
            return .string(a.display + b.display)
        default: break
        }
        throw .invalid("\(a.typeName) \(sign > 0 ? "+" : "-") \(b.typeName) isn't defined.")
    }

    /// `==`: links by the file they mean (`author == this`), else their
    /// text; a date and its text alike; numbers and numeric text alike.
    package func equal(_ a: BaseValue, _ b: BaseValue) -> Bool {
        switch (a, b) {
        case (.null, .null): return true
        case (.null, _), (_, .null): return false
        case (.link(let p1, let t1, _), .link(let p2, let t2, _)):
            if let p1, let p2 { return p1 == p2 }
            return p1 == nil && p2 == nil && t1.caseInsensitiveCompare(t2) == .orderedSame
        case (.link(let path, _, _), .file(let file)), (.file(let file), .link(let path, _, _)): return path == file
        case (.link(let path, let target, _), .string(let text)), (.string(let text), .link(let path, let target, _)):
            if target.caseInsensitiveCompare(text) == .orderedSame { return true }
            return path.map { basename($0).caseInsensitiveCompare(text) == .orderedSame } ?? false
        case (.file(let x), .file(let y)): return x == y
        case (.number(let x), .number(let y)): return x == y
        case (.number(let x), .string(let s)), (.string(let s), .number(let x)): return Double(s) == x
        case (.list(let x), .list(let y)): return x.count == y.count && zip(x, y).allSatisfy { equal($0, $1) }
        case (.date, _), (_, .date): return compare(a, b) == .orderedSame
        case (.regex(let p1, let f1), .regex(let p2, let f2)): return p1 == p2 && f1 == f2
        default: return a == b
        }
    }

    /// `<`'s order; nil when the two can't be ordered.
    package func compare(_ a: BaseValue, _ b: BaseValue) -> ComparisonResult? {
        func order<T: Comparable>(_ x: T, _ y: T) -> ComparisonResult { x == y ? .orderedSame : x < y ? .orderedAscending : .orderedDescending }
        switch (a, b) {
        case (.number(let x), .number(let y)): return order(x, y)
        case (.number(let x), .string(let s)): return Double(s).map { order(x, $0) }
        case (.string(let s), .number(let y)): return Double(s).map { order($0, y) }
        case (.bool(let x), .bool(let y)): return order(x ? 1 : 0, y ? 1 : 0)
        case (.duration(let m1, let s1), .duration(let m2, let s2)): return order(Double(m1) * 2_629_746 + s1, Double(m2) * 2_629_746 + s2)
        case (.date, _), (_, .date):
            guard let x = asDate(a), let y = asDate(b) else { return nil }
            // A day against a day and time: the day is compared.
            if !x.1 || !y.1 {
                return order(calendar.startOfDay(for: x.0), calendar.startOfDay(for: y.0))
            }
            return order(x.0, y.0)
        case (.string(let x), .string(let y)): return x.compare(y)
        case (.link, _), (.file, _): return a.display.compare(b.display)
        default: return nil
        }
    }

    /// A sort's order: nothing last whichever way, numbers and dates as
    /// themselves, text as Finder orders names.
    package func sortOrder(_ a: BaseValue, _ b: BaseValue) -> ComparisonResult {
        if a.isEmpty || b.isEmpty { return a.isEmpty == b.isEmpty ? .orderedSame : (a.isEmpty ? .orderedDescending : .orderedAscending) }
        switch (a, b) {
        case (.string(let x), .string(let y)): return x.localizedStandardCompare(y)
        default: break
        }
        return compare(a, b) ?? a.display.localizedStandardCompare(b.display)
    }

    // MARK: Functions

    /// The documented functions run here; a documented one missing from
    /// these is unsupported — said, never guessed.
    package static let supported: Set<String> = [
        // Global
        "if", "now", "today", "date", "duration", "number", "list", "link", "file", "max", "min", "escapeHTML",
        // Any
        "isTruthy", "isType", "toString",
        // Date
        "format", "time", "relative", "isEmpty",
        // String
        "contains", "containsAll", "containsAny", "endsWith", "startsWith", "lower", "replace", "repeat", "reverse", "slice", "split", "title",
        "trim",
        // Number
        "abs", "ceil", "floor", "round", "toFixed",
        // List
        "filter", "flat", "join", "map", "reduce", "sort", "unique",
        // Link, File
        "asFile", "linksTo", "asLink", "hasLink", "hasProperty", "hasTag", "inFolder",
        // Object, RegExp
        "keys", "values", "matches",
    ]

    private func arguments(_ arguments: [BaseExpr], _ scope: Scope) throws(BaseFailure) -> [BaseValue] {
        var values: [BaseValue] = []
        for argument in arguments { values.append(try evaluate(argument, scope)) }
        return values
    }

    private func unsupported(_ name: String) -> BaseFailure {
        unsupported.insert(name + "()")
        return .unsupported(name + "()")
    }

    private func global(_ name: String, _ raw: [BaseExpr], _ scope: Scope) throws(BaseFailure) -> BaseValue {
        switch name {
        case "if":
            guard raw.count >= 2 else { throw .invalid("if() takes a condition and a value.") }
            if try evaluate(raw[0], scope).isTruthy { return try evaluate(raw[1], scope) }
            return raw.count > 2 ? try evaluate(raw[2], scope) : .null
        case "now": return .date(now, time: true)
        case "today": return .date(calendar.startOfDay(for: now), time: false)
        default: break
        }
        let args = try arguments(raw, scope)
        let first = args.first ?? .null
        switch name {
        case "date":
            if case .date = first { return first }
            guard case .string(let text) = first, let date = BaseValue.date(text) else {
                throw .invalid("date() takes YYYY-MM-DD or YYYY-MM-DD HH:mm:ss.")
            }
            return date
        case "duration":
            if case .duration = first { return first }
            guard let duration = BaseValue.duration(first.display) else { throw .invalid("duration() takes \"1d\", \"2 hours\"…") }
            return duration
        case "number":
            switch first {
            case .number: return first
            case .bool(let b): return .number(b ? 1 : 0)
            case .date(let date, _): return .number((date.timeIntervalSince1970 * 1000).rounded())
            case .string(let s):
                guard let n = Double(s.trimmingCharacters(in: .whitespaces)) else { throw .invalid("“\(s)” isn't a number.") }
                return .number(n)
            case .null: return .null
            default: throw .invalid("A \(first.typeName) isn't a number.")
            }
        case "list":
            if case .list = first { return first }
            return .list(first == .null ? [] : [first])
        case "link":
            let display = args.count > 1 ? args[1].display : nil
            switch first {
            case .file(let path): return .link(path: path, target: basename(path), display: display)
            case .link(let path, let target, _): return .link(path: path, target: target, display: display ?? nil)
            case .string(let s):
                if s.hasPrefix("http://") || s.hasPrefix("https://") { return .string(s) }
                var inner = s
                if inner.hasPrefix("[["), inner.hasSuffix("]]") { inner = String(inner.dropFirst(2).dropLast(2)) }
                return link(inner, from: scope.path, display: display)
            default: return .null
            }
        case "file":
            switch first {
            case .file: return first
            case .link(let path, _, _): return path.map { .file($0) } ?? .null
            case .string(let s):
                var inner = s
                if inner.hasPrefix("[["), inner.hasSuffix("]]") { inner = String(inner.dropFirst(2).dropLast(2)) }
                if case .link(let path?, _, _) = link(inner, from: scope.path) { return .file(path) }
                return .null
            default: return .null
            }
        case "max", "min":
            let numbers = args.compactMap { value -> Double? in if case .number(let n) = value { return n } else { return nil } }
            guard let pick = name == "max" ? numbers.max() : numbers.min() else { return .null }
            return .number(pick)
        case "escapeHTML":
            return .string(
                first.display.replacingOccurrences(of: "&", with: "&amp;", options: .literal).replacingOccurrences(of: "<", with: "&lt;", options: .literal)
                    .replacingOccurrences(of: ">", with: "&gt;", options: .literal).replacingOccurrences(of: "\"", with: "&quot;", options: .literal).replacingOccurrences(
                        of: "'", with: "&#39;", options: .literal))
        default: throw unsupported(name)
        }
    }

    private func method(_ name: String, on receiverExpression: BaseExpr, _ raw: [BaseExpr], _ scope: Scope) throws(BaseFailure) -> BaseValue {
        let receiver = try evaluate(receiverExpression, scope)
        // A list's lambdas see each item as `value` and its place as `index`.
        if case .list(let items) = receiver, ["filter", "map", "reduce"].contains(name) {
            guard let body = raw.first else { throw .invalid("\(name)() takes an expression of value.") }
            var locals = scope
            var out: [BaseValue] = []
            var acc: BaseValue = .null
            if name == "reduce" { acc = raw.count > 1 ? try evaluate(raw[1], scope) : .null }
            for (i, item) in items.enumerated() {
                locals.locals["value"] = item
                locals.locals["index"] = .number(Double(i))
                if name == "reduce" { locals.locals["acc"] = acc }
                let result = try evaluate(body, locals)
                switch name {
                case "filter": if result.isTruthy { out.append(item) }
                case "map": out.append(result)
                default: acc = result
                }
            }
            return name == "reduce" ? acc : .list(out)
        }
        let args = try arguments(raw, scope)
        // Any value's.
        switch name {
        case "isTruthy": return .bool(receiver.isTruthy)
        case "isType": return .bool(receiver.typeName == (args.first?.display.lowercased() ?? ""))
        case "toString": return .string(receiver.display)
        case "isEmpty": return .bool(receiver.isEmpty)
        default: break
        }
        guard Self.supported.contains(name) else { throw unsupported(name) }
        switch receiver {
        case .null: return .null
        case .string(let s):
            if ["date", "format", "time", "relative"].contains(name), case .date(let date, let time)? = BaseValue.date(s) {
                return try dateMethod(name, date, time, args)
            }
            return try stringMethod(name, s, args)
        case .date(let date, let time): return try dateMethod(name, date, time, args)
        case .number(let n): return try numberMethod(name, n, args)
        case .list(let items): return try listMethod(name, items, args)
        case .file(let path): return try fileMethod(name, path, args, scope)
        case .link(let path, let target, _):
            switch name {
            case "asFile": return path.map { .file($0) } ?? .null
            case "linksTo":
                guard let path else { return .bool(false) }
                let wanted = args.first ?? .null
                return .bool(linkedPaths(of: path).contains { self.equal(.file($0), wanted) })
            default:
                // A link is its text to the string methods.
                return try stringMethod(name, target, args)
            }
        case .object(let keys, let values):
            switch name {
            case "keys": return .list(keys.map { .string($0) })
            case "values": return .list(keys.map { values[$0] ?? .null })
            default: break
            }
        case .regex(let pattern, let flags):
            if name == "matches" {
                return .bool(
                    Self.regex(pattern, flags).map { regex in
                        let text = args.first?.display ?? ""
                        return regex.firstMatch(in: text, range: NSRange(text.startIndex..., in: text)) != nil
                    } ?? false)
            }
        default: break
        }
        throw .invalid("\(name)() isn't a method of a \(receiver.typeName).")
    }

    private static func regex(_ pattern: String, _ flags: String) -> NSRegularExpression? {
        var options: NSRegularExpression.Options = []
        if flags.contains("i") { options.insert(.caseInsensitive) }
        if flags.contains("m") { options.insert(.anchorsMatchLines) }
        if flags.contains("s") { options.insert(.dotMatchesLineSeparators) }
        return try? NSRegularExpression(pattern: pattern, options: options)
    }

    private func integer(_ value: BaseValue?, default fallback: Int? = nil) throws(BaseFailure) -> Int? {
        guard let value else { return fallback }
        guard case .number(let n) = value, n.isFinite, abs(n) < 1e9 else {
            if case .null = value { return fallback }
            throw .invalid("A whole number is wanted, not \(value.display).")
        }
        return Int(n)
    }

    private func slice<T>(_ items: [T], _ args: [BaseValue]) throws(BaseFailure) -> [T] {
        let count = items.count
        func clamp(_ i: Int) -> Int { i < 0 ? max(0, count + i) : min(i, count) }
        let start = clamp(try integer(args.first, default: 0) ?? 0)
        let end = clamp(try integer(args.count > 1 ? args[1] : nil, default: count) ?? count)
        return start < end ? Array(items[start..<end]) : []
    }

    private func stringMethod(_ name: String, _ s: String, _ args: [BaseValue]) throws(BaseFailure) -> BaseValue {
        let words = args.map(\.display)
        switch name {
        case "contains": return .bool(s.contains(words.first ?? ""))
        case "containsAll": return .bool(words.allSatisfy { s.contains($0) })
        case "containsAny": return .bool(words.contains { s.contains($0) })
        case "startsWith": return .bool(s.hasPrefix(words.first ?? ""))
        case "endsWith": return .bool(s.hasSuffix(words.first ?? ""))
        case "lower": return .string(s.lowercased())
        case "title": return .string(s.capitalized)
        case "trim": return .string(s.trimmingCharacters(in: .whitespacesAndNewlines))
        case "reverse": return .string(String(s.reversed()))
        case "repeat":
            let count = try integer(args.first, default: 0) ?? 0
            guard count >= 0, count * max(s.count, 1) <= 100_000 else { throw .invalid("repeat() would make too long a text.") }
            return .string(String(repeating: s, count: count))
        case "slice": return .string(String(try slice(Array(s), args)))
        case "split":
            guard let separator = args.first else { return .list([.string(s)]) }
            var parts: [String]
            if case .regex(let pattern, let flags) = separator {
                guard let regex = Self.regex(pattern, flags) else { throw .invalid("/\(pattern)/ isn't a regular expression.") }
                let ns = s as NSString
                parts = []
                var last = 0
                for match in regex.matches(in: s, range: NSRange(location: 0, length: ns.length)) where match.range.length > 0 {
                    parts.append(ns.substring(with: NSRange(location: last, length: match.range.location - last)))
                    last = match.range.location + match.range.length
                }
                parts.append(ns.substring(from: last))
            } else {
                let sep = separator.display
                parts = sep.isEmpty ? s.map(String.init) : s.components(separatedBy: sep)
            }
            if let n = try integer(args.count > 1 ? args[1] : nil), n >= 0 { parts = Array(parts.prefix(n)) }
            return .list(parts.map { .string($0) })
        case "replace":
            guard args.count >= 2 else { throw .invalid("replace() takes a pattern and its replacement.") }
            let replacement = args[1].display
            if case .regex(let pattern, let flags) = args[0] {
                guard let regex = Self.regex(pattern, flags) else { throw .invalid("/\(pattern)/ isn't a regular expression.") }
                let ns = s as NSString
                let all = NSRange(location: 0, length: ns.length)
                // Without `g`, only the first.
                let range = flags.contains("g") ? all : (regex.firstMatch(in: s, range: all)?.range ?? NSRange(location: 0, length: 0))
                return .string(regex.stringByReplacingMatches(in: s, range: range, withTemplate: replacement))
            }
            return .string(s.replacingOccurrences(of: args[0].display, with: replacement))
        default: throw .invalid("\(name)() isn't a method of a string.")
        }
    }

    private func dateMethod(_ name: String, _ date: Date, _ time: Bool, _ args: [BaseValue]) throws(BaseFailure) -> BaseValue {
        switch name {
        case "date": return .date(calendar.startOfDay(for: date), time: false)
        case "format": return .string(MomentFormat.string(from: date, format: args.first?.display ?? "YYYY-MM-DD"))
        case "time": return .string(MomentFormat.string(from: date, format: "HH:mm:ss"))
        case "relative":
            let formatter = RelativeDateTimeFormatter()
            formatter.locale = Locale(identifier: "en_US_POSIX")
            return .string(formatter.localizedString(for: date, relativeTo: now))
        default: throw .invalid("\(name)() isn't a method of a date.")
        }
    }

    private func numberMethod(_ name: String, _ n: Double, _ args: [BaseValue]) throws(BaseFailure) -> BaseValue {
        switch name {
        case "abs": return .number(abs(n))
        case "ceil": return .number(n.rounded(.up))
        case "floor": return .number(n.rounded(.down))
        case "round":
            let digits = min(max(try integer(args.first, default: 0) ?? 0, 0), 15)
            let scale = pow(10, Double(digits))
            return .number((n * scale).rounded(.toNearestOrAwayFromZero) / scale)
        case "toFixed":
            let digits = min(max(try integer(args.first, default: 0) ?? 0, 0), 20)
            return .string(String(format: "%.\(digits)f", n))
        default: throw .invalid("\(name)() isn't a method of a number.")
        }
    }

    private func listMethod(_ name: String, _ items: [BaseValue], _ args: [BaseValue]) throws(BaseFailure) -> BaseValue {
        func has(_ wanted: BaseValue) -> Bool { items.contains { equal($0, wanted) } }
        switch name {
        case "contains": return .bool(has(args.first ?? .null))
        case "containsAll": return .bool(args.allSatisfy(has))
        case "containsAny": return .bool(args.contains(where: has))
        case "join": return .string(items.map(\.display).joined(separator: args.first?.display ?? ","))
        case "reverse": return .list(items.reversed())
        case "slice": return .list(try slice(items, args))
        case "sort": return .list(items.sorted { sortOrder($0, $1) == .orderedAscending })
        case "unique":
            var out: [BaseValue] = []
            for item in items where !out.contains(where: { equal($0, item) }) { out.append(item) }
            return .list(out)
        case "flat":
            return .list(items.flatMap { item -> [BaseValue] in if case .list(let inner) = item { return inner } else { return [item] } })
        default: throw .invalid("\(name)() isn't a method of a list.")
        }
    }

    private func fileMethod(_ name: String, _ path: String, _ args: [BaseValue], _ scope: Scope) throws(BaseFailure) -> BaseValue {
        switch name {
        case "asLink": return .link(path: path, target: basename(path), display: args.first?.display)
        case "hasProperty":
            guard shows(path), let doc = index.document(path), let key = args.first?.display else { return .bool(false) }
            return .bool(doc.properties[key] != nil || doc.properties.keys.contains { $0.caseInsensitiveCompare(key) == .orderedSame })
        case "hasTag":
            guard shows(path) else { return .bool(false) }
            let tags = (index.document(path)?.allTags ?? []).map { $0.lowercased() }
            return .bool(
                args.contains { arg in
                    var wanted = arg.display.lowercased()
                    if wanted.hasPrefix("#") { wanted.removeFirst() }
                    return !wanted.isEmpty && tags.contains { $0 == wanted || $0.hasPrefix(wanted + "/") }
                })
        case "inFolder":
            let folder = (args.first?.display ?? "").trimmingCharacters(in: CharacterSet(charactersIn: "/"))
            return .bool(folder.isEmpty || path.lowercased().hasPrefix(folder.lowercased() + "/"))
        case "hasLink":
            let target: String?
            switch args.first ?? .null {
            case .file(let other): target = other
            case .link(let other, _, _): target = other
            case .string(let text):
                if case .link(let other, _, _) = link(text.hasPrefix("[[") ? String(text.dropFirst(2).dropLast(2)) : text, from: path) {
                    target = other
                } else {
                    target = nil
                }
            default: target = nil
            }
            guard let target else { return .bool(false) }
            return .bool(linkedPaths(of: path).contains(target))
        default: throw .invalid("\(name)() isn't a method of a file.")
        }
    }
}
