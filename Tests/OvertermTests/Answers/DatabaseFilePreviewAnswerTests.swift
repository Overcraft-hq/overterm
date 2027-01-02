import XCTest

@testable import OvertermDatabase

/// What a stored file is shown as, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md). Rows (CSV, TSV, JSON Lines) aren't here yet.
final class DatabaseFilePreviewAnswerTests: XCTestCase {
    static let names = [
        "a.csv", "a.TSV", "x.tab", "l.jsonl", "l.ndjson", "d.json", "m.geojson", "p.PNG", "q.jpeg", "r.svg", "doc.pdf", "part.stl", "part.STEP", "scene.usdz",
        "m.obj", "notes.txt", "README", "README.md", "Dockerfile", ".gitignore", "x.gitignore", "dir/sub.d/file", "dir.d/", "file.", "a b.c d", "archive.tar.gz",
        "data.parquet", "page.HTML", "s.css", "x.js", "y.xml", "z.zip", "w.weird", "", "a.b/c", "photo.heic",
    ]

    private func preview(_ preview: FilePreview) -> Any {
        switch preview {
        case .table: "table"
        case .text(let text, let truncated): ["text": text, "truncated": truncated]
        case .image: "image"
        case .pdf: "pdf"
        case .model: "model"
        case .none: "none"
        }
    }

    private func kind(_ kind: FilePreview.Kind) -> String {
        switch kind {
        case .table(let separator): "table " + (separator.map { String($0) } ?? "lines")
        case .json: "json"
        case .text: "text"
        case .image: "image"
        case .pdf: "pdf"
        case .model: "model"
        case .other: "other"
        }
    }

    func testNames() {
        SharedAnswers.check(
            "database", "file-preview-names",
            Self.names.map { name in
                let k = FilePreview.kind(of: name)
                return SharedAnswers.Case(["name": name], ["kind": kind(k), "whole": k.isWhole, "contentType": FilePreview.contentType(of: name)])
            })
    }

    func testPreviews() {
        let cases: [(String, [UInt8], Bool)] = [
            ("d.json", Array(#"{"b":[1,2.5,{"c":null}],"a":"x/y","é":true}"#.utf8), false), ("d.json", Array(#"{"b":1"#.utf8), false),
            ("d.json", Array(#"{"b":1}"#.utf8), true), ("d.json", Array("42".utf8), false), ("d.json", Array(#""s""#.utf8), false), ("d.json", Array("[]".utf8), false),
            ("d.json", Array("{}".utf8), false), ("n.txt", Array("hello\n".utf8), true), ("n.txt", [0x68, 0xFF, 0x69], false), ("w.weird", Array("plain".utf8), false),
            ("w.weird", [0x61, 0x00, 0x62], false), ("w.weird", [0xC3, 0x28], false), ("p.png", [1, 2, 3], false), ("doc.pdf", [], true), ("part.stl", [0], false),
            ("w.weird", [0xEF, 0xBB, 0xBF, 0x61], false), ("n.txt", [0xEF, 0xBB, 0xBF, 0x61], false), ("d.json", Array("{\"a\":1e400}".utf8), false),
        ]
        SharedAnswers.check(
            "database", "file-previews",
            cases.map { name, bytes, truncated in
                SharedAnswers.Case(
                    ["name": name, "bytes": bytes.map { Int($0) }, "truncated": truncated],
                    preview(FilePreview.make(name: name, data: Data(bytes), truncated: truncated)))
            })
    }
}
