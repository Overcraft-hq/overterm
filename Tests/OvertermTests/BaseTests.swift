import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermNotes

/// Obsidian Bases (`.base`, help.obsidian.md/bases): the file read, its
/// filters and formulas run over the vault, its views sorted, grouped and
/// limited — what isn't supported said, never guessed — and its embeds.
final class BaseTests: XCTestCase {
    private static let fixtures = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("Fixtures/bases")

    private func fixture(_ name: String) throws -> String {
        try String(contentsOf: Self.fixtures.appendingPathComponent(name), encoding: .utf8)
    }

    /// 2025-06-01 12:00 UTC.
    private let now = Date(timeIntervalSince1970: 1_748_779_200)

    private let texts: [String: String] = [
        "Books/Dune.md": """
        ---
        author: "[[Herbert]]"
        rating: 5
        pages: 600
        read: 600
        status: read
        cover: "[[dune.png]]"
        tags: [book, genre/scifi]
        finished: 2025-03-01
        title: Dune
        ---
        # Dune

        See [[Herbert]] and ![[dune.png]].
        """,
        "Books/Emma.md": "---\nauthor: Austen\nrating: 4\npages: 400\nread: 100\nstatus: reading\ncover: \"#ff8800\"\ntags: [book]\n---\n# Emma\n",
        "Books/Ulysses.md": "---\nauthor: Joyce\npages: 700\nread: 0\nstatus: unread\ncover: https://example.test/u.png\ntags: [book]\n---\n# Ulysses\n",
        "Herbert.md": "# Herbert\n\n#person\n",
        "Secret/Plan.md": "---\nauthor: Me\npassword: hunter2\n---\nIn [[Herbert]].\n",
    ]

    private func makeIndex() -> NotesIndex {
        var index = NotesIndex()
        for (path, text) in texts { index.set(path, text: text, modified: now.addingTimeInterval(-86_400)) }
        var facts: [String: NotesIndex.FileFacts] = [:]
        for path in texts.keys { facts[path] = .init(modified: now.addingTimeInterval(-86_400), created: now.addingTimeInterval(-30 * 86_400), size: 120) }
        facts["Books/Dune.md"]?.modified = now.addingTimeInterval(-3 * 86_400)
        facts["Books/Ulysses.md"]?.modified = now.addingTimeInterval(-30 * 86_400)
        facts["assets/dune.png"] = .init(modified: now, size: 2048)
        facts["Books/scan.pdf"] = .init(modified: now, size: 4096)
        return NotesIndex(notes: index.notes, files: index.resolver.files + ["assets/dune.png", "Books/scan.pdf", "Reading.base"], facts: facts)
    }

    private func value(_ source: String, row: String = "Books/Dune.md", this: String? = "Reading.base", formulas: [String: String] = [:]) throws
        -> BaseValue
    {
        let evaluator = BaseEvaluator(index: makeIndex(), this: this, now: now, formulas: formulas)
        return try evaluator.evaluate(try BaseExpr.parse(source), .init(path: row))
    }

    private func truthy(_ source: String, row: String = "Books/Dune.md") throws -> Bool { try value(source, row: row).isTruthy }

    // MARK: Reading the file

    func testTheDocsExampleIsRead() throws {
        let base = try BaseFile.parse(try fixture("docs-example.base"))
        guard case .or(let any)? = base.filters else { return XCTFail("\(String(describing: base.filters))") }
        XCTAssertEqual(any.count, 3)
        if case .expression(let source, _) = any[0] { XCTAssertEqual(source, "file.hasTag(\"tag\")") } else { XCTFail("\(any[0])") }
        guard case .and(let both) = any[1], case .not(let none) = any[2] else { return XCTFail("\(any)") }
        XCTAssertEqual(both.count, 2)
        XCTAssertEqual(none.count, 2)
        XCTAssertEqual(base.formulas["ppu"], "(price / age).toFixed(2)")
        XCTAssertEqual(base.displayNames["note.status"], "Status", "`status` and `note.status` are one property")
        XCTAssertEqual(base.displayNames["formula.formatted_price"], "Price")
        XCTAssertEqual(base.displayNames["file.ext"], "Extension")
        XCTAssertEqual(base.customSummaries["customAverage"], "values.mean().round(3)")
        let view = try XCTUnwrap(base.views.first)
        XCTAssertEqual(view.type, "table")
        XCTAssertEqual(view.name, "My table")
        XCTAssertEqual(view.limit, 10)
        XCTAssertEqual(view.groupBy, BaseFile.Sort(property: "note.age", direction: .descending))
        XCTAssertEqual(view.order, ["file.name", "file.ext", "note.age", "formula.ppu", "formula.formatted_price"])
        XCTAssertEqual(view.summaries["formula.ppu"], "Average")
        guard case .and(let viewFilters)? = view.filters else { return XCTFail("\(String(describing: view.filters))") }
        XCTAssertEqual(viewFilters.count, 2)
        XCTAssertEqual(BaseQuery.title(of: "status", in: base), "Status")
        XCTAssertEqual(BaseQuery.title(of: "file.ext", in: base), "Extension")
        XCTAssertEqual(BaseQuery.title(of: "note.age", in: base), "age")
    }

