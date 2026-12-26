import Foundation

/// F12 in a console: the table a name in a statement stands for — written
/// out, qualified, quoted, or an alias — among the tables a connection has
/// read, its names compared as the engine compares them. A column goes to
/// its table only where the statement leaves no doubt which that is. Pure.
package struct SQLTarget {
    package enum Answer: Equatable {
        /// The table — or, of one name in several schemas, each, the default schema's first.
        case tables([CatalogTable])
        /// Not known until this schema is read.
        case read(schema: String)
        /// There is none, or no telling: why, for the person.
        case nothing(String)
    }

    package static func find(at offset: Int, in statement: String, dialect: SQLDialect, catalog: SQLCompletion.Catalog) -> Answer {
        guard case .success(let all) = SQLScanner.tokens(statement, dialect: dialect) else {
            return .nothing("This statement can't be read for its names.")
        }
        let read = SQLTarget(tokens: all.filter { !$0.isComment }, dialect: dialect, catalog: catalog)
        return read.answer(at: offset)
    }

    // MARK: Read once

    struct Name: Equatable {
        var text: String
        var quoted: Bool
    }

    /// `schema.table`, or `alias.column`: names with dots between them.
    private struct Chain {
        var parts: [Name]
        var tokens: Range<Int>
        /// The parenthesis it is in, and which side of a UNION, outermost first.
        var scope: [Int]
    }

    private struct Source {
        /// nil: a subquery, or a function's rows.
        var chain: Chain?
        var alias: Name?
        var aliasToken: Int?
        var scope: [Int]
    }

    private let tokens: [SQLScanner.Token]
    private let dialect: SQLDialect
    private let catalog: SQLCompletion.Catalog
    /// Each token's scope.
    private var scopes: [[Int]] = []
    private var sources: [Source] = []
    private var ctes: [Name] = []
    private var cteTokens: Set<Int> = []

    private init(tokens: [SQLScanner.Token], dialect: SQLDialect, catalog: SQLCompletion.Catalog) {
        self.tokens = tokens
        self.dialect = dialect
        self.catalog = catalog
        readScopes()
        readCTEs()
        readSources()
    }

    private func keyword(_ i: Int) -> String { tokens.indices.contains(i) ? tokens[i].keyword : "" }
    private func symbol(_ i: Int) -> String { tokens.indices.contains(i) && tokens[i].kind == .symbol ? tokens[i].text : "" }
    private func isName(_ i: Int) -> Bool { tokens.indices.contains(i) && (tokens[i].kind == .name || (tokens[i].kind == .word && !Self.reserved.contains(tokens[i].keyword))) }

    private mutating func readScopes() {
        var stack = [0]
        var next = 1
        for i in tokens.indices {
            if symbol(i) == ")", stack.count > 1 {
                stack.removeLast()
            } else if ["UNION", "INTERSECT", "EXCEPT", "MINUS"].contains(keyword(i)) {
                stack[stack.count - 1] = next
                next += 1
            }
            scopes.append(stack)
            if symbol(i) == "(" {
                stack.append(next)
                next += 1
            }
        }
    }

    /// Past the parenthesis that opens at `i`; the end when it never closes.
    private func past(_ i: Int) -> Int {
        var depth = 0
        for j in i..<tokens.count {
            if symbol(j) == "(" { depth += 1 }
            if symbol(j) == ")" {
                depth -= 1
                if depth == 0 { return j + 1 }
            }
        }
        return tokens.count
    }

    private mutating func readCTEs() {
        for start in tokens.indices where keyword(start) == "WITH" {
            var i = start + 1
            if keyword(i) == "RECURSIVE" { i += 1 }
            while isName(i) {
                let name = i
                i += 1
                if symbol(i) == "(" { i = past(i) }
                guard keyword(i) == "AS" else { break }
                i += 1
                while ["NOT", "MATERIALIZED"].contains(keyword(i)) { i += 1 }
                guard symbol(i) == "(" else { break }
                ctes.append(Name(text: tokens[name].name ?? "", quoted: tokens[name].kind == .name))
                cteTokens.insert(name)
                i = past(i)
                guard symbol(i) == "," else { break }
                i += 1
            }
        }
    }

    /// The names joined by dots that token `i` is one of.
    private func chain(around i: Int) -> Chain? {
        guard tokens.indices.contains(i), tokens[i].name != nil else { return nil }
        var first = i
        while symbol(first - 1) == ".", tokens.indices.contains(first - 2), tokens[first - 2].name != nil { first -= 2 }
        var last = i
        while symbol(last + 1) == ".", tokens.indices.contains(last + 2), tokens[last + 2].name != nil { last += 2 }
        return Chain(parts: parts(first...last), tokens: first..<(last + 1), scope: scopes[i])
    }

    private func parts(_ range: ClosedRange<Int>) -> [Name] {
        stride(from: range.lowerBound, through: range.upperBound, by: 2).flatMap { i -> [Name] in
            let name = tokens[i].name ?? ""
            let quoted = tokens[i].kind == .name
            // BigQuery's `project.dataset.table` is one quoted path.
            if dialect.engine == .bigquery, quoted { return name.split(separator: ".").map { Name(text: String($0), quoted: true) } }
            return [Name(text: name, quoted: quoted)]
        }
    }

    private mutating func readSources() {
        var i = 0
        /// The scopes whose FROM list a comma goes on.
        var listing: Set<[Int]> = []
        while i < tokens.count {
            let word = keyword(i)
            let scope = scopes[i]
            var expects = false
            switch word {
            // `extract(year FROM x)`, `IS DISTINCT FROM`, `trim(both FROM x)` name no table.
            case "FROM":
                expects = keyword(i - 1) != "DISTINCT" && !isArgument(i)
                if expects { listing.insert(scope) }
            case "JOIN", "INTO", "UPDATE", "TABLE", "REFERENCES", "USING": expects = word != "USING" || symbol(i + 1) != "("
            case "WHERE", "GROUP", "ORDER", "HAVING", "LIMIT", "SET", "ON", "WINDOW", "UNION", "INTERSECT", "EXCEPT", "VALUES", "SELECT", "RETURNING":
                listing.remove(scope)
            default: expects = symbol(i) == "," && listing.contains(scope)
            }
            i += 1
            guard expects else { continue }
            while ["ONLY", "LATERAL", "IF", "NOT", "EXISTS", "OVERWRITE", "IGNORE"].contains(keyword(i)) { i += 1 }
            i = readSource(at: i, scope: scope)
        }
    }

    /// Whether a FROM is inside a function's parentheses: no SELECT before it there.
    private func isArgument(_ i: Int) -> Bool {
        guard scopes[i].count > 1 else { return false }
        for j in stride(from: i - 1, through: 0, by: -1) {
            if scopes[j] == scopes[i], ["SELECT", "DELETE"].contains(keyword(j)) { return false }
            if scopes[j].count < scopes[i].count { return true }
        }
        return true
    }

    private mutating func readSource(at start: Int, scope: [Int]) -> Int {
        var i = start
        var source = Source(scope: scope)
        if symbol(i) == "(" {
            // A subquery's insides are read on their own; its alias is after it.
            let end = past(i)
            source.alias = alias(at: end).map {
                source.aliasToken = $0; return name($0)
            }
            sources.append(source)
            return i + 1
        }
        guard isName(i), let chain = chain(around: i) else { return start }
        i = chain.tokens.upperBound
        if symbol(i) == "(", !["INTO", "TABLE", "REFERENCES"].contains(keyword(start - 1)) {
            // A function's rows: `generate_series(1, 3) g`.
            i = past(i)
        } else {
            source.chain = chain
        }
        if let at = alias(at: i) {
            source.alias = name(at)
            source.aliasToken = at
            i = at + 1
        }
        sources.append(source)
        return i
    }

    private func name(_ i: Int) -> Name { Name(text: tokens[i].name ?? "", quoted: tokens[i].kind == .name) }

    /// The alias at `i`, after an AS or none.
    private func alias(at i: Int) -> Int? {
        if keyword(i) == "AS" { return tokens.indices.contains(i + 1) && tokens[i + 1].name != nil ? i + 1 : nil }
        return isName(i) && symbol(i + 1) != "(" && symbol(i + 1) != "." ? i : nil
    }

    // MARK: Names, as the engine compares them

    /// Whether a name written in the statement is one of the catalog's.
    /// MySQL's tables follow its server's file system: `find` takes the
    /// exact one first.
    static func isSame(_ written: Name, _ known: String, dialect: SQLDialect) -> Bool {
        switch dialect.engine {
        case .postgres: written.quoted ? written.text == known : written.text.lowercased() == known
        case .oracle: written.quoted ? written.text == known : written.text.uppercased() == known
        case .clickhouse, .bigquery: written.text == known
        case .redshift, .mysql, .mariadb, .sqlite, .duckdb: written.text.caseInsensitiveCompare(known) == .orderedSame
        }
    }

    /// Two names written in the statement: an alias and its use.
    private func isSame(_ a: Name, _ b: Name) -> Bool {
        func folded(_ name: Name) -> String {
            switch dialect.engine {
            case .postgres: name.quoted ? name.text : name.text.lowercased()
            case .oracle: name.quoted ? name.text : name.text.uppercased()
            case .clickhouse, .bigquery: name.text
            case .redshift, .mysql, .mariadb, .sqlite, .duckdb: name.text.lowercased()
            }
        }
        return folded(a) == folded(b)
    }

    // MARK: Finding

    /// The tables a path names; several when its schema isn't given and more than one has it.
    private func tables(_ path: [Name]) -> Answer {
        guard let table = path.last else { return .nothing("No table there.") }
        func named(in schema: String) -> [CatalogTable] {
            let all = catalog.tables[schema] ?? []
            let exact = all.filter { $0.name == table.text }
            if dialect.isMySQL, !exact.isEmpty { return exact }
            return all.filter { Self.isSame(table, $0.name, dialect: dialect) }
        }
        if path.count > 1 {
            let written = path[path.count - 2]
            // `Odd` unquoted is `odd` there, whatever else is called Odd.
            let folds = [.postgres, .oracle].contains(dialect.engine)
            guard let schema = (folds ? nil : catalog.schemas.first { $0 == written.text }) ?? catalog.schemas.first(where: { Self.isSame(written, $0, dialect: dialect) }) else {
                return .nothing("No schema “\(written.text)” on this connection.")
            }
            guard catalog.tables[schema] != nil else { return .read(schema: schema) }
            let found = named(in: schema)
            return found.isEmpty ? .nothing("No table “\(table.text)” in \(schema).") : .tables(found)
        }
        let start = catalog.defaultSchema.flatMap { catalog.schemas.contains($0) ? $0 : nil } ?? catalog.schemas.first
        guard let start else { return .nothing("No schema of this connection has been read.") }
        guard catalog.tables[start] != nil else { return .read(schema: start) }
        let found = ([start] + catalog.schemas.filter { $0 != start }).flatMap(named)
        guard found.isEmpty else { return .tables(found) }
        let unread = catalog.schemas.filter { catalog.tables[$0] == nil }.count
        let more = unread == 0 ? "" : " \(unread) other \(unread == 1 ? "schema isn't" : "schemas aren't") read yet: open \(unread == 1 ? "it" : "them") in the Database panel."
        return .nothing("No table “\(table.text)” in \(unread == 0 ? "this connection's schemas" : "the schemas read").\(more)")
    }

    private func isCTE(_ chain: Chain) -> Bool { chain.parts.count == 1 && ctes.contains { isSame($0, chain.parts[0]) } }

    /// The sources a scope sees, its own first, then those around it.
    private func visible(from scope: [Int]) -> [[Source]] {
        (1...scope.count).reversed().map { depth in sources.filter { $0.scope == Array(scope.prefix(depth)) } }
    }

    private func answer(at offset: Int) -> Answer {
        guard let at = tokens.firstIndex(where: { $0.name != nil && NSLocationInRange(offset, $0.range) }) ?? tokens.firstIndex(where: { $0.name != nil && $0.end == offset }),
            let chain = chain(around: at)
        else { return .nothing("No table's name at the caret.") }
        if cteTokens.contains(at) { return Self.cte(tokens[at].name ?? "") }
        // Written as a table.
        if let source = sources.first(where: { $0.chain?.tokens == chain.tokens }), let path = source.chain { return go(to: source, path) }
        // An alias where it is given.
        if let source = sources.first(where: { $0.aliasToken == at }) { return go(to: source) }
        let around = visible(from: scopes[at])
        // `o.total`, `orders.total`, `shop.orders.total`: what is before the column.
        if chain.parts.count > 1 {
            for level in around {
                if let source = level.first(where: { source in source.alias.map { isSame($0, chain.parts[0]) } ?? false }) { return go(to: source) }
                let named = level.filter { source in
                    guard source.alias == nil, let path = source.chain?.parts else { return false }
                    let written = chain.parts.dropLast()
                    return written.count <= path.count && zip(written.reversed(), path.reversed()).allSatisfy { isSame($0, $1) }
                }
                if named.count == 1 { return go(to: named[0]) }
                if named.count > 1 { return .nothing("More than one table here is called “\(chain.parts[0].text)”.") }
            }
            return tables(chain.parts)
        }
        let name = chain.parts[0]
        if tokens[at].kind == .word, symbol(at + 1) == "(" || Self.reserved.contains(tokens[at].keyword) {
            // Not a name of the catalog's — unless a table is called so.
            if case .tables(let found) = tables([name]) { return .tables(found) }
            return .nothing("“\(name.text)” isn't a table's or a column's name here.")
        }
        for level in around {
            if let source = level.first(where: { source in source.alias.map { isSame($0, name) } ?? false }) { return go(to: source) }
        }
        return column(name, around: around)
    }

    private static func cte(_ name: String) -> Answer { .nothing("“\(name)” is this statement's own (WITH), not a table.") }

    private func go(to source: Source, _ path: Chain? = nil) -> Answer {
        guard let chain = path ?? source.chain else { return .nothing("“\(source.alias?.text ?? "It")” is a subquery or a function's rows, not a table.") }
        if isCTE(chain) { return Self.cte(chain.parts[0].text) }
        return tables(chain.parts)
    }

    /// A bare column: the one table of its scope that has it — every
    /// source there known, or there is no telling.
    private func column(_ name: Name, around: [[Source]]) -> Answer {
        for level in around where !level.isEmpty {
            var holders: [CatalogTable] = []
            for source in level {
                guard let chain = source.chain, !isCTE(chain) else {
                    return .nothing("“\(name.text)” may come from a subquery or a WITH here: there is no telling its table.")
                }
                switch tables(chain.parts) {
                case .read(let schema): return .read(schema: schema)
                case .nothing(let why): return .nothing(why)
                case .tables(let found):
                    guard found.count == 1, let table = found.first else {
                        return .nothing("“\(chain.parts.last?.text ?? "")” is in more than one schema: go to it first, then to its column.")
                    }
                    guard let columns = catalog.columns[table.schema] else { return .read(schema: table.schema) }
                    if columns.contains(where: { $0.table == table.name && $0.name.caseInsensitiveCompare(name.text) == .orderedSame }) { holders.append(table) }
                }
            }
            // One table twice, joined to itself, is still that table.
            let distinct = Set(holders)
            if distinct.count == 1, let table = distinct.first { return .tables([table]) }
            if distinct.count > 1 {
                return .nothing("“\(name.text)” is a column of \(holders.map(\.name).sorted().joined(separator: " and ")): there is no telling which is meant.")
            }
        }
        // A table named elsewhere: `CREATE INDEX i ON orders (…)`.
        let table = tables([name])
        if case .nothing = table, !sources.isEmpty { return .nothing("No table or column “\(name.text)” in what is read of this statement's tables.") }
        return table
    }

    /// Words that end a FROM list or stand where an alias would.
    static let reserved: Set<String> = [
        "SELECT", "FROM", "WHERE", "GROUP", "ORDER", "BY", "HAVING", "LIMIT", "OFFSET", "FETCH", "FOR", "UNION", "INTERSECT", "EXCEPT", "MINUS", "JOIN",
        "INNER", "LEFT", "RIGHT", "FULL", "CROSS", "OUTER", "NATURAL", "ON", "USING", "AS", "SET", "VALUES", "RETURNING", "WITH", "AND", "OR", "NOT", "IN",
        "IS", "NULL", "LIKE", "BETWEEN", "CASE", "WHEN", "THEN", "ELSE", "END", "EXISTS", "DISTINCT", "ALL", "INTO", "UPDATE", "DELETE", "INSERT", "CREATE",
        "ALTER", "DROP", "TABLE", "WINDOW", "QUALIFY", "SAMPLE", "FINAL", "PREWHERE", "TABLESAMPLE", "LATERAL", "ASOF", "ANY", "ASC", "DESC", "DEFAULT", "CASCADE",
        "RESTRICT", "ADD", "REFERENCES", "INDEXED", "FORCE", "IGNORE", "USE", "START", "CONNECT", "PIVOT", "UNPIVOT", "SETTINGS", "FORMAT", "ARRAY",
    ]
}
