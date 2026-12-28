import XCTest

@testable import Overterm

/// The snapshot as an agent reads it (`BrowserSession.describe`) and the
/// names that say a field holds a secret (`BrowserSession.isSecretField`),
/// for the Rust side (`SharedAnswers`, docs/rust-answers.md). Every page,
/// name and value here is made up.
final class BrowserSnapshotAnswerTests: XCTestCase {
    func testSecretFields() {
        let names = [
            "", "Password", "password", "passcode", "Passphrase", "pass", "passenger", "bypass", "pwd", "user_pwd", "OTP", "otp-code", "One-time code",
            "onetime", "CVC", "cvv2", "Card number", "cardnumber", "Security code", "PIN", "pinned", "spin", "Secret", "client_secret", "token",
            "API key", "apikey", "api_key", "Email", "Search", "Name", "ПАРОЛЬ", "Pass word", "passwörter", "my\npassword",
        ]
        SharedAnswers.check("browser", "secret-field", names.map { SharedAnswers.Case($0, BrowserSession.isSecretField(name: $0)) })
    }

    func testSnapshotText() throws {
        let pages = [
            #"{}"#,
            #"{"title":"Shop","url":"http://localhost:3000/","text":"Welcome"}"#,
            #"{"title":"Sign in","url":"http://localhost:3000/login","text":"Sign in","elements":[{"ref":"e1","role":"input[email]","name":"Email","value":"ada@example.test","secret":false,"states":["required"]},{"ref":"e2","role":"input[password]","name":"Password","value":"hunter2","secret":false,"states":[]},{"ref":"e3","role":"input[text]","name":"One-time code","value":"123456","states":["focused"]},{"ref":"e4","role":"button","name":"Sign in","value":"","secret":false,"states":["disabled"]},{"ref":"e5","role":"input[text]","name":"Note","value":"x","secret":true}]}"#,
            #"{"title":"Form","url":"http://localhost/form","text":"","elements":[{"ref":"e1","role":"select","name":"Size","value":"M","secret":false,"states":[],"options":[{"t":"S","s":false},{"t":"M","s":true},{"t":"L"}],"moreOptions":3},{"ref":"e2","role":"select","name":"PIN","value":"1","secret":false,"options":[{"t":"1","s":true}],"moreOptions":0},{"ref":"e3","role":"select","name":"Empty","options":[]}]}"#,
            #"{"title":"Frames","url":"http://localhost/","text":"a\n\nb","elements":[],"more":12,"unread":2,"unreadHosts":["ads.test","(no address)"],"shadows":1,"frames":2,"textCut":12000}"#,
            #"{"title":"Few","url":"http://localhost/","unread":1,"unreadHosts":[],"shadows":0,"frames":1,"more":0,"textCut":0}"#,
            #"{"title":"Odd","url":"http://localhost/","shadows":2.7,"frames":true,"more":"3","elements":[{"ref":"e1","role":"link","name":"Home","value":"","states":["visited",1]},{"ref":"e2"}],"text":"…"}"#,
            #"{"title":7,"url":null,"elements":[1,2],"text":["no"]}"#,
        ]
        var cases: [SharedAnswers.Case] = []
        for page in pages {
            let object = try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(page.utf8)) as? [String: Any])
            cases.append(SharedAnswers.Case(object, BrowserSession.describe(object)))
        }
        SharedAnswers.check("browser", "snapshot-text", cases)
    }
}
