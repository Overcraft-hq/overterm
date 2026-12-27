import XCTest

@testable import OvertermCore

/// What `Secrets` and `GitRemoteURL` mask, for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md). Every credential here is made up: the shapes'
/// documented examples, or a word that is plainly no password.
final class MaskingAnswerTests: XCTestCase {
    /// Plainly no password, and never a whole word of the lines around it.
    private static let pw = ["made", "up", "pw"].joined(separator: "-")

    func testWhichNamesAreSecret() {
        let names = [
            "RABBITMQ_DEFAULT_PASS", "MYSQL_PWD", "REDIS_PASS", "GPG_PASSPHRASE", "DB_PASS", "SMTP_PASS", "rootPwd", "dbPass", "smtp.pass",
            "CERT_PIN", "DB_PASSWORD", "API_TOKEN", "AWS_SECRET_ACCESS_KEY", "SSHPASS", "REDISCLI_AUTH", "GITHUB_TOKEN", "DATABASE_DSN",
            "PWD", "OLDPWD", "BYPASS_CACHE", "COMPASS_URL", "PASSENGER_COUNT", "SPINNER", "LOG_LEVEL", "PORT", "KEYBOARD", "MONKEY",
            "PUBLIC_KEY_PATH", "AUTH_ENABLED", "password", "password_hash", "api_key", "user_id", "token_count", "salt", "", "x",
        ]
        SharedAnswers.check(
            "masking", "secret-names",
            names.map { SharedAnswers.Case(["name": $0], ["secret": Secrets.isSecret($0), "column": Secrets.isSecretColumn($0)]) })
    }

    static let urls = [
        "https://user:token@github.com/acme/web.git",
        "https://token@github.com/acme/web.git",
        "https://user:p@ss word@github.com/acme/web",
        "ssh://git@github.com/acme/web.git",
        "git@github.com:acme/web.git",
        "https://github.com/acme/web",
        "http://api:8080/users/jane@example.com",
        "https://host/x?u=a@b",
        "postgres://app:secret@db.acme.test:5432/app",
        "redis://:secret@cache.acme.test:6379/0",
        "1https://user:pw@host/x",
        "://user@host",
        "",
        "https://user:p@ss@h.example/x@y",
        "https://user:to ken@h.example/x",
        "oci://robot:s3cr3t@h.example/charts",
        "https://h.example/users/jane@h.example",
        "see a://url@x",
    ]

    func testAnAddressWithoutItsUserinfo() {
        SharedAnswers.check("masking", "url-without-userinfo", Self.urls.map { SharedAnswers.Case(["url": $0], GitRemoteURL.withoutUserinfo($0)) })
    }

    func testATextWithoutAnyAddresssUserinfo() {
        let texts =
            Self.urls + [
                "fatal: could not read from https://user:token@github.com/acme/web.git and https://bot@gitlab.com/x",
                "remote: see https://github.com/users/jane@example.com",
                "Cloning into 'web'... https://x-access-token:abc@github.com/acme/web",
                "no address here, just an @ sign",
                "a://b@c d://e@f",
                "clone 'https://u:t@h.example/a' and ssh://git@h.example/b",
                "1://u@h", "a1://u@h", "x://a://u:p@h", "ş://u@h é://ü:ö@h", "https://ü:ö@h", "https://", "a@b",
                "https://h.example:8080 for jane@x", "\"https://h.example:8080\": ask jane@x", "https://h.example: ask jane@x",
                "https://[fd00::1]:8080 for jane@x", "fatal: https://user:to ken@h.example/x not found",
            ]
        SharedAnswers.check("masking", "text-without-userinfo", texts.map { SharedAnswers.Case(["text": $0], GitRemoteURL.stripUserinfo(inText: $0)) })
    }

    func testAnAddresssPasswordMasked() {
        let texts =
            Self.urls + [
                "connect postgres://app:secret@db1/app then mysql://root:other@db2:3306/x",
                "GET http://api:8080/users/jane@example.com",
            ]
        SharedAnswers.check(
            "masking", "mask-url",
            texts.map { SharedAnswers.Case(["text": $0], ["one": Secrets.maskURL($0), "every": Secrets.maskURLs(in: $0)]) })
    }

