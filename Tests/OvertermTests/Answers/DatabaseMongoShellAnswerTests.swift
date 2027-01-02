import XCTest

@testable import OvertermCore
@testable import OvertermDatabase

/// A MongoDB console's text, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): values in the shell's notation, statements, the
/// commands they make, answers as rows, and completion. An `_id` made for an
/// insert is said as `<made>`: it is new each time.
final class DatabaseMongoShellAnswerTests: XCTestCase {
    private func orNull(_ text: String?) -> Any { text.map { $0 as Any } ?? NSNull() }

    private func action(_ action: MongoCommand.Action) -> String {
        switch action {
        case .command: "command"
        case .cursor: "cursor"
        case .findOne: "findOne"
        case .count: "count"
        case .distinct: "distinct"
        case .write: "write"
        case .findAndModify: "findAndModify"
        case .showDatabases: "showDatabases"
        case .showCollections: "showCollections"
        case .collectionNames: "collectionNames"
        case .use(let db): "use " + db
        }
    }

    /// The body as the shell writes it, a made `_id` said as `<made>`.
    private func body(_ command: MongoCommand, _ statement: String) -> String {
        var body = command.body
        if command.name == "insert", let documents = body["documents"]?.array {
            body["documents"] = .array(
                documents.map { value in
                    guard var document = value.document, case .objectId(let id)? = document["_id"], !statement.contains(id.hex) else { return value }
                    document["_id"] = .string("<made>")
                    return .document(document)
                })
        }
        return BSONValue.document(body).shell
    }

    func testValues() {
        let values = [
            #"{ a: 1, 'b': "two", "c.d": [true, false, null], $set: { x: -2.5 } }"#, "[1, 2_000, 0x1F, -0x10, 3e2, .5, +7, 2147483648, -2147483649]",
            "{ s: 'it\\'s', t: \"tab\\tnew\\nline\", u: \"\\u00e9\\u{1F600}\\ud83d\\ude00\", x: \"\\x41\", z: \"\\0\", c: \"a\\\nb\" }", "`multi\nline`", "`${x}`", #"{ r: /a\/b[/]c/gi, r2: /x/ }"#,
            "{ id: ObjectId('507f1f77bcf86cd799439011'), d: ISODate('2026-01-02T03:04:05.678Z') }",
            "{ d1: new Date('2026-01-02'), d2: ISODate('2026-01-02 03:04:05'), d3: Date(1700000000000), d4: ISODate('2026-01-02T03:04:05+03:00') }",
            "{ l: NumberLong('9007199254740993'), l2: NumberLong(5), i: NumberInt(7), dd: Double(2), dec: NumberDecimal('1.50'), dec2: Decimal128(\"-0.001\") }",
            "{ u: UUID('123e4567-e89b-12d3-a456-426614174000'), u2: UUID('123e4567e89b12d3a456426614174000'), b: BinData(0, 'AQID') }",
            "{ t: Timestamp({ t: 5, i: 6 }), t2: Timestamp(7, 8), t3: Timestamp(), min: MinKey(), max: MaxKey, re: RegExp('a+', 'i'), code: Code('x()') }",
            "{ inf: Infinity, ninf: -Infinity, pinf: +Infinity, nan: NaN, undef: undefined }", #"{ "$oid": "507f1f77bcf86cd799439011" }"#,
            #"[{ "$date": "2026-01-02T03:04:05Z" }, { "$date": { "$numberLong": "1700000000000" } }, { "$date": 1700000000000 }, { "$date": "bad" }]"#,
            #"[{ "$numberLong": "12" }, { "$numberInt": "7" }, { "$numberDouble": "Infinity" }, { "$numberDouble": "-Infinity" }, { "$numberDouble": "NaN" }, { "$numberDouble": "1.5" }, { "$numberDecimal": "2.50" }]"#,
            #"[{ "$binary": { "base64": "AQID", "subType": "04" } }, { "$binary": "AQID", "$type": "80" }, { "$uuid": "123e4567-e89b-12d3-a456-426614174000" }]"#,
            #"[{ "$regularExpression": { "pattern": "^a", "options": "i" } }, { "$timestamp": { "t": 1, "i": 2 } }, { "$minKey": 1 }, { "$maxKey": 1 }, { "$undefined": true }, { "$symbol": "s" }, { "$code": "c" }, { "$other": 1 }, { "$oid": "bad" }]"#,
            "{ a: 1, // comment\n b: /* block */ 2 }", "{ 1: 'one', 2.5: 'x' }", "{ a: 1,", "{ a 1 }", "[1 2]", "'unterminated", "'line\nbreak'", "/open", "/a\nb/",
            "foo", "foo()", "new", "ObjectId('xyz')", "ISODate('nope')", "ISODate({})", "NumberLong('x')", "NumberInt(4294967296)", "Double()", "NumberDecimal(1)",
            "UUID('nope')", "BinData(0)", "RegExp()", "Code(1)", "-x", "0xZZ", "1e", "\"\\u12\"", "\"\\u{110000}\"", "\"\\xZ\"", "{ a: ١٢ }", "{ ٣: 1 }", "ObjectId(5)",
            "Date(1.5e12)", "NumberLong(1e20)", "{ k: 'v' } trailing",
        ]
        SharedAnswers.check(
            "database", "mongo-shell-values",
            values.map { text in
                var parser = MongoShellParser(text)
                do {
                    let value = try parser.value()
                    return SharedAnswers.Case(["text": text], ["shell": value.shell, "type": value.typeName, "end": parser.atEnd])
                } catch {
                    return SharedAnswers.Case(["text": text], ["error": error.localizedDescription])
                }
            })
        let dates = [
            "2026-01-02", "2026-01-02T03:04:05", "2026-01-02T03:04:05.5", "2026-01-02 03:04:05Z", "2026-01-02T03:04:05-05:00", "  2026-02-30  ", "2026-13-01",
            "20260102", "2026-01-02T25:00:00Z", "2026-01-02T03:04:05.123456789+0100", "",
        ]
        SharedAnswers.check(
            "database", "mongo-shell-dates", dates.map { SharedAnswers.Case(["text": $0], MongoShellParser.date($0).map { String($0) as Any } ?? NSNull()) })
    }