    func testEveryViewAndItsOptionsAreRead() throws {
        let base = try BaseFile.parse(try fixture("reading.base"))
        XCTAssertEqual(base.views.map(\.name), ["Reading", "Shelf", "Unread", "Board"])
        XCTAssertEqual(base.views.map(\.type), ["table", "cards", "list", "kanban"])
        XCTAssertEqual(base.views[0].sort, [BaseFile.Sort(property: "rating", direction: .descending)])
        XCTAssertEqual(base.views[1].image, "note.cover")
        XCTAssertEqual(base.views[1].imageFit, "contain")
        XCTAssertEqual(base.views[1].imageAspectRatio, 1.5)
        XCTAssertEqual(base.views[1].cardSize, 180)
        XCTAssertEqual(base.view(named: "shelf")?.name, "Shelf", "a view by name, any case")
        XCTAssertEqual(base.view(named: nil)?.name, "Reading", "else the first")
    }

    func testAnEmptyFileIsOneTableAndWhatIsntYAMLIsSaid() throws {
        XCTAssertEqual(try BaseFile.parse("").views.map(\.type), ["table"])
        XCTAssertEqual(try BaseFile.parse("# only a comment\n").views.count, 1)
        XCTAssertThrowsError(try BaseFile.parse("- a list\n- not a base\n"))
        XCTAssertThrowsError(try BaseFile.parse("views: [\n"))
        // A filter that can't be read is kept as its problem, not dropped.
        let base = try BaseFile.parse("filters: 'status =='\n")
        guard case .invalid(let source, _)? = base.filters else { return XCTFail("\(String(describing: base.filters))") }
        XCTAssertEqual(source, "status ==")
    }

    // MARK: The language

    func testExpressionsParseWithJavaScriptsPrecedence() throws {
        XCTAssertEqual(
            try BaseExpr.parse("1 + 2 * 3 == 7 && !false"),
            .binary(
                "&&",
                .binary("==", .binary("+", .literal(.number(1)), .binary("*", .literal(.number(2)), .literal(.number(3)))), .literal(.number(7))),
                .unary("!", .literal(.bool(false)))))
        XCTAssertEqual(try BaseExpr.parse("file.hasTag('a')"), .call(.member(.name("file"), "hasTag"), [.literal(.string("a"))]))
        XCTAssertEqual(try BaseExpr.parse("/a\\/b/i"), .regex(pattern: "a\\/b", flags: "i"))
        XCTAssertEqual(try BaseExpr.parse("4 / 2"), .binary("/", .literal(.number(4)), .literal(.number(2))), "a slash after a value divides")
        XCTAssertThrowsError(try BaseExpr.parse("(1 + 2"))
        XCTAssertThrowsError(try BaseExpr.parse("\"open"))
        XCTAssertThrowsError(try BaseExpr.parse("a @ b"))
        XCTAssertThrowsError(try BaseExpr.parse(String(repeating: "(", count: 500) + "1" + String(repeating: ")", count: 500)), "too deep is refused, not a crash")
    }

