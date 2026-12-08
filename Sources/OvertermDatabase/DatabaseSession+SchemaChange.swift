import Foundation

/// The catalog after a statement changed it: whoever ran it —
/// the person's console, an agent's `db_query` —, what it touched is
/// dropped at once, so completion and an agent's next `db_schema` read it
/// afresh, and what the panel shows is read again once statements stop
/// coming: a migration's 200 statements are read once, at its end.
extension DatabaseSession {
    /// After a run: what its statements that answered changed. A kind whose
    /// SQL `SQLSchemaChange` doesn't read drops everything on a write, as it always did.
    func schemaChanged(after ran: [String]) {
        guard !ran.isEmpty else { return }
        if let engine = connection.kind.schemaChangeEngine {
            schemaChanged(SQLSchemaChange.of(ran, engine: engine))
        } else if ran.contains(where: { !connection.kind.onlyReads($0) }) {
            schemaChanged(.all)
        }
    }

    /// Drops what the change touched, then reads again what the panel
    /// shows once no change has come for `rereadDelay`.
    package func schemaChanged(_ change: SQLSchemaChange) {
        guard !change.isNone else { return }
        dropCatalog(change)
        rereading?.cancel()
        rereading = Task { [weak self] in
            try? await Task.sleep(for: Self.rereadDelay)
            guard !Task.isCancelled, let self else { return }
            self.rereading = nil
            await self.rereadShown()
        }
    }

    /// Exactly what the change touched: a table's schema's tables and
    /// columns and its structure; a schema's every structure; the schema
    /// list marked to read again; everything when nothing more can be said.
    func dropCatalog(_ change: SQLSchemaChange) {
        catalogGeneration += 1
        if change.everything {
            tables = [:]
            columns = [:]
            structures = [:]
            schemasStale = true
            return
        }
        if change.schemaList { schemasStale = true }
        var dropSchemas: Set<String> = []
        var dropStructures: Set<String> = []
        var everything = false
        for target in change.targets {
            switch target {
            case .table(let schema, let name):
                let places = schema.map { matching($0) } ?? holding(name)
                if places.isEmpty { everything = true }
                for place in places {
                    dropSchemas.insert(place)
                    dropStructures.formUnion(
                        structures.keys.filter { $0.caseInsensitiveCompare(Self.structureKey(name, in: place)) == .orderedSame })
                }
            case .schema(let schema):
                guard let named = schema ?? self.schema else {
                    everything = true
                    continue
                }
                for place in matching(named) {
                    dropSchemas.insert(place)
                    dropStructures.formUnion(structures.keys.filter { $0.lowercased().hasPrefix(place.lowercased() + ".") })
                }
            }
        }
        if everything { return dropCatalog(.all) }
        for place in dropSchemas {
            tables[place] = nil
            columns[place] = nil
        }
        for key in dropStructures { structures[key] = nil }
    }

    /// The schemas, as they are listed or read, named `name` — case aside,
    /// as the engines fold unquoted names; the name itself when none is.
    private func matching(_ name: String) -> Set<String> {
        let known = Set(schemas).union(tables.keys).union(columns.keys)
        let found = known.filter { $0.caseInsensitiveCompare(name) == .orderedSame }
        return found.isEmpty ? [name] : found
    }

    /// Where an unqualified table is: the session's own schema, and any
    /// schema whose tables read hold one of that name. None when neither
    /// is known — then everything goes.
    private func holding(_ table: String) -> Set<String> {
        var places = Set(
            tables.filter { $0.value.contains { $0.name.caseInsensitiveCompare(table) == .orderedSame } }.map(\.key))
        places.formUnion(
            columns.filter { $0.value.contains { $0.table.caseInsensitiveCompare(table) == .orderedSame } }.map(\.key))
        if let schema { places.formUnion(matching(schema)) }
        return places
    }

    /// The schema list, read now.
    func readSchemas() async {
        guard let driver else { return }
        catalogReads += 1
        if let read = try? await driver.schemas() {
            schemas = read
            schemasStale = false
        }
    }

    /// What the panel shows and is no longer read, read again: the schema
    /// list under an open connection, an open schema's tables and columns,
    /// an open table's structure. Nothing that isn't on screen — that is
    /// read when it opens, or when a window shows the panel again.
    package func rereadShown() async {
        guard state == .open, driver != nil, !connection.kind.isRedis, !connection.kind.isObservability else { return }
        if schemasStale, shownInPanel(nil, nil) { await readSchemas() }
        guard shownInPanel(nil, nil) else { return }
        for schema in schemas where shownInPanel(schema, nil) {
            if tables[schema] == nil { await loadTables(schema) }
            if columns[schema] == nil { await loadColumns(schema) }
            guard TableStructure.kinds.contains(connection.kind) else { continue }
            for table in tables[schema] ?? [] where shownInPanel(schema, table.name) {
                if structures[Self.structureKey(table.name, in: schema)] == nil {
                    await loadStructure(table.name, in: schema, isView: table.isView)
                }
            }
        }
    }
}
