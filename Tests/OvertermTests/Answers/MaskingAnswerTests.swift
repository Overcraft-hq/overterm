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