    func testComparisonsAndArithmetic() throws {
        XCTAssertTrue(try truthy("rating == 5"))
        XCTAssertTrue(try truthy("rating != 4"))
        XCTAssertTrue(try truthy("rating > 4 && rating >= 5 && rating < 6 && rating <= 5"))
        XCTAssertTrue(try truthy("status == \"read\" || false"))
        XCTAssertFalse(try truthy("!(status == \"read\")"))
        XCTAssertEqual(try value("pages - read"), .number(0))
        XCTAssertEqual(try value("pages / 4 + 1"), .number(151))
        XCTAssertEqual(try value("pages % 7"), .number(5))
        XCTAssertEqual(try value("pages * 2"), .number(1200))
        XCTAssertEqual(try value("pages / 0"), .null, "nothing rather than infinity")
        XCTAssertEqual(try value("\"by \" + file.basename"), .string("by Dune"))
        XCTAssertEqual(try value("note[\"rating\"]"), .number(5))
        XCTAssertEqual(try value("note.rating"), .number(5))
        XCTAssertEqual(try value("missing"), .null)
        XCTAssertFalse(try truthy("missing > 3"), "nothing isn't greater than anything")
        XCTAssertTrue(try truthy("missing == null"))
        XCTAssertThrowsError(try value("status - 1")) { error in
            guard case .invalid = error as? BaseFailure else { return XCTFail("\(error)") }
        }
    }

    func testFilePropertiesAndFunctions() throws {
        XCTAssertEqual(try value("file.name"), .string("Dune.md"))
        XCTAssertEqual(try value("file.basename"), .string("Dune"))
        XCTAssertEqual(try value("file.path"), .string("Books/Dune.md"))
        XCTAssertEqual(try value("file.folder"), .string("Books"))
        XCTAssertEqual(try value("file.folder", row: "Herbert.md"), .string("/"))
        XCTAssertEqual(try value("file.ext"), .string("md"))
        XCTAssertEqual(try value("file.size"), .number(120))
        XCTAssertEqual(try value("file.tags"), .list([.string("#book"), .string("#genre/scifi")]))
        XCTAssertTrue(try truthy("file.hasTag(\"book\")"))
        XCTAssertTrue(try truthy("file.hasTag(\"genre\")"), "a nested tag counts for its parent")
        XCTAssertTrue(try truthy("file.hasTag(\"x\", \"#genre/scifi\")"), "any of them")
        XCTAssertFalse(try truthy("file.hasTag(\"genre/sci\")"))
        XCTAssertTrue(try truthy("file.hasTag(\"person\")", row: "Herbert.md"), "an inline tag too")
        XCTAssertTrue(try truthy("file.inFolder(\"Books\")"))
        XCTAssertTrue(try truthy("file.inFolder(\"books/\")"))
        XCTAssertFalse(try truthy("file.inFolder(\"Boo\")"))
        XCTAssertTrue(try truthy("file.hasLink(\"Herbert\")"))
        XCTAssertTrue(try truthy("file.hasLink(file(\"Herbert\"))"))
        XCTAssertTrue(try truthy("file.hasLink(\"dune.png\")"), "an embed is a link")
        XCTAssertFalse(try truthy("file.hasLink(\"Emma\")"))
        XCTAssertTrue(try truthy("file.hasProperty(\"rating\")"))
        XCTAssertFalse(try truthy("file.hasProperty(\"rating\")", row: "Books/Ulysses.md"))
        XCTAssertEqual(try value("file.backlinks", row: "Herbert.md").display, "Dune, Plan")
        XCTAssertTrue(try truthy("author == link(\"Herbert\")"), "a link is equal to a link to the same file")
        XCTAssertTrue(try truthy("author.asFile() == file(\"Herbert.md\")"))
        XCTAssertTrue(try truthy("author == \"Herbert\""))
        XCTAssertEqual(try value("this.file.name"), .string("Reading.base"), "`this` is the base opened")
        XCTAssertEqual(try value("file.ext", row: "Books/scan.pdf"), .string("pdf"), "every file is a row, not only notes")
    }

