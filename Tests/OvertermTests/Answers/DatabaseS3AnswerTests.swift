import XCTest

@testable import OvertermCore

/// SigV4 as the storage client signs, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): requests' headers, presigned URLs, and the
/// canonical path and query. The keys are AWS's documented examples.
final class DatabaseS3AnswerTests: XCTestCase {
    static let urls = [
        "https://examplebucket.s3.amazonaws.com/test.txt", "https://h/b/My%20Folder/a+b.txt", "https://h/b?prefix=a%2F&list-type=2&delimiter=%2F",
        "http://localhost:9000/bucket/k%C3%A9y%20x?uploads", "https://h", "https://h/", "https://h:443/b//double/", "http://h:80/b?b=2&a=1&a=0",
        "https://s3.eu-west-1.amazonaws.com/b/%E2%9C%93?x-id=GetObject&versionId=", "http://127.0.0.1:59000/b/a%2Fb?list-type=2&prefix=",
        "https://h/b/~tilde-._", "https://h/b?q=a+b&r=%2B",
    ]

    func testARequestsHeaders() {
        let date = Date(timeIntervalSince1970: 1_369_353_600)
        var cases: [SharedAnswers.Case] = []
        for url in Self.urls {
            for (token, twice) in [(nil, false), ("made-up-session-token", true)] as [(String?, Bool)] {
                var signer = S3Signer(
                    accessKey: "AKIAIOSFODNN7EXAMPLE", secretKey: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY", sessionToken: token, region: "eu-west-1")
                signer.pathEncodedTwice = twice
                let headers = signer.sign(
                    method: "PUT", url: URL(string: url)!, headers: ["Content-Type": " text/plain ", "x-amz-meta-Note": "a  b"],
                    payloadHash: S3Signer.sha256(Data("body".utf8)), date: date)
                let presigned = signer.presign(url: URL(string: url)!, expires: 900, date: date)
                let input: [String: Any] = ["url": url, "token": token.map { $0 as Any } ?? NSNull(), "twice": twice]
                let answer: [String: Any] = [
                    "headers": headers, "presigned": presigned?.absoluteString ?? NSNull(),
                    "path": S3Signer.canonicalPath(URL(string: url)!, encodedTwice: twice), "query": S3Signer.canonicalQuery(URL(string: url)!),
                    "host": S3Signer.hostHeader(URL(string: url)!),
                ]
                cases.append(SharedAnswers.Case(input, answer))
            }
        }
        SharedAnswers.check("database", "s3-sign", cases)
    }

    func testAnEncodedText() {
        let texts = ["plain", "a b", "a/b", "é😀", "~-._", "%41", "+=&?", ""]
        SharedAnswers.check("database", "s3-encode", texts.map { SharedAnswers.Case(["text": $0], S3Signer.encode($0)) })
    }
}
