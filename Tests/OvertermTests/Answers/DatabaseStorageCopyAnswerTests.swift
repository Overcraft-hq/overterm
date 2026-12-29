import XCTest

@testable import OvertermDatabase

/// The keys a bucket file's Rename…, Move… and Copy… make, and the shared
/// link's lifetimes (`StorageCopy`, its pure part), for the Rust side
/// (`SharedAnswers`, docs/rust-answers.md). Every key here is made up.
final class DatabaseStorageCopyAnswerTests: XCTestCase {
    func testKeys() {
        let keys = ["logs/2026/app.log", "report.csv", "a/b/", "", "/lead", "x/.hidden", "x/name.", "x/archive.tar.gz", "ü/ş ç.txt", "noext"]
        var cases: [SharedAnswers.Case] = []
        for key in keys {
            cases.append(
                SharedAnswers.Case(
                    ["key": key], ["folder": StorageCopy.folder(of: key), "name": StorageCopy.name(of: key), "copyName": StorageCopy.copyName(key)]))
        }
        for (key, name) in [
            ("logs/a.log", "b.log"), ("logs/a.log", "  b.log  "), ("logs/a.log", ""), ("logs/a.log", "c/d"), ("a.log", "b"), ("logs/a.log", "\tb\t"),
            ("logs/a.log", "b\n"),
        ] {
            cases.append(SharedAnswers.Case(["renamed": key, "to": name], StorageCopy.renamed(key, to: name) ?? NSNull()))
        }
        for target in ["new/key.txt", "/lead/key", "//two", "folder/", " spaced ", "", "/"] {
            cases.append(SharedAnswers.Case(["moved": target], StorageCopy.moved(to: target) ?? NSNull()))
        }
        cases.append(SharedAnswers.Case(["lifetimes": true], StorageCopy.linkLifetimes.map { [$0.title, $0.seconds] as [Any] }))
        SharedAnswers.check("database", "storage-copy", cases)
    }
}