    func testDatesAndDurations() throws {
        let utc = TimeZone(identifier: "UTC")!
        XCTAssertEqual(BaseValue.duration("1 day"), .duration(months: 0, seconds: 86_400))
        XCTAssertEqual(BaseValue.duration("1M 4h"), .duration(months: 1, seconds: 14_400), "M is a month, h an hour")
        XCTAssertEqual(BaseValue.duration("3m"), .duration(months: 0, seconds: 180), "m is a minute")
        XCTAssertNil(BaseValue.duration("soon"))
        XCTAssertNil(BaseValue.duration("99999999999y"), "bounded, never a trap")
        XCTAssertTrue(try truthy("file.mtime > now() - \"1 week\""))
        XCTAssertFalse(try truthy("file.mtime > now() - \"1 week\"", row: "Books/Ulysses.md"))
        XCTAssertTrue(try truthy("finished < date(\"2025-04-01\")"), "a property's date text is a date")
        XCTAssertTrue(try truthy("finished == \"2025-03-01\""))
        XCTAssertEqual(try value("finished.year"), .number(2025))
        XCTAssertEqual(try value("finished.month"), .number(3))
        XCTAssertEqual(try value("finished.format(\"YYYY/MM/DD\")"), .string("2025/03/01"))
        // The docs' own: 2024-12-01 + 1M + 4h + 3m is 2025-01-01 04:03:00.
        let moved = try value("date(\"2024-12-01\") + \"1M\" + \"4h\" + \"3m\"")
        guard case .date(let date, let time) = moved else { return XCTFail("\(moved)") }
        XCTAssertTrue(time)
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .current
        let parts = calendar.dateComponents([.year, .month, .day, .hour, .minute], from: date)
        XCTAssertEqual([parts.year, parts.month, parts.day, parts.hour, parts.minute], [2025, 1, 1, 4, 3])
        _ = utc
        XCTAssertEqual(try value("date(\"2025-03-02\") - date(\"2025-03-01\")"), .duration(months: 0, seconds: 86_400))
        XCTAssertEqual(try value("duration(\"1d\") * 2"), .duration(months: 0, seconds: 172_800))
        XCTAssertTrue(try truthy("today() > finished"))
        XCTAssertThrowsError(try value("date(\"tomorrow\")"))
    }

    func testStringsListsAndOtherFunctions() throws {
        XCTAssertTrue(try truthy("status.contains(\"ea\")"))
        XCTAssertTrue(try truthy("status.startsWith(\"re\") && status.endsWith(\"ad\")"))
        XCTAssertTrue(try truthy("status.containsAny(\"x\", \"ad\") && !status.containsAll(\"x\", \"ad\")"))
        XCTAssertEqual(try value("\" Mixed Case \".trim().lower()"), .string("mixed case"))
        XCTAssertEqual(try value("\"a-b-c\".split(\"-\")"), .list([.string("a"), .string("b"), .string("c")]))
        XCTAssertEqual(try value("\"a-b-c\".replace(\"-\", \"+\")"), .string("a+b+c"))
        XCTAssertEqual(try value("\"a1b22\".replace(/\\d+/g, \"#\")"), .string("a#b#"))
        XCTAssertEqual(try value("\"abcdef\".slice(1, -1)"), .string("bcde"))
        XCTAssertEqual(try value("\"the book\".title()"), .string("The Book"))
        XCTAssertEqual(try value("status.length"), .number(4))
        XCTAssertTrue(try truthy("/^du/i.matches(file.name)"))
        XCTAssertEqual(try value("[1,2,3].reduce(acc + value, 0)"), .number(6), "the docs' example")
        XCTAssertEqual(try value("[1,2,3].map(value * 10)"), .list([.number(10), .number(20), .number(30)]))
        XCTAssertEqual(try value("[3,1,2].filter(value > 1).sort()"), .list([.number(2), .number(3)]))
        XCTAssertEqual(try value("[1,1,2].unique().length"), .number(2))
        XCTAssertEqual(try value("[[1],[2,3]].flat()"), .list([.number(1), .number(2), .number(3)]))
        XCTAssertEqual(try value("tags.join(\" \")"), .string("book genre/scifi"))
        XCTAssertTrue(try truthy("tags.contains(\"book\")"))
        XCTAssertFalse(try truthy("tags.contains(\"book\")", row: "Herbert.md"), "a list that isn't there contains nothing")
        XCTAssertEqual(try value("if(rating > 4, \"great\", \"fine\")"), .string("great"))
        XCTAssertEqual(try value("if(missing, \"set\")"), .null)
        XCTAssertEqual(try value("number(\"12.5\") + 1"), .number(13.5))
        XCTAssertEqual(try value("max(1, 9, 3)"), .number(9))
        XCTAssertEqual(try value("(2.3456).round(2)"), .number(2.35))
        XCTAssertEqual(try value("(2.5).toFixed(2)"), .string("2.50"))
        XCTAssertEqual(try value("rating.isType(\"number\")"), .bool(true))
        XCTAssertEqual(try value("file.properties.keys().length"), .number(9))
        XCTAssertEqual(try value("formula.x + 1", formulas: ["x": "rating * 2"]), .number(11))
        XCTAssertThrowsError(try value("formula.a", formulas: ["a": "formula.b", "b": "formula.a"]), "a circle is an error, not a hang")
    }

