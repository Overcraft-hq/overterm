import XCTest

@testable import Overterm

final class PaneTitleTests: XCTestCase {
    private func title(_ title: String, _ directory: String?, name: String? = nil) -> PaneTitle {
        PaneTitle(name: name, title: title, directory: directory, shell: "zsh", home: "/Users/me", host: "mac.local")
    }

    func testAShellAtItsPromptIsTheProgramThenItsFolder() {
        for shown in ["~/src/app", "/Users/me/src/app", "app", ""] {
            XCTAssertEqual(title(shown, "/Users/me/src/app").name, "zsh", shown)
            XCTAssertEqual(title(shown, "/Users/me/src/app").folder, "app", shown)
        }
        XCTAssertEqual(title("~/My Work", "/Users/me/My Work").name, "zsh")
        XCTAssertEqual(title("~", "/Users/me").folder, "~")
    }

    func testAPromptsUserAndHostAreNotSaidHere() {
        XCTAssertEqual(title("me@mac:~/src/app", "/Users/me/src/app"), title("~/src/app", "/Users/me/src/app"))
        XCTAssertEqual(title("me@mac.lan: ~", "/Users/me").name, "zsh")
        XCTAssertEqual(title("me@mac:/tmp/a b", "/tmp/a b").name, "zsh")
        // Elsewhere: which machine is the point, and the folder here says nothing.
        XCTAssertEqual(title("root@web-1:/var/www", "/Users/me").name, "root@web-1:/var/www")
        XCTAssertNil(title("root@web-1:/var/www", "/Users/me").folder)
        XCTAssertEqual(title("git@github.com:a/b.git", "/Users/me").folder, "~")
    }

    func testAProgramKeepsItsTitle() {
        XCTAssertEqual(title("pnpm dev", "/Users/me/src/app").name, "pnpm dev")
        XCTAssertEqual(title("pnpm dev", "/Users/me/src/app").folder, "app")
        XCTAssertEqual(title("./scripts/dev.sh", "/Users/me/src/app").name, "dev.sh")
        XCTAssertEqual(title("nvim src/main.swift", nil).name, "nvim src/main.swift")
        XCTAssertNil(title("nvim src/main.swift", nil).folder)
    }

    func testANameGivenByHandStaysAndIsNotSaidTwice() {
        XCTAssertEqual(title("~/src/app", "/Users/me/src/app", name: "server").name, "server")
        XCTAssertEqual(title("~/src/app", "/Users/me/src/app", name: "server").folder, "app")
        XCTAssertNil(title("~/src/app", "/Users/me/src/app", name: "app").folder)
    }

    func testAWarningOutweighsAPassingNotice() {
        XCTAssertEqual(max(PaneHeaderNeed.shows, .stays), .stays)
        XCTAssertLessThan(PaneHeaderNeed.nothing, .shows)
    }
}
