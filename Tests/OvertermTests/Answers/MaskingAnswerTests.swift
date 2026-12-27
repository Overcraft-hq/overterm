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

    /// Scripts in arguments (`sh -c`, Claude Code's `eval '…'`, Codex's
    /// `bash -lc`), quoting of every kind, and the places programs take a
    /// password of their own (`Secrets.maskArguments`), for the Rust side.
    func testScriptsAndPlacesInArguments() {
        let pw = Self.pw
        let parts = ["Zq8", "vX2", "mN7", "pL4"]
        let password = parts.joined()
        let spaced = parts[0] + parts[1] + " " + parts[2] + parts[3]
        let blob = "/" + ["Qx7AcmeGlobexKey", "Zq8vX2mN7pL4", "Rt5Wy9"].joined(separator: "/")
        func line(_ text: String) -> [String] { text.split(separator: " ").map(String.init) }
        func claude(_ command: String) -> [String] {
            [
                "/bin/zsh", "-c", "-l",
                "source /Users/acme/.claude/shell-snapshots/snapshot-zsh-1731650000000-acme01.sh && eval '\(command)' \\< /dev/null && pwd -P >| /var/folders/ac/T/claude-acme-cwd",
            ]
        }
        func newer(_ command: String) -> [String] {
            [
                "/bin/zsh", "-c",
                "source /Users/acme/.claude/shell-snapshots/snapshot-zsh-1731650000000-acme01.sh 2>/dev/null || true && setopt NO_EXTENDED_GLOB 2>/dev/null || true && { \\builtin unalias -- 'which'; } >/dev/null 2>&1 || true && eval '\(command)' < /dev/null && pwd -P >| /tmp/claude-acme-cwd",
            ]
        }
        var cases: [[String]] = [
            "docker login -u acme -p /Xy9\(pw)", "sshpass -p /Xy9\(pw) ssh h", "ldapsearch -x -w /Xy9\(pw) -b dc=acme",
            "smbclient -U acme%/Xy9\(pw) //files/share", "openssl rsa -in key.pem -passin pass:/Xy9\(pw)", "htpasswd -b .htpasswd acme /Xy9\(pw)",
            "podman pull --creds acme:/Xy9\(pw) quay.io/acme/web", "SSHPASS=/Xy9\(pw) sshpass -e ssh h", "htpasswd -b .htpasswd acme -Xy9\(pw)",
            "htpasswd -nb acme -Xy9\(pw)", "htpasswd -bC12 .htpasswd acme \(pw)-htpasswd", "htpasswd -b -- .htpasswd acme \(pw)-htpasswd",
            "docker run -p 8080:80 nginx", "docker compose up -p acme", "podman run -p 5432:5432 postgres", "helm install acme ./chart -p",
            "ssh -p 2222 acme@globex.test", "curl -w %{http_code} https://acme.test", "lsof -U", "grep -w login file",
            "openssl s_client -connect acme.test:443 -passin env:PW", "docker run --name login -p 8080:80 nginx",
            "podman run --name login -p 3000:3000 acme/web", "docker --context login run -p 8080:80 nginx", "docker run -d acme/login -p 8080",
            "helm install login ./chart --set registry.login=true -p", "docker login -p \(pw)-docker; docker run -p 8080:80 nginx",
            "ldappasswd -x -D cn=admin -w \(pw) -a old -s new", "ldapmodify -a -w\(pw) -f x.ldif", "smbclient --user=acme%\(pw) //f/s",
            "smbclient -Uacme%\(pw) //f/s", "crane auth login ghcr.io -u acme -p \(pw)", "oras pull -p \(pw) r/x:1",
            "skopeo copy --src-creds=acme:\(pw) --dest-creds globex docker://a docker://b", "openssl enc -k \(pw); ls -k",
            "mount -t smbfs //alice:\(pw)@files.acme.test/share /Volumes/share", "acme-sync --remote=//alice:\(pw)@files.acme.test/share",
        ].map(line)
        cases += [
            ["sshpass", "-p", "\"${SSH_PW}\"", "ssh", "h"], ["docker", "login", "-p", "${REGISTRY_PASSWORD}"],
            ["sh", "-c", "docker login -u acme -p \(pw)-docker && docker run -p 8080:80 nginx; sshpass -p \(pw)-ssh ssh -p 2222 h"],
            ["acme-cli", "--password=\(spaced)", "serve"], ["acme-cli", "--db-pass=\(spaced)"], ["acme-cli", "--password", spaced],
            ["mysql", "-u", "acme", "-p\(spaced)", "globex"], ["curl", "-uacme:\(spaced)", "https://api.globex.invalid"],
            ["curl", "--user=acme:\(spaced)", "https://api.globex.invalid"], ["env", "PGPASSWORD=\(spaced)", "psql", "-h", "db"],
            ["docker", "run", "-e", "API_TOKEN=\(spaced)", "acme/web"], ["redis-cli", "-a \(password)", "ping"],
            ["sh", "-c", "PGPASSWORD=\(password) psql -h db"], ["/bin/zsh", "-c", "-l", "API_TOKEN=\(password) acme deploy"],
            ["bash", "-lc", "REDIS_PASSWORD=\(password) redis-cli ping"], ["CMD-SHELL", "MYSQL_PWD=\(password) mysqladmin ping"],
            ["/bin/bash", "-o", "pipefail", "-c", "PGPASSWORD=\(password) psql -h db"],
            ["bash", "-euo", "pipefail", "-c", "REDIS_PASSWORD=\(password) redis-cli ping"], ["zsh", "-o", "extglob", "-c", "API_TOKEN=\(password) acme deploy"],
            ["/bin/bash", "-o", "pipefail", "-c", "GOOGLE_APPLICATION_CREDENTIALS=/var/secrets/acme.json ./run --db-password \(password)"],
            ["su", "-c", "GOOGLE_APPLICATION_CREDENTIALS=/var/secrets/acme.json ./run --db-password \(password)"],
            ["acme-cli", "--tls-key=/certs/acme.pem --password \(password)"], ["curl", "-uacme --pass \(password)", "https://api.globex.invalid"],
            ["acme-cli", "--password", "/" + password], ["redis-server", "--requirepass", "/" + password], ["acme-cli", "--auth-token=/" + password],
            ["env", "REDISCLI_AUTH=/" + password, "redis-cli"], ["rclone", "lsd", "s3:", "--s3-secret-access-key", blob],
            ["acme-cli", "--client-secret=\(blob)"], ["env", "AWS_SECRET_ACCESS_KEY=\(blob)", "acme"], ["mongosh", "-u", "acme", "-p", "/" + password],
            ["acme-server", "--key", "/certs/acme.pem"], ["acme-cli", "--password-file", "/run/secrets/acme"], ["acme-cli", "--token-path=/var/run/acme/token"],
            ["env", "DB_PASSWORD_FILE=/run/secrets/acme", "acme"], ["acme-cli", "--token", "${ACME_TOKEN}"],
            ["sh", "-c", "redis-cli  -a \(password)\tping ||\n  docker login -p \(password) acme.test"],
            ["/bin/zsh", "-c", "-l", "cat > /tmp/acme.txt <<EOF\necho one\necho two\nEOF\nredis-cli -a \(password) ping"],
            ["bash", "-lc", "PGPASSWORD='\(spaced)' psql"], ["sh", "-c", "acme-cli --password \"\(spaced)\" serve"],
            ["sh", "-c", "acme-cli --password \(parts[0] + parts[1])\\ \(parts[2] + parts[3]) serve"],
            ["sh", "-c", "PGPASSWORD=$'\(parts[0])\\'\(parts[1]) \(parts[2])' psql"], ["sh", "-c", "acme-cli --password $\"\(password)\""],
            ["sh", "-c", "mysql -uroot -p'\(parts[0]) \(parts[1])'\"\(parts[2])\" app"], ["sh", "-c", "PGPASSWORD='\(spaced)'\(parts[0]) psql"],
            ["sh", "-c", "cat <<EOF\nit's acme\nEOF\nredis-cli -a \(password) ping"],
            ["sh", "-c", "echo 'a  b' \"c\\\"d\" e\\ f $'g\\'h' && acme-cli --port 8080"],
            ["sh", "-c", "eval 'eval \"PGPASSWORD=\(password) psql\"'"], ["sh", "-c", "echo 🙂 && PGPASSWORD=\(password)🙂 psql"],
            newer("mysql -uroot -p\(password) -e '\"'\"'select 1'\"'\"'"), newer("PGPASSWORD=\(password) psql -h db"),
        ]
        for command in [
            "PGPASSWORD=\(password) psql -h db", "mysql -uroot -p\(password) app", "redis-cli -a \(password) ping",
            "curl -u acme:\(password) https://api.globex.invalid", "docker login -u acme -p \(password) ghcr.io",
            "sshpass -p \(password) ssh acme@globex.test", "PGPASSWORD=\(password) psql -c '\\''select 1'\\''", "PGPASSWORD='\\''\(spaced)'\\'' psql",
        ] {
            cases.append(claude(command))
        }
        SharedAnswers.check("masking", "mask-arguments-scripts", cases.map { SharedAnswers.Case(["words": $0], Secrets.maskArguments($0)) })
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