    func testUnsupportedFunctionsAreSaidNeverGuessed() throws {
        XCTAssertThrowsError(try value("title.upper()")) { error in
            XCTAssertEqual(error as? BaseFailure, .unsupported("upper()"))
        }
        XCTAssertThrowsError(try value("html(\"<b>x</b>\")")) { error in
            XCTAssertEqual(error as? BaseFailure, .unsupported("html()"))
        }
        XCTAssertThrowsError(try value("[1,2].mean()")) { error in
            XCTAssertEqual(error as? BaseFailure, .unsupported("mean()"), "the docs' summary example uses a function they don't list")
        }
        // A documented method on the wrong type is an error, not unsupported.
        XCTAssertThrowsError(try value("rating.trim()")) { error in
            guard case .invalid = error as? BaseFailure else { return XCTFail("\(error)") }
        }

        // In a view: the cell says so, and the view names it.
        var base = try BaseFile.parse(try fixture("reading.base"))
        base.views[0].order = ["file.name", "formula.shout", "formula.html"]
        let table = BaseQuery.run(base, view: base.views[0], index: makeIndex(), this: "Reading.base", now: now)
        let dune = try XCTUnwrap(table.rows.first { $0.path == "Books/Dune.md" })
        XCTAssertEqual(dune.cells[1].state, .unsupported)
        XCTAssertEqual(dune.cells[1].text, "not supported here: upper()")
        XCTAssertEqual(dune.cells[2].state, .unsupported)
        XCTAssertTrue(table.notices.contains { $0.contains("html()") && $0.contains("upper()") }, "\(table.notices)")

        // In a filter: no rows rather than wrong ones.
        let filtered = try BaseFile.parse("filters: 'title.upper() == \"DUNE\"'\n")
        let none = BaseQuery.run(filtered, view: filtered.views[0], index: makeIndex(), this: nil, now: now)
        XCTAssertTrue(none.rows.isEmpty)
        XCTAssertEqual(none.error?.contains("upper()"), true, none.error ?? "no error")

        // A summary Overterm doesn't compute.
        base.views[0].summaries = ["file.name": "customAverage"]
        let summed = BaseQuery.run(base, view: base.views[0], index: makeIndex(), this: nil, now: now)
        XCTAssertTrue(summed.notices.contains { $0.contains("customAverage") }, "\(summed.notices)")
    }

    // MARK: Views

    func testATableIsFilteredSortedAndItsColumnsFilled() throws {
        let base = try BaseFile.parse(try fixture("reading.base"))
        let table = BaseQuery.run(base, view: base.views[0], index: makeIndex(), this: "Reading.base", now: now)
        XCTAssertNil(table.error)
        XCTAssertEqual(table.columns.map(\.title), ["file.name", "Author", "rating", "pages_left"])
        XCTAssertEqual(table.rows.map(\.path), ["Books/Dune.md", "Books/Emma.md", "Books/Ulysses.md"], "rating DESC, nothing last; scan.pdf isn't md")
        let dune = table.rows[0]
        XCTAssertEqual(dune.cells[0].parts, [.init(text: "Dune.md", path: "Books/Dune.md")])
        XCTAssertEqual(dune.cells[1].parts, [.init(text: "Herbert", path: "Herbert.md")], "a link is its file, to open")
        XCTAssertEqual(table.rows[1].cells[3].text, "300")
        XCTAssertEqual(table.rows[2].cells[2].text, "", "no rating is an empty cell")
        XCTAssertEqual(table.matched, 3)
    }

