import XCTest

@testable import Overterm
@testable import OvertermCore
@testable import OvertermNotes

/// A checkout's `docs/` as a second vault (NOTE-N10): opened beside the
/// app's one, never made, never the setting's, never agents'.
@MainActor
final class DocsVaultTests: XCTestCase {
    nonisolated(unsafe) private var checkout: URL!

    override func setUpWithError() throws {
        checkout = FileManager.default.temporaryDirectory.appendingPathComponent("docs-vault-\(UUID().uuidString)/shop-api", isDirectory: true)
        try FileManager.default.createDirectory(at: checkout.appendingPathComponent("docs/guides"), withIntermediateDirectories: true)
        try "# Index\nSee [[Setup]].".write(to: checkout.appendingPathComponent("docs/Index.md"), atomically: true, encoding: .utf8)
        try "# Setup\nRun it.".write(to: checkout.appendingPathComponent("docs/guides/Setup.md"), atomically: true, encoding: .utf8)
    }

    override func tearDownWithError() throws {
        NotesModel.forgetDocs()
        try? FileManager.default.removeItem(at: checkout.deletingLastPathComponent())
    }

    func testOnlyADocsFolderThatIsThereOpens() throws {
        let bare = checkout.deletingLastPathComponent().appendingPathComponent("bare", isDirectory: true)
        try FileManager.default.createDirectory(at: bare, withIntermediateDirectories: true)
        XCTAssertNil(NotesModel.docs(of: bare))
        XCTAssertFalse(FileManager.default.fileExists(atPath: bare.appendingPathComponent("docs").path), "never made")
        // A file named docs isn't a folder.
        try "x".write(to: bare.appendingPathComponent("docs"), atomically: true, encoding: .utf8)
        XCTAssertNil(NotesModel.docs(of: bare))

        let docs = try XCTUnwrap(NotesModel.docs(of: checkout))
        XCTAssertTrue(docs === NotesModel.docs(of: checkout), "one model a folder")
        XCTAssertTrue(docs.isDocs)
        XCTAssertEqual(docs.title, "shop-api docs")
        XCTAssertFalse(NotesModel.shared.isDocs)
    }

    func testANoteBelongsToItsVault() throws {
        let docs = try XCTUnwrap(NotesModel.docs(of: checkout))
        XCTAssertTrue(NotesModel.owning(checkout.appendingPathComponent("docs/guides/Setup.md")) === docs)
        XCTAssertNil(NotesModel.owning(checkout.appendingPathComponent("README.md")), "the checkout's other files aren't notes")
    }

    func testItsLinksAreObsidiansAndNothingIsWritten() async throws {
        let docs = try XCTUnwrap(NotesModel.docs(of: checkout))
        let before = try FileManager.default.subpathsOfDirectory(atPath: checkout.path).sorted()
        await withCheckedContinuation { continuation in docs.whenLoaded { continuation.resume() } }
        XCTAssertEqual(docs.index.resolver.resolve("Setup", from: "Index.md"), "guides/Setup.md")
        XCTAssertEqual(docs.index.backlinks(of: "guides/Setup.md").map(\.source), ["Index.md"])
        // Its own setting never moves it.
        docs.settingsChanged()
        XCTAssertEqual(docs.vault.root, checkout.appendingPathComponent("docs", isDirectory: true).standardizedFileURL)
        docs.setVisible(true, for: self)
        docs.setVisible(false, for: self)
        XCTAssertEqual(try FileManager.default.subpathsOfDirectory(atPath: checkout.path).sorted(), before, "nothing of Overterm's in the checkout")
    }

    func testTheWindowsChoice() throws {
        let choice = NotesVaultChoice()
        XCTAssertFalse(choice.showsDocs)
        XCTAssertNil(choice.docsOffer)
        choice.checkout = checkout
        XCTAssertEqual(choice.docsOffer?.lastPathComponent, "docs")
        XCTAssertTrue(choice.showDocs(of: checkout))
        XCTAssertTrue(choice.showsDocs)
        XCTAssertEqual(NotesPanelView.vaultLabel(choice.model), "Vault: shop-api docs, a checkout's docs")
        choice.showAppVault()
        XCTAssertTrue(choice.model === NotesModel.shared)
        XCTAssertFalse(choice.showDocs(of: checkout.deletingLastPathComponent()))
    }

    func testAgentsNotesToolsStayOnTheAppsVault() async throws {
        let docs = try XCTUnwrap(NotesModel.docs(of: checkout))
        await withCheckedContinuation { continuation in docs.whenLoaded { continuation.resume() } }
        let vault = FileManager.default.temporaryDirectory.appendingPathComponent("app-vault-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: vault, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: vault) }
        let notes = NotesModel(vault: NotesVault(root: vault))
        let result = try await NotesMCP.call("notes_search", ["query": "Setup"], notes: notes, scope: .everything)
        let text = ((result["content"] as? [[String: Any]])?.first?["text"] as? String) ?? ""
        XCTAssertFalse(text.contains("Setup.md"), text)
    }
}
