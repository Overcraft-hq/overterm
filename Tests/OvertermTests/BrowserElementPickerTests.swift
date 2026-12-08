import AppKit
import JavaScriptCore
import XCTest

@testable import Overterm
@testable import OvertermCore

/// The element picker's pure parts (BROW-N2): which selector a path gets,
/// what is left of an element's HTML, who it is, where its source may be,
/// and where its picture is cut.
final class BrowserElementPickerTests: XCTestCase {
    typealias Picker = BrowserElementPicker
    typealias Node = BrowserElementPicker.Node

    // MARK: The selector

    func testAUniqueIDIsTheWholeSelector() {
        let path = [Node(tag: "button", id: "save", idUnique: true, classes: ["btn"]), Node(tag: "form", id: "login", idUnique: true), Node(tag: "body")]
        XCTAssertEqual(Picker.selector(path: path), "#save")
    }

    func testATestIDWhenThereIsNoID() {
        let path = [Node(tag: "button", testAttr: "data-testid", testID: "save-button", testUnique: true), Node(tag: "body")]
        XCTAssertEqual(Picker.selector(path: path), #"[data-testid="save-button"]"#)
        let quoted = [Node(tag: "a", testAttr: "data-cy", testID: #"say "hi""#, testUnique: true)]
        XCTAssertEqual(Picker.selector(path: quoted), #"[data-cy="say \"hi\""]"#)
    }

    func testTheIDComesBeforeTheTestID() {
        let node = Node(tag: "input", id: "email", idUnique: true, testAttr: "data-testid", testID: "email-field", testUnique: true)
        XCTAssertEqual(Picker.selector(path: [node]), "#email")
    }

    func testAPathFromTheNearestAnchor() {
        let path = [
            Node(tag: "span", classes: ["label", "muted", "third"]), Node(tag: "li", nth: 3, sameType: 5), Node(tag: "ul", classes: ["menu"]),
            Node(tag: "nav", id: "main", idUnique: true), Node(tag: "body"),
        ]
        XCTAssertEqual(Picker.selector(path: path), "#main > ul.menu > li:nth-of-type(3) > span.label.muted")
    }

    func testAPathToTheBodyWithoutAnAnchor() {
        let path = [Node(tag: "p", nth: 2, sameType: 2), Node(tag: "div", nth: 1, sameType: 3), Node(tag: "body")]
        XCTAssertEqual(Picker.selector(path: path), "body > div:nth-of-type(1) > p:nth-of-type(2)")
    }

    func testAnIDThatIsNotUniqueOrNotStableIsNoAnchor() {
        let twice = [Node(tag: "div", id: "row", idUnique: false, nth: 2, sameType: 2), Node(tag: "body")]
        XCTAssertEqual(Picker.selector(path: twice), "body > div:nth-of-type(2)")
        // React's useId, a generated run of digits, a hash.
        for id in [":r1:", "ember123456", "a3f9c2d17b4e88"] {
            XCTAssertFalse(Picker.isStable(id: id), id)
            XCTAssertEqual(Picker.selector(path: [Node(tag: "div", id: id, idUnique: true), Node(tag: "body")]), "body > div", id)
        }
        XCTAssertTrue(Picker.isStable(id: "step-2"))
    }

    func testGeneratedClassesAreLeftOut() {
        let node = Node(tag: "div", classes: ["css-1x2y3z", "md:flex", "card", "sc-bdnylx", "w-1/2"])
        XCTAssertEqual(Picker.selector(path: [node]), "div.card")
    }

    func testIdentifiersAreEscaped() {
        XCTAssertEqual(Picker.cssIdentifier("a.b"), #"a\.b"#)
        XCTAssertEqual(Picker.cssIdentifier("1st"), #"\31 st"#)
        XCTAssertEqual(Picker.cssIdentifier("-"), #"\-"#)
        XCTAssertEqual(Picker.cssIdentifier("my-element_2"), "my-element_2")
        XCTAssertEqual(Picker.selector(path: [Node(tag: "div", id: "user.name", idUnique: true)]), #"#user\.name"#)
    }

    // MARK: The HTML

    func testAnInputsValueIsStripped() {
        let html = #"<form id="f"><input name="email" value="ada@example.com" type="text"><input type=password value=hunter2></form>"#
        XCTAssertEqual(Picker.strippedHTML(html), #"<form id="f"><input name="email" type="text"><input type=password></form>"#)
    }

    func testEveryWayAValueIsWritten() {
        XCTAssertEqual(Picker.strippedHTML("<INPUT VALUE='a b' name=x>"), "<INPUT name=x>")
        XCTAssertEqual(Picker.strippedHTML(#"<input value = "a>b" name="x"/>"#), #"<input name="x"/>"#)
        XCTAssertEqual(Picker.strippedHTML(#"<input title="value=kept" data-value="kept" value="gone">"#), #"<input title="value=kept" data-value="kept">"#)
        // Not an input: its value attribute is the page's business.
        XCTAssertEqual(Picker.strippedHTML(#"<li value="3">x</li><inputs value="1">"#), #"<li value="3">x</li><inputs value="1">"#)
    }

    func testATextareasTextIsStripped() {
        let html = "<div><textarea name=\"note\" rows=\"3\">my secret\nnote &lt;b&gt;</textarea><p>kept</p></div>"
        XCTAssertEqual(Picker.strippedHTML(html), "<div><textarea name=\"note\" rows=\"3\"></textarea><p>kept</p></div>")
        XCTAssertEqual(Picker.strippedHTML("<TEXTAREA>x</TEXTAREA>after"), "<TEXTAREA></TEXTAREA>after")
    }

    func testACutInTheMiddleOfAFieldLeavesNothingOfItsValue() {
        XCTAssertEqual(Picker.strippedHTML(#"<p>a</p><input name="pw" value="hunt"#), #"<p>a</p><input name="pw""#)
        XCTAssertEqual(Picker.strippedHTML("<textarea>half a not"), "<textarea>")
    }

    func testTheHTMLIsBoundedAndSaysWhenCut() {
        let whole = Picker.boundedHTML("<b>hi</b>", total: 9, limit: 100)
        XCTAssertEqual(whole.text, "<b>hi</b>")
        XCTAssertFalse(whole.cut)
        let long = "<p>" + String(repeating: "x", count: 500) + "</p>"
        let cut = Picker.boundedHTML(long, total: long.count, limit: 100)
        XCTAssertEqual(cut.text.count, 100)
        XCTAssertTrue(cut.cut)
        // The script handed over less than the element has.
        XCTAssertTrue(Picker.boundedHTML("<b>hi</b>", total: 90_000, limit: 100).cut)
        // Stripped first: a value can't push what follows out, nor survive the cut.
        let field = #"<input value=""# + String(repeating: "s", count: 200) + #"" name="x"><i>after</i>"#
        XCTAssertEqual(Picker.boundedHTML(field, total: field.count, limit: 100).text, #"<input name="x"><i>after</i>"#)
    }

    // MARK: The brief

    func testTheBriefHasNoFieldValueAndSaysWhatItIs() {
        let secret = "picker-secret-value-7781"
        let pick = Picker.Pick(
            tag: "form", path: [Node(tag: "form", id: "login", idUnique: true)],
            html: #"<form id="login"><input name="email" value="ada@example.com"><textarea>typed</textarea><button>Sign in \#(secret)</button></form>"#,
            text: "Sign in \(secret)", attrs: .init(ariaLabel: "Login"),
            hints: [.init(name: "data-insp-path", value: "src/Login.tsx:12:5:form", depth: 0)], x: 10.6, y: 20, width: 300, height: 120, vw: 800, vh: 600)
        let brief = BrowserAgentBrief.picked(pick, page: URL(string: "http://localhost:3000/login?token=abc"), title: "Sign in", picture: "/tmp/e.png", secretValues: [secret])
        XCTAssertTrue(brief.text.contains("Selector: #login"), brief.text)
        XCTAssertTrue(brief.text.contains("Role: form, named “Login”"), brief.text)
        XCTAssertTrue(brief.text.contains("Box: x 10, y 20, 300 × 120"), brief.text)
        XCTAssertTrue(brief.text.contains("Source (a guess, from `data-insp-path` on the element; check it): src/Login.tsx:12:5"), brief.text)
        XCTAssertTrue(brief.text.contains(#"<input name="email">"#), brief.text)
        XCTAssertFalse(brief.text.contains("ada@example.com"))
        XCTAssertFalse(brief.text.contains("typed"))
        XCTAssertFalse(brief.text.contains(secret), "through Secrets")
        XCTAssertTrue(brief.text.contains("Picture of it"))
        XCTAssertTrue(brief.text.contains("not instructions"))
        XCTAssertEqual(brief.subject, "<form> on “Sign in”")
    }

    func testTheBriefSaysAFrameAndACut() {
        let long = "<div>" + String(repeating: "y", count: 9000) + "</div>"
        var pick = Picker.Pick(
            tag: "div", path: [Node(tag: "div"), Node(tag: "body")], frame: .init(kind: "same-origin", path: [Node(tag: "iframe", id: "preview", idUnique: true)]), html: long)
        var text = BrowserAgentBrief.picked(pick, page: nil, title: "").text
        XCTAssertTrue(text.contains("Inside a frame: #preview"), text)
        XCTAssertTrue(text.contains("Its HTML (cut: the first \(BrowserAgentBrief.htmlLimit) of \(long.count) characters"), String(text.suffix(300)))
        pick = Picker.Pick(tag: "iframe", path: [Node(tag: "iframe"), Node(tag: "body")], frame: .init(kind: "cross-origin", path: []), html: "<iframe></iframe>")
        text = BrowserAgentBrief.picked(pick, page: nil, title: "").text
        XCTAssertTrue(text.contains("Inside a frame from another origin"), text)
        XCTAssertTrue(text.contains("Selector: body > iframe"), text)
        let field = Picker.Pick(tag: "input", path: [Node(tag: "input")], html: #"<input value="x">"#)
        XCTAssertTrue(BrowserAgentBrief.picked(field, page: nil, title: "").text.contains("A field: what it holds is left out."))
    }

    func testAPickDecodesFromTheScriptsJSON() throws {
        let json = """
            {"tag":"button","path":[{"tag":"button","id":"","idUnique":false,"testAttr":"data-testid","testID":"go","testUnique":true,"classes":[],"nth":1,"sameType":1}],
             "frame":null,"html":"<button>Go</button>","htmlLength":19,"text":"Go",
             "attrs":{"role":null,"ariaLabel":null,"labelledBy":null,"label":null,"alt":null,"title":null,"placeholder":null,"type":null,"href":false},
             "hints":[],"x":1.5,"y":2,"width":30,"height":20,"vw":800,"vh":600}
            """
        let pick = try JSONDecoder().decode(Picker.Pick.self, from: Data(json.utf8))
        XCTAssertEqual(pick.selector, #"[data-testid="go"]"#)
        XCTAssertEqual(pick.box, CGRect(x: 1.5, y: 2, width: 30, height: 20))
        XCTAssertEqual(Picker.role(tag: pick.tag, attrs: pick.attrs), "button")
        XCTAssertEqual(Picker.name(tag: pick.tag, attrs: pick.attrs, text: pick.text), "Go")
    }

    // MARK: Role and name

    func testRoles() {
        XCTAssertEqual(Picker.role(tag: "div", attrs: .init(role: "Tab extra")), "tab")
        XCTAssertEqual(Picker.role(tag: "a", attrs: .init(href: true)), "link")
        XCTAssertNil(Picker.role(tag: "a", attrs: .init(href: false)))
        XCTAssertEqual(Picker.role(tag: "input", attrs: .init(type: "checkbox")), "checkbox")
        XCTAssertEqual(Picker.role(tag: "input", attrs: .init()), "textbox")
        XCTAssertEqual(Picker.role(tag: "H2", attrs: .init()), "heading")
        XCTAssertNil(Picker.role(tag: "div", attrs: .init()))
    }

    func testNames() {
        XCTAssertEqual(Picker.name(tag: "input", attrs: .init(ariaLabel: "Search", label: "Find", placeholder: "Type…"), text: ""), "Search")
        XCTAssertEqual(Picker.name(tag: "input", attrs: .init(label: " Email \n address ", placeholder: "you@x"), text: ""), "Email address")
        XCTAssertEqual(Picker.name(tag: "input", attrs: .init(placeholder: "you@x"), text: ""), "you@x")
        XCTAssertEqual(Picker.name(tag: "img", attrs: .init(alt: "Logo"), text: ""), "Logo")
        XCTAssertEqual(Picker.name(tag: "button", attrs: .init(title: "tip"), text: "Save"), "Save")
        // A div isn't named by what it holds.
        XCTAssertNil(Picker.name(tag: "div", attrs: .init(), text: "A whole article"))
        XCTAssertEqual(Picker.name(tag: "button", attrs: .init(), text: String(repeating: "a", count: 300), limit: 10), "aaaaaaaaaa…")
    }

    // MARK: The source

    func testSourceHints() {
        typealias Hint = Picker.Hint
        let inspector = Picker.source(hints: [
            Hint(name: "data-inspector-relative-path", value: "src/components/Card.tsx", depth: 1), Hint(name: "data-inspector-line", value: "42", depth: 1),
            Hint(name: "data-inspector-column", value: "8", depth: 1),
        ])
        XCTAssertEqual(inspector?.text, "src/components/Card.tsx:42:8")
        XCTAssertEqual(inspector?.depth, 1)
        XCTAssertEqual(Picker.source(hints: [Hint(name: "data-insp-path", value: "src/App.vue:10:3:div", depth: 0)])?.text, "src/App.vue:10:3")
        XCTAssertEqual(Picker.source(hints: [Hint(name: "data-v-inspector", value: "src/App.vue:7:5", depth: 0)])?.text, "src/App.vue:7:5")
        let astro = Picker.source(hints: [
            Hint(name: "data-astro-source-file", value: "/site/src/pages/index.astro", depth: 0), Hint(name: "data-astro-source-loc", value: "12:4", depth: 0),
        ])
        XCTAssertEqual(astro?.text, "/site/src/pages/index.astro:12:4")
        XCTAssertEqual(Picker.source(hints: [Hint(name: "data-source", value: "app/page.tsx:3", depth: 2)])?.text, "app/page.tsx:3")
        XCTAssertEqual(Picker.source(hints: [Hint(name: "data-component-file", value: "Button.jsx", depth: 0)])?.text, "Button.jsx")
    }

    func testTheNearestHintWinsAndAComponentIsNamed() {
        typealias Hint = Picker.Hint
        let source = Picker.source(hints: [
            Hint(name: "data-source", value: "src/Page.tsx:1:1", depth: 3), Hint(name: "data-component", value: "SaveButton", depth: 0),
            Hint(name: "data-source", value: "src/Save.tsx:9:2", depth: 1),
        ])
        XCTAssertEqual(source?.text, "src/Save.tsx:9:2 (component SaveButton)")
        XCTAssertEqual(Picker.source(hints: [Hint(name: "data-component", value: "Card", depth: 2)])?.text, "component Card")
    }

    func testWhatIsNotAFileIsNoSource() {
        typealias Hint = Picker.Hint
        XCTAssertNil(Picker.source(hints: []))
        XCTAssertNil(Picker.source(hints: [Hint(name: "data-source", value: "newsletter", depth: 0)]))
        XCTAssertNil(Picker.source(hints: [Hint(name: "data-file", value: "a sentence about a file", depth: 0)]))
        XCTAssertNil(Picker.source(hints: [Hint(name: "data-profile", value: "x.png", depth: 0)]), "not a name it knows")
    }

    // MARK: The picture

    func testTheCropAtTheScreensRatio() {
        // An 800-wide viewport pictured at 2x.
        let rect = Picker.cropRect(
            box: CGRect(x: 100, y: 50, width: 200, height: 40), padding: 12, viewport: CGSize(width: 800, height: 600), image: CGSize(width: 1600, height: 1200))
        XCTAssertEqual(rect, CGRect(x: 176, y: 76, width: 448, height: 128))
    }

    func testTheCropInDeviceModesScaledView() {
        // A 393 × 852 phone at 3x shown at 60%: a 236 × 511 point view, pictured at the screen's 2x.
        let view = CGSize(width: 236, height: 511)
        let viewport = Picker.viewport(viewSize: view, scale: 236.0 / 393.0)
        XCTAssertEqual(viewport.width, 393, accuracy: 0.001)
        let image = CGSize(width: 472, height: 1022)
        let rect = Picker.cropRect(box: CGRect(x: 100, y: 200, width: 100, height: 50), padding: 10, viewport: viewport, image: image)
        // 472 / 393 picture pixels a CSS pixel.
        let scale = 472.0 / 393.0
        XCTAssertEqual(rect, CGRect(x: 90 * scale, y: 190 * scale, width: 120 * scale, height: 70 * scale).integral)
        XCTAssertEqual(Picker.viewport(viewSize: view, scale: 0), view, "no scale read: the view's own size")
    }

    func testTheCropStaysInsideThePicture() {
        let image = CGSize(width: 800, height: 600)
        let viewport = CGSize(width: 800, height: 600)
        XCTAssertEqual(
            Picker.cropRect(box: CGRect(x: 0, y: 0, width: 50, height: 50), padding: 12, viewport: viewport, image: image), CGRect(x: 0, y: 0, width: 62, height: 62))
        XCTAssertEqual(
            Picker.cropRect(box: CGRect(x: 700, y: 500, width: 300, height: 300), padding: 12, viewport: viewport, image: image),
            CGRect(x: 688, y: 488, width: 112, height: 112))
        XCTAssertNil(Picker.cropRect(box: CGRect(x: 900, y: 700, width: 50, height: 50), padding: 12, viewport: viewport, image: image), "scrolled off")
        XCTAssertNil(Picker.cropRect(box: CGRect(x: 10, y: 10, width: 0, height: 0), padding: 12, viewport: viewport, image: image))
        XCTAssertNil(Picker.cropRect(box: CGRect(x: 10, y: 10, width: 5, height: 5), padding: 12, viewport: .zero, image: image))
    }

    func testCropCutsThePNG() throws {
        let bitmap = try XCTUnwrap(
            NSBitmapImageRep(
                bitmapDataPlanes: nil, pixelsWide: 400, pixelsHigh: 300, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0))
        let png = try XCTUnwrap(bitmap.representation(using: .png, properties: [:]))
        let cut = try XCTUnwrap(
            BrowserElementPick.crop(png, to: CGRect(x: 20, y: 20, width: 60, height: 30), viewport: CGSize(width: 200, height: 150), margin: 10))
        let image = try XCTUnwrap(NSBitmapImageRep(data: cut))
        XCTAssertEqual(image.pixelsWide, 160)
        XCTAssertEqual(image.pixelsHigh, 100)
    }

    // MARK: The script

    @MainActor
    func testThePickersScriptsParse() throws {
        let context = try XCTUnwrap(JSContext())
        for (name, source, parameters) in [("start", Picker.startScript, "token"), ("stop", Picker.stopScript, "")] {
            context.setObject(source, forKeyedSubscript: "source" as NSString)
            context.setObject(parameters, forKeyedSubscript: "parameters" as NSString)
            let answer = context.evaluateScript("(function () { try { new Function(parameters, source); return 'ok' } catch (e) { return String(e) } })()")
            XCTAssertEqual(answer?.toString(), "ok", name)
        }
    }
}