    func testTokensMaskedByTheirShape() {
        let texts = [
            "token ghp_abcdefghijklmnopqrstuvwxyz0123456789 here",
            "sk-ant-api03-abcdefghijklmnopqrstuvwxyz",
            "sk-payments-worker-deployment-blue-green",
            "key AKIAIOSFODNN7EXAMPLE end",
            "xoxb-1234567890-abcdefghij",
            "glpat-abcdefghijklmnopqrst",
            "eyJhbGciOiJSUzI1NiJ9.eyJzdWIiOiJhY21lIn0.c2lnbmF0dXJlLXZhbHVl",
            "a=ghp_abcdefghijklmnopqrstuvwxyz0123456789\nb=AKIAIOSFODNN7EXAMPLE",
            "-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEA\n-----END RSA PRIVATE KEY-----",
            "-----BEGIN PRIVATE KEY-----\nbm90LWEta2V5",
            "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----",
            "\u{1B}[31mghp_abcdefghijklmnopqrstuvwxyz0123456789\u{1B}[0m",
            "xghp_abcdefghijklmnopqrstuvwxyz0123456789",
            "the answer was hunter22",
            "",
        ]
        SharedAnswers.check(
            "masking", "mask-tokens",
            texts.map { text in
                let masked = Secrets.maskTokens(in: text)
                return SharedAnswers.Case(["text": text], ["text": masked.text, "count": masked.count])
            })
    }

    /// Credentials in a text somebody else wrote (`Secrets.scrubCredentials`):
    /// the Rust app's `masking::scrub` is held to the same, both apps one rule.
    func testCredentialsInText() {
        // Put together here, so that nobody who looks for tokens takes one for real.
        let github = "gh" + "p_FakeGithubToken1234567890abcdefghij"
        let slack = "xo" + "xb-1234-5678-fakeSlackToken"
        let jwt = "ey" + "JhbGciOiJmYWtlIn0.eyJzdWIiOiJmYWtlIn0.ZmFrZS1zaWduYXR1cmU"
        let blob = "Ab3dEfGhIjKlMnOpQrStUvWxYz012345+/AbCdEfGhIjKlMn=="
        let key = "-----BEGIN EC PRIV" + "ATE KEY-----\nMHcFake\nFake\n-----END EC PRIV" + "ATE KEY-----"
        let armour = "-----BEGIN " + "PRIVATE KEY-----"
        let texts = [
            "a \(jwt) b", "\"\(github)\"", "\(slack) and \(slack)", "Authorization: Bearer abc.def-fake", "authorization: Basic aHVudGVyMjI=",
            "id AKIA" + "IOSFODNN7EXAMPLE.", "ya29.a0AfFakeFake x", "value \(blob) in a line", "value=\(blob)", "\(blob)next, \(blob)\(blob)",
            key + " x", String(key[..<key.range(of: "-----END")!.lowerBound]), "back at http://localhost:8000/?code=hunter22&state=x",
            #"password: "correct horse battery""#, #"{"password":"p@ss w0rd","user":"jane"}"#, #"{"client_secret": "a \"quoted\" word", "n": 1}"#,
            "passphrase='two words here' next", "DB_PASS=\"x y z\"", "password=hunter22 rest", "password: 'it''s a secret' # db",
            "password: \"correct horse", "password: \"correct horse\nnext: 1", "client-key-data: LS0tFake", "certificate-authority-data: LS0tFake",
            "id-token: a refresh-token=b", "idToken: a, accessToken: b", "aws_secret_access_key = a", "SecretAccessKey: a",
            "export API_TOKEN: x db.pass=y&api_key=z", "token: \tabc-fake\nnext: 1", #"bad: {\"token\":\"hunter22\"}"#,
            "https://b.example/o?X-Amz-Signature=0a1b2c&X-Amz-Security-Token=x%2Fy",
            #"invalid: "{\"password\":\"p@ss w0rd\",\"user\":\"jane\"}""#, #"{\"a\":{\"token\": \"q\\\"x y\", \"n\":1}}"#,
            #"{\\\"api_key\\\":\\\"one two\\\",\\\"b\\\":2}"#, #"{\"pwd\":123456,\"n\":1}"#, #"{\"password\":\"abc\\\\\"} (sign in again)"#,
            #"{\"password\":\"a b\\\\\\\\\",\"n\":1}"#, #"{\"password\":\"a\\\\\\\"b c\",\"n\":1}"#, #"{\"password\":\"p@ss w0"#,
            #"password: "correct horse bat"#, "passphrase='two words he\nnext: 1", #"{\"bypass\":\"no word\",\"name\":\"web\"}"#,
            "key: x\n\(armour)\nMIIB short\nlines of it", "", "bypass=true compass: north", "token:\n  value",
            "secret:\n  defaultMode: 420\n  secretName: web-tls", "secretName: web-tls, tokens: 3", "sha256:" + String(repeating: "3f2a9c", count: 10) + "abcd",
            "9c8fa27d1e3b4c5a6f7e8d9c0b1a2f3e4d5c6b7a", "4f1d7a2e-9c3b-4e8a-b1d6-7c2e9f0a3b5d", "acme-storefront-web-7d9f8c6b5d-x2x4z-and-more",
            "/var/lib/kubelet/pods/Abc123/volumes/kubernetes.io", "https://git.acme.example/Acme/Shop1/tree/main/overlays",
            "A_VERY_LONG_NAME_of_a_Setting_in_2026=on", "HorizontalPodAutoscalerWithoutDigits", "HorizontalPodAutoscaler/acme-web-frontend-v2",
            "TheQuickBrownFoxJumpsOverTheLazyDogAgainAndAgain", "Ab3dEfGhIjKlMnOpQrStUvWxYz0123456789", "ab3defghijklmnopqrstuvwxyz0123456789abcd",
            "sk_live_FakeStripeKey12345678", "gl" + "pat-FakeToken12345678", "github_pat_FakeFineGrained123456789", "xGhp_notAToken12345678",
            "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----", "-----BEGIN PGP PRIVATE KEY BLOCK-----\nx\n-----END PGP PRIVATE KEY BLOCK-----",
            "Bearer", "password:", "password = ", "the answer was hunter22", "PASSWORD=Hunter22!", "pass: x, passive: y", "client_key_data: q",
            "session_token=abc; Path=/", "signature: deadbeef", "apiKey='k'", "\"secret\": null", "&sig=abc123&x=1", "?code=", #"{\"password\":\"p@ss w0"# + "\nnext: 1",
            #"a {\"token\":\"x\"} b"# + "\n" + #"c {\"pwd\":\"y z"#,
        ]
        SharedAnswers.check("masking", "scrub", texts.map { SharedAnswers.Case(["text": $0], Secrets.scrubCredentials($0)) })
    }