    func testGroupAndLimit() throws {
        let text = """
            filters: 'file.inFolder("Books") && file.ext == "md"'
            views:
              - type: table
                name: By status
                groupBy:
                  property: status
                  direction: DESC
                sort:
                  - property: file.name
                    direction: ASC
              - type: table
                name: Two
                limit: 2
                sort:
                  - property: pages
                    direction: DESC
            """
        let base = try BaseFile.parse(text)
        let grouped = BaseQuery.run(base, view: base.views[0], index: makeIndex(), this: nil, now: now)
        XCTAssertEqual(grouped.groups.map(\.title), ["unread", "reading", "read"])
        XCTAssertEqual(grouped.groups.map { $0.rows.map(\.path) }, [["Books/Ulysses.md"], ["Books/Emma.md"], ["Books/Dune.md"]])
        let limited = BaseQuery.run(base, view: base.views[1], index: makeIndex(), this: nil, now: now)
        XCTAssertEqual(limited.rows.map(\.path), ["Books/Ulysses.md", "Books/Dune.md"], "the limit after the sort")
        XCTAssertEqual(limited.matched, 3)
        XCTAssertTrue(limited.notices.isEmpty, "a limit asked for isn't a cap to say")
        let capped = BaseQuery.run(base, view: base.views[0], index: makeIndex(), this: nil, now: now, rowCap: 1)
        XCTAssertEqual(capped.rows.count, 1)
        XCTAssertTrue(capped.notices.contains { $0.contains("first 1 of 3") }, "\(capped.notices)")
    }

    func testAViewsFiltersAddToTheBasesAndNotIsNoneOfThem() throws {
        let base = try BaseFile.parse(try fixture("reading.base"))
        let unread = BaseQuery.run(base, view: base.views[2], index: makeIndex(), this: nil, now: now)
        XCTAssertEqual(unread.drawnAs, "list")
        XCTAssertEqual(Set(unread.rows.map(\.path)), ["Books/Emma.md", "Books/Ulysses.md"])
        XCTAssertEqual(unread.columns.map(\.id), ["file.basename"])
    }

    func testCardsTakeTheirCoverFromAProperty() throws {
        let base = try BaseFile.parse(try fixture("reading.base"))
        let shelf = BaseQuery.run(base, view: base.views[1], index: makeIndex(), this: nil, now: now)
        XCTAssertEqual(shelf.drawnAs, "cards")
        XCTAssertEqual(shelf.cardSize, 180)
        XCTAssertEqual(shelf.imageFit, "contain")
        let covers = Dictionary(uniqueKeysWithValues: shelf.rows.map { ($0.path, $0.cover) })
        XCTAssertEqual(covers["Books/Dune.md"]??.image, "assets/dune.png", "a link to the vault's image")
        XCTAssertEqual(covers["Books/Emma.md"]??.color, "#ff8800")
        XCTAssertEqual(covers["Books/Ulysses.md"]??.remote, "https://example.test/u.png", "a remote one named, never loaded")
        XCTAssertNil(covers["Books/Ulysses.md"]??.image)
    }

    func testAViewNotDrawnHereIsSaidAndShownAsATable() throws {
        let base = try BaseFile.parse(try fixture("reading.base"))
        let board = BaseQuery.run(base, view: base.views[3], index: makeIndex(), this: nil, now: now)
        XCTAssertEqual(board.drawnAs, "table")
        XCTAssertTrue(board.notices.contains { $0.contains("Kanban views aren't drawn here") }, "\(board.notices)")
        XCTAssertEqual(board.groups.map(\.title), ["read", "reading", "unread"])
    }

    func testAFilterThatCantBeReadShowsNothing() throws {
        let base = try BaseFile.parse("views:\n  - type: table\n    filters:\n      and:\n        - 'status =='\n")
        let table = BaseQuery.run(base, view: base.views[0], index: makeIndex(), this: nil, now: now)
        XCTAssertTrue(table.rows.isEmpty)
        XCTAssertEqual(table.error?.contains("status =="), true, table.error ?? "no error")
    }

    func testSummaries() throws {
        let base = try BaseFile.parse(
            "filters: 'file.inFolder(\"Books\") && file.ext == \"md\"'\nviews:\n  - type: table\n    order: [file.name, rating, pages]\n    summaries:\n      rating: Average\n      note.pages: Sum\n")
        let table = BaseQuery.run(base, view: base.views[0], index: makeIndex(), this: nil, now: now)
        XCTAssertEqual(table.summaries, [nil, "4.5", "1700"])
    }

    // MARK: Embeds

