import XCTest

@testable import Overterm

/// docs/design-system.md: a text size, a corner, a gap and a colour come
/// from the scale. The sources had many of their own before it, so each
/// module has the count it is allowed; a module's count only goes down.
final class DesignScaleTests: XCTestCase {
    private let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()

    /// What is left to bring onto the scale, by module. Lower a number when
    /// a page is brought over; never raise one.
    private static let left: [String: DesignScale.Count] = [
        "Overterm": .init(text: 85, corners: 33, gaps: 177, colours: 2),
        "OvertermAPI": .init(text: 111, corners: 3, gaps: 65, colours: 13),
        "OvertermActivity": .init(text: 49, corners: 1, gaps: 29, colours: 0),
        "OvertermAgents": .init(text: 3, corners: 4, gaps: 13, colours: 0),
        "OvertermDatabase": .init(text: 91, corners: 17, gaps: 69, colours: 19),
        "OvertermDisk": .init(text: 24, corners: 1, gaps: 13, colours: 0),
        "OvertermDocker": .init(text: 120, corners: 4, gaps: 82, colours: 0),
        "OvertermKubernetes": .init(text: 277, corners: 12, gaps: 203, colours: 0),
        "OvertermNotes": .init(text: 20, corners: 2, gaps: 11, colours: 0),
        "OvertermOvergit": .init(text: 28, corners: 5, gaps: 30, colours: 0),
        "OvertermSettingsPage": .init(text: 4, corners: 11, gaps: 55, colours: 0),
        "OvertermShell": .init(text: 30, corners: 20, gaps: 61, colours: 0),
        "OvertermTerraform": .init(text: 148, corners: 11, gaps: 70, colours: 1),
        "OvertermUsage": .init(text: 5, corners: 0, gaps: 9, colours: 6),
    ]

    func testNoModuleGainsAValueOfItsOwn() throws {
        let sources = root.appendingPathComponent("Sources")
        let files = try XCTUnwrap(FileManager.default.enumerator(at: sources, includingPropertiesForKeys: nil))
        var counts: [String: DesignScale.Count] = [:]
        var scanned = 0
        for case let url as URL in files where url.pathExtension == "swift" {
            let path = url.path.replacingOccurrences(of: sources.path + "/", with: "")
            guard let module = path.split(separator: "/").first.map(String.init), module != "OvertermE2E" else { continue }
            scanned += 1
            let found = DesignScale.count(try String(contentsOf: url, encoding: .utf8), palette: DesignScale.palettes.contains(path))
            counts[module, default: .init()].add(found)
        }
        XCTAssertGreaterThan(scanned, 100, "the sources were found")
        for (module, count) in counts.sorted(by: { $0.key < $1.key }) {
            let allowed = Self.left[module] ?? .init()
            for (name, now, most) in [
                ("text sizes", count.text, allowed.text), ("corners", count.corners, allowed.corners),
                ("gaps", count.gaps, allowed.gaps), ("colours", count.colours, allowed.colours),
            ] {
                XCTAssertLessThanOrEqual(now, most, "\(module): \(name) off the scale — use ChromeText, ChromeRadius, ChromeSpace or a named colour (docs/design-system.md)")
            }
        }
    }

    func testThePalettesAreStillThere() {
        for path in DesignScale.palettes {
            XCTAssertTrue(FileManager.default.fileExists(atPath: root.appendingPathComponent("Sources/" + path).path), path)
        }
    }

    func testTheScannerCountsWhatIsOffTheScale() {
        let source = """
            Text("a").font(.system(size: ChromeMetrics.text(11.5))).padding(.horizontal, 7)
            Text("b").font(.system(size: 13))
            HStack(spacing: 5) { RoundedRectangle(cornerRadius: 7) }.padding(14)
            Color(red: 0.1, green: 0.2, blue: 0.3)
            """
        XCTAssertEqual(DesignScale.count(source), .init(text: 2, corners: 1, gaps: 3, colours: 1))
        XCTAssertEqual(DesignScale.count(source, palette: true).colours, 0)
    }