    func testStatements() {
        let statements = [
            "show dbs", "show databases", "show collections", "show tables", "show users", "show roles", "show logs", "show", "use shop", "use a b",
            "db.orders.find()", "db.orders.find({ status: 'open' }, { name: 1 }, { maxTimeMS: 5 }).sort({ a: -1 }).limit(-10).skip(5).hint('i').comment('c').allowDiskUse().pretty()",
            "db.orders.find({}).limit(0).batchSize(3).maxTimeMS(9)", "db.orders.find({}, null, { limit: 7 })", "db.orders.find().count()", "db.orders.find({ a: 1 }).skip(2).limit(3).size()",
            "db.orders.findOne({ _id: 1 })", "db.orders.findOne().count()", "db.orders.find().foo()", "db.orders.find().sort()", "db.orders.find().skip(-1)",
            "db.orders.find().limit('x')", "db.orders.find(5)", "db.orders.aggregate([{ $match: { a: 1 } }, { $out: 'copy' }], { allowDiskUse: true, cursor: { batchSize: 1 } })",
            "db.orders.aggregate({ $match: {} }, { $limit: 1 })", "db.orders.aggregate({ $match: {} }, { allowDiskUse: true })", "db.orders.aggregate([{ a: 1 }])",
            "db.orders.aggregate([{ $merge: { into: 'x' } }])", "db.orders.aggregate([{ $out: { db: 'd', coll: 'c' } }])", "db.orders.aggregate([]).toArray()",
            "db.orders.aggregate([]).sort({})", "db.orders.countDocuments({ a: 1 }, { skip: 1, limit: 2 })", "db.orders.countDocuments()", "db.orders.estimatedDocumentCount()",
            "db.orders.count({ a: 1 })", "db.orders.distinct('status', { a: 1 })", "db.orders.distinct()", "db.orders.insertOne({ _id: 1, name: 'Ada' })",
            "db.orders.insertOne({ name: 'Ada' })", "db.orders.insertMany([{ _id: ObjectId('507f1f77bcf86cd799439011') }, { b: 2 }], { ordered: false })",
            "db.orders.insertMany([])", "db.orders.insertMany([1])", "db.orders.insert([{ _id: 2 }])", "db.orders.insert({ _id: 3 })", "db.orders.insertOne()",
            "db.orders.updateOne({ _id: 1 }, { $set: { a: 1 } }, { upsert: true, other: 1 })", "db.orders.updateMany({}, { $inc: { n: 1 } })",
            "db.orders.updateMany({}, [{ $set: { a: 1 } }])", "db.orders.updateOne({}, { a: 1 })", "db.orders.updateOne({}, 5)", "db.orders.updateOne({})",
            "db.orders.replaceOne({ _id: 1 }, { a: 1 })", "db.orders.replaceOne({ _id: 1 }, { $set: { a: 1 } })", "db.orders.deleteOne({ _id: 1 }, { hint: 'h', x: 1 })",
            "db.orders.deleteMany({})", "db.orders.deleteMany({ a: 1 })", "db.orders.remove({})", "db.orders.deleteMany()",
            "db.orders.findOneAndUpdate({ _id: 1 }, { $set: { a: 1 } }, { returnDocument: 'after', projection: { a: 1 }, sort: { b: 1 }, other: 2 })",
            "db.orders.findOneAndReplace({}, { a: 1 }, { returnNewDocument: true })", "db.orders.findOneAndDelete({ a: 1 }, { sort: { a: 1 } })", "db.orders.findOneAndUpdate({})",
            "db.orders.drop()", "db.orders.createIndex({ email: 1, age: -1, loc: '2dsphere', t: 'text', x: true }, { unique: true })", "db.orders.createIndex()",
            "db.orders.dropIndex('email_1')", "db.orders.dropIndex({ a: 1 })", "db.orders.dropIndex(1)", "db.orders.getIndexes()", "db.orders.stats()", "db.orders.mapReduce()",
            "db.runCommand({ ping: 1 })", "db.runCommand('ping')", "db.runCommand({ find: 'x' })", "db.runCommand({ aggregate: 'x', pipeline: [], cursor: {} })", "db.runCommand({})",
            "db.runCommand()", "db.adminCommand({ shutdown: 1 })", "db.adminCommand({ listDatabases: 1 })", "db.getCollectionNames()", "db.getCollectionInfos({ name: 'x' })",
            "db.createCollection('logs', { capped: true, size: 1024 })", "db.createCollection()", "db.dropDatabase()", "db.stats()", "db.serverStatus()", "db.hello()",
            "db.isMaster()", "db.version()", "db.buildInfo()", "db.getUsers()", "db.eval('x')", "db.stats().foo()", "db.getSiblingDB('other').orders.find()",
            "db.getSiblingDB('other').dropDatabase()", "db.getDB(1).x.find()", "db.getCollection('my coll').find()", "db.getCollection().find()", "db['odd name'].find()",
            "db.a.b.c.find()", "db.orders.find()['x']", "db.orders.find().x", "db.orders", "db", "orders.find()", "db.orders.find(); db.x.find()", "db.orders.find();;",
            "db.runCommand({ dropUser: 'u' })", "db.runCommand({ renameCollection: 'a.b', to: 'a.c' })", "db.runCommand({ dropIndexes: 'x', index: '*' })",
            "db.runCommand({ explain: { aggregate: 'x', pipeline: [{ $out: 'y' }] } })", "db.runCommand({ update: 'x', updates: [{ q: {}, u: {}, multi: true }] })",
            "db.runCommand({ delete: 'x', deletes: [{ q: { a: 1 }, limit: 1 }] })", "db.runCommand({ drop: 'x' })", "db.orders.find({ a: foo })",
        ]
        SharedAnswers.check(
            "database", "mongo-shell-statements",
            statements.map { statement in
                var answer: [String: Any] = [
                    "verb": MongoText.verb(of: statement), "reads": MongoText.onlyReads(statement), "danger": orNull(MongoText.danger(of: statement)),
                    "subject": orNull(MongoText.subject(of: statement)),
                ]
                do {
                    let command = try MongoText.command(statement)
                    answer["command"] = [
                        "database": orNull(command.database), "collection": orNull(command.collection), "method": command.method, "body": body(command, statement),
                        "action": action(command.action), "limit": command.limit.map { $0 as Any } ?? NSNull(), "name": command.name,
                    ]
                } catch {
                    answer["error"] = error.localizedDescription
                }
                return SharedAnswers.Case(["statement": statement], answer)
            })
        let consoles = [
            "db.a.find()\ndb.b.find()", "db.a.find({\n  x: 1\n})\n  .sort({ y: 1 })\n\ndb.c.drop()", "// note\ndb.a.find(); db.b.find() /* c */\n",
            "db.a.find({ s: 'a;b', r: /x;\\/y/, t: `\nq` })", "  ;  ", "", "db.a.find({ s: \"open\nnext", "db.a.find(x / 2)\ndb.b", "/* open", "db.a.find({ r: /[/]x/ })",
            "db.a.find(\"\\\"\")\nshow dbs",
        ]
        SharedAnswers.check(
            "database", "mongo-shell-ranges",
            consoles.map { SharedAnswers.Case(["text": $0], MongoText.statements(in: $0).map { [$0.location, $0.length] }) })
        let finds: [(String, String)] = [("orders", "shop"), ("my coll", "shop"), ("a.b", "d\"b"), ("$x", "y"), ("1a", "z")]
        SharedAnswers.check(
            "database", "mongo-shell-finds",
            finds.map { SharedAnswers.Case(["collection": $0.0, "database": $0.1], MongoText.find($0.0, in: $0.1, limit: 50)) })
    }