    func testBlocksAndEmbedsInANoteRunInsideTheVaultOnly() throws {
        let note = """
            # Reading

            ![[Reading.base#Shelf]]

            ![[../outside.base]]

            ```base
            filters: 'file.hasTag("person")'
            ```

            ```yaml
            ```base inside another fence is code
            ```
            """
        var read: [String] = []
        let baseText = try fixture("reading.base")
        let payload = NoteRenderPayload.make(path: "Herbert.md", text: note, index: makeIndex(), now: now) { path in
            read.append(path)
            return path == "Reading.base" ? baseText : nil
        }
        XCTAssertEqual(payload.bases.keys.sorted(), ["embed:Reading.base#Shelf", "line:6"])
        let embed = try XCTUnwrap(payload.bases["embed:Reading.base#Shelf"])
        XCTAssertEqual(embed.path, "Reading.base")
        XCTAssertEqual(embed.selected, 1, "`#View` picks the view shown first")
        XCTAssertEqual(embed.tables.count, 4)
        let block = try XCTUnwrap(payload.bases["line:6"])
        XCTAssertEqual(block.tables.first?.rows.map(\.path), ["Herbert.md"])
        XCTAssertEqual(read, ["Reading.base"], "only a file of the vault is read; ../ never leaves it")
        XCTAssertEqual(BaseFile.blocks(in: note).map(\.line), [6])

        let object = payload.object(vaultBase: "overterm-note://vault/", base: "overterm-note://vault/", breaks: true, dark: true, colors: [:])
        let bases = try XCTUnwrap(object["bases"] as? [String: Any])
        let shelf = try XCTUnwrap(bases["embed:Reading.base#Shelf"] as? [String: Any])
        let views = try XCTUnwrap(shelf["views"] as? [[String: Any]])
        let cards = views[1]
        let rows = try XCTUnwrap((cards["groups"] as? [[String: Any]])?.first?["rows"] as? [[String: Any]])
        let dune = try XCTUnwrap(rows.first { $0["p"] as? String == "Books/Dune.md" })
        XCTAssertEqual((dune["cover"] as? [String: Any])?["image"] as? String, "overterm-note://vault/assets/dune.png")

        // `this` is the note it is embedded in.
        let this = NoteRenderPayload.make(path: "Herbert.md", text: "```base\nfilters: 'file.hasLink(this)'\n```\n", index: makeIndex(), now: now) { _ in nil }
        XCTAssertEqual(Set(this.bases["line:0"]?.tables.first?.rows.map(\.path) ?? []), ["Books/Dune.md", "Secret/Plan.md"])
        XCTAssertEqual(BaseRendering.make(path: "x.base", text: "views: [", index: makeIndex(), this: nil).problem != nil, true)
    }

    // MARK: Agents

    func testAnAgentReadsRowsOfOpenFoldersOnlyMasked() async throws {
        let base = try BaseFile.parse("filters: 'author'\nviews:\n  - type: table\n    name: People\n    order: [file.name, author, password]\n")
        let open: (String) -> Bool = { !$0.hasPrefix("Secret/") }
        let table = BaseQuery.run(base, view: base.views[0], index: makeIndex(), this: nil, now: now, shows: open)
        XCTAssertEqual(table.rows.map(\.path), ["Books/Dune.md", "Books/Emma.md", "Books/Ulysses.md"], "a closed folder's note is no row")
        let all = BaseQuery.run(base, view: base.views[0], index: makeIndex(), this: nil, now: now)
        let text = BaseQuery.text(all, base: "People.base")
        XCTAssertTrue(text.contains("- Books/Dune.md | file.name: Dune.md | author: Herbert"), text)
        XCTAssertFalse(text.contains("hunter2"), "a password is masked: \(text)")
        XCTAssertTrue(text.hasPrefix("# People.base — People (table)"), text)

        // `Herbert`'s backlinks don't name a note an agent can't see.
        let evaluator = BaseEvaluator(index: makeIndex(), this: nil, now: now, formulas: [:], shows: open)
        XCTAssertEqual(try evaluator.evaluate(try BaseExpr.parse("file.backlinks"), .init(path: "Herbert.md")).display, "Dune")
        XCTAssertEqual(evaluator.property("author", of: "Secret/Plan.md"), .null)
    }
}