    func testPasswordsInACommandsArguments() {
        let pw = Self.pw
        let lines = [
            "docker login -u acme -p \(pw)",
            "docker login -u acme --password=\(pw) registry.acme.test",
            "docker login -u acme -p ${REGISTRY_PASSWORD}",
            "docker run -p 8080:80 nginx",
            "sshpass -p \(pw) ssh h",
            "SSHPASS=\(pw) sshpass -e ssh h",
            "mysql -u root -p\(pw) app",
            "mysql -u root -p app",
            "redis-cli -a \(pw) ping",
            "PGPASSWORD=\(pw) psql -h db app",
            "ldapsearch -x -w \(pw) -b dc=acme",
            "smbclient -U acme%\(pw) //files/share",
            "openssl rsa -in key.pem -passin pass:\(pw) -passout env:NEW",
            "mount -t smbfs //alice:\(pw)@files.acme.test/share /Volumes/share",
            "podman pull --creds acme:\(pw) quay.io/acme/web",
            "skopeo inspect --creds acme docker://a",
            "htpasswd -b .htpasswd acme \(pw)",
            "htpasswd -nb acme -Xy9\(pw)",
            "docker -H tcp://docker.acme.test:2376 --tlsverify login -u acme -p \(pw)",
            "helm --kube-context acme registry login ghcr.io -p \(pw)",
            "curl -u acme:\(pw) https://api.acme.test",
            "curl -H Authorization:Bearer\u{20}x https://api.acme.test",
            "acme-server --key /certs/acme.pem",
            "git clone https://acme:\(pw)@github.com/acme/web",
            "kubectl get pods",
        ]
        SharedAnswers.check(
            "masking", "mask-arguments",
            lines.map { line in
                let words = line.split(separator: " ").map(String.init)
                return SharedAnswers.Case(["words": words], Secrets.maskArguments(words))
            })
    }
}