    func testWhatIsOnTheScalePasses() {
        let source = """
            Text("a").font(.system(size: ChromeMetrics.text(12))).font(ChromeText.body.font()).padding(.vertical, 6)
            VStack(spacing: 0) { RoundedRectangle(cornerRadius: 2) }.padding(ChromeSpace.wide).padding(.top, 1)
            RoundedRectangle(cornerRadius: ChromeRadius.box).padding(.leading, 12.0) // .padding(7)
            """
        XCTAssertEqual(DesignScale.count(source), .init())
    }
}

/// The scan: literals given where a value of the scale belongs.
enum DesignScale {
    struct Count: Equatable {
        var text = 0
        var corners = 0
        var gaps = 0
        var colours = 0

        mutating func add(_ other: Count) {
            text += other.text
            corners += other.corners
            gaps += other.gaps
            colours += other.colours
        }
    }

    /// The files that are a palette: the one place their colours are written.
    static let palettes: Set<String> = [
        "Overterm/Window/ChromeTheme.swift", "Overterm/Charts/TimePlot.swift", "OvertermCore/Tabs/TabStatusViews.swift",
        "OvertermCore/Tabs/ProductionColor.swift", "OvertermCore/Tabs/TabColor.swift", "OvertermCore/Editor/SyntaxPalette.swift",
        "OvertermCore/Overgit/GraphGutter.swift",
    ]

    static let texts = Set(ChromeText.allCases.map(\.rawValue))
    /// 2 and under is a mark too small to have a corner: a legend's square.
    static let corners: Set<CGFloat> = [1, 1.5, 2, ChromeRadius.badge, ChromeRadius.control, ChromeRadius.box, ChromeRadius.panel]
    /// None and a hairline too.
    static let gaps: Set<CGFloat> = [
        0, 1, ChromeSpace.hair, ChromeSpace.tight, ChromeSpace.small, ChromeSpace.regular, ChromeSpace.wide, ChromeSpace.section, ChromeSpace.page,
    ]

    static func count(_ source: String, palette: Bool = false) -> Count {
        let source = source as NSString
        var count = Count()
        count.text = values(source, scaledText).count { !texts.contains($0) }
        // A size beside the setting: never on the scale.
        count.text += values(source, rawText).count
        count.corners = values(source, corner).count { !corners.contains($0) }
        count.gaps = values(source, gap).count { !gaps.contains($0) }
        if !palette { count.colours = values(source, colour).count }
        return count
    }

    // NSRegularExpression: Swift's own took two minutes over the sources in
    // a debug build, this under a second.
    private static let scaledText = pattern(#"ChromeMetrics\.text\(([0-9.]+)\)"#)
    private static let rawText = pattern(#"\.system\(size: ([0-9.]+)"#)
    private static let corner = pattern(#"cornerRadius: ([0-9.]+)"#)
    private static let gap = pattern(#"(?:spacing: |\.padding\((?:[^,()\n]*, )?)([0-9.]+)"#)
    private static let colour = pattern(#"(?:Color\(red|NSColor\((?:srgbRed|red)): ([0-9.]+)"#)

    private static func pattern(_ text: String) -> NSRegularExpression {
        // swift-format-ignore: NeverUseForceTry
        try! NSRegularExpression(pattern: text)
    }

    /// The numbers it finds, but in a comment.
    private static func values(_ source: NSString, _ pattern: NSRegularExpression) -> [CGFloat] {
        pattern.matches(in: source as String, range: NSRange(location: 0, length: source.length)).compactMap { match in
            let start = source.lineRange(for: NSRange(location: match.range.location, length: 0)).location
            let before = source.substring(with: NSRange(location: start, length: match.range.location - start))
            guard !before.contains("//") else { return nil }
            return Double(source.substring(with: match.range(at: 1))).map { CGFloat($0) }
        }
    }
}