    func testResults() throws {
        let id = BSONValue.objectId(ObjectID(hex: "507f1f77bcf86cd799439011")!)
        let documents: [BSONDocument] = [
            ["name": .string("Ada"), "_id": id, "n": .null], ["_id": .int32(2), "n": .int32(3), "tags": .array([.string("a")])],
            ["_id": .int32(3), "n": .string("x"), "when": .date(1_700_000_000_000), "sub": .document(["k": .bool(true)])], ["_id": .int32(4), "n": .int64(1)],
        ]
        SharedAnswers.check(
            "database", "mongo-shell-rows",
            [1, 2, 3, 10].map { limit in
                let r = MongoResult.rows(documents, limit: limit)
                return SharedAnswers.Case(["limit": limit], ["columns": r.columns, "types": r.types, "rows": r.rows.map { $0.map(orNull) }, "truncated": r.truncated])
            })
        let fields = MongoResult.fields(["ok": .double(1), "version": .string("8.0"), "none": .null])
        let values = MongoResult.values([.string("a"), .int32(1), .null], limit: 2)
        SharedAnswers.check(
            "database", "mongo-shell-tables",
            [
                SharedAnswers.Case(["which": "fields"], ["columns": fields.columns, "types": fields.types, "rows": fields.rows.map { $0.map(orNull) }]),
                SharedAnswers.Case(
                    ["which": "values"], ["columns": values.columns, "types": values.types, "rows": values.rows.map { $0.map(orNull) }, "truncated": values.truncated]),
                SharedAnswers.Case(["which": "empty"], ["types": MongoResult.values([], limit: 5).types]),
            ])
        let writes: [(String, BSONDocument)] = [
            ("db.c.insertMany([{ _id: 1 }, { _id: 'b' }])", ["n": .int32(1)]),
            ("db.c.updateMany({}, { $set: { a: 1 } })", ["n": .int32(3), "nModified": .int32(2)]),
            ("db.c.updateOne({}, { $set: { a: 1 } }, { upsert: true })", ["n": .int32(1), "nModified": .int32(0), "upserted": .array([.document(["index": .int32(0), "_id": id])])]),
            ("db.c.deleteMany({ a: 1 })", ["n": .int64(4)]),
            ("db.c.deleteOne({})", ["n": .int32(0), "writeErrors": .array([.document(["errmsg": .string("boom")]), .document([:])])]),
            ("db.c.insertOne({ _id: 9 })", ["writeErrors": .array([.document([:])])]), ("db.c.drop()", [:]),
        ]
        SharedAnswers.check(
            "database", "mongo-shell-writes",
            try writes.map { statement, reply in
                let r = MongoResult.write(reply, command: try MongoText.command(statement))
                return SharedAnswers.Case(
                    ["statement": statement, "reply": BSONValue.document(reply).shell],
                    [
                        "columns": r.columns, "types": r.types, "rows": r.rows.map { $0.map(orNull) }, "message": orNull(r.message),
                        "affected": r.affected.map { $0 as Any } ?? NSNull(),
                    ])
            })
    }

    func testCompletion() {
        let cases: [(String, [String])] = [
            ("db.orders.fi", []), ("db.orders.", []), ("db.orders.findOne", []), ("db.or", ["orders", "orgs", "my coll", "orders"]), ("db.", ["b", "a b", "a"]),
            ("x = 1\ndb.ru", []), ("d", []), ("show", []), ("use ", []), ("db.x.find().so", []), ("db.zz", ["a"]), ("", []), ("sh ow", []), ("db.orders.find\r", []),
        ]
        SharedAnswers.check(
            "database", "mongo-shell-completion",
            cases.map { before, collections in
                let answer = MongoCompletion.complete(before, collections: collections)
                return SharedAnswers.Case(
                    ["before": before, "collections": collections],
                    answer.map {
                        ["typed": $0.typed, "candidates": $0.candidates.map { [$0.label, $0.insert, $0.kind == .table ? "table" : "keyword", $0.detail] }] as Any
                    } ?? NSNull())
            })
    }
}
