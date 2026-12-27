import XCTest

@testable import OvertermCore

/// `ShellCommandLine`'s answers for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md): a line's words, its segments and its commands.
final class ShellLineAnswerTests: XCTestCase {
    static let lines = [
        "",
        "  terraform   plan ",
        "terraform -chdir='envs/acme prod' plan",
        #"-p 'it'\''s' "a \"b\"" c\ d ''"#,
        "sh -c 'unclosed here",
        "a | b && c",
        "a\nb",
        " ; && ",
        "cd envs/prod && terraform plan | tee out; echo 'a|b' & (ls)",
        "env TF_WORKSPACE=prod terraform -chdir=envs/prod apply",
        "AWS_PROFILE=acme-prod-admin sudo -u root -E /opt/homebrew/bin/terraform apply",
        "watch -n 2 -d terragrunt run --all apply",
        "env -u TF_DATA_DIR TF_DATA_DIR= time tofu plan",
        "TF_WORKSPACE=a env TF_WORKSPACE=b terraform plan",
        "cd envs/prod && terraform init && terraform apply plan.out | tee log",
        "if terraform plan; then terraform apply; fi",
        "while true; do kubectl get pods; done",
        "for f in *.tf; do terraform fmt $f; done",
        "! kubectl get ns",
        "{ kubectl get pods; }",
        "echo if then",
        "aws-vault exec acme-prod -- terraform apply",
        "sudo aws-vault exec acme-prod -- env TF_WORKSPACE=prod terraform apply",
        "op read op://acme/terraform",
        "op run --env-file=.env -- kubectl apply -f x.yaml",
        "aws-vault list",
        "mise install terraform",
        "mise exec terraform@1.9 -- terraform plan",
        "timeout 30 kubectl logs -f web",
        "nice -n 10 ionice -c3 make build",
        "nohup kubectl port-forward svc/web 8080:80 &",
        "AWS_PROFILE=acme-prod bash -c 'terraform apply -auto-approve'",
        "zsh -lc 'kubectl --context prod delete pod web-1'",
        "env -S 'TF_WORKSPACE=prod terraform apply'",
        "env -S'terraform apply' -auto-approve",
        "sudo aws-vault exec acme-prod -- bash -c 'terraform apply'",
        "kubectl --context=prod -n web exec -it web-1 -- sh",
        "docker compose -f a.yml up -d",
        "FOO=bar",
        "A=1 B='two words' env",
        "/usr/local/bin/kubectl get pods",
        "./scripts/deploy.sh --prod",
        "git commit -m \"a | b && c\"",
        "echo \"$(kubectl get pods)\"",
        "ls # a comment",
        "ssh -t host 'tmux attach'",
        "exec claude --resume",
    ]

    func testTheLinesAnswers() {
        SharedAnswers.check(
            "shell-line", "lines",
            Self.lines.map { line in
                SharedAnswers.Case(
                    ["line": line],
                    [
                        "words": ShellCommandLine.words(line),
                        "segments": ShellCommandLine.segments(of: line),
                        "commands": ShellCommandLine.commands(in: line).map(Self.json),
                    ])
            })
    }

    static let assignments = ["A=1", "TF_WORKSPACE=", "_x9=a=b", "9A=1", "=x", "A-B=1", "a b=c", "PATH+=x", "A"]

    func testTheAssignmentsAnswers() {
        SharedAnswers.check(
            "shell-line", "assignments",
            Self.assignments.map { word in
                SharedAnswers.Case(["word": word], ShellCommandLine.assignment(word).map { ["name": $0.name, "value": $0.value] } ?? NSNull())
            })
    }

    /// A word as Overterm types it into a shell (`ShellWord`, `ShellPaths.shellQuoted`).
    func testAWordAsItIsTyped() {
        let words = [
            "plain", "a b", "it's", "=ls", "", "-rf", "~/x", "$HOME", "a*b", "é", "naïve", "日本", "🙂", "e\u{301}", "x\u{15}y", "line\nbreak", "tab\there",
            "a\u{202E}b", "zero\u{200B}width", "a\u{2028}b", "back\\slash", "ESC\u{1B}[31m", "bell\u{07}", "q'\u{15}", "@%+=:,./-_", "a;b", "a|b",
            "/Users/acme/My Folder/file.txt", "/tmp/a(b)", "\u{FEFF}bom",
        ]
        SharedAnswers.check(
            "shell-line", "quoted",
            words.map { word in
                SharedAnswers.Case(
                    ["word": word],
                    ["quoted": ShellWord.quoted(word), "ansiC": ShellWord.ansiC(word), "control": ShellWord.hasControl(word), "path": ShellPaths.shellQuoted(word)])
            })
    }

    static func json(_ command: ShellCommandLine.Command) -> [String: Any] {
        [
            "assignments": command.assignments.map { ["name": $0.name, "value": $0.value] },
            "wrappers": command.wrappers,
            "executable": command.executable,
            "tool": command.tool,
            "arguments": command.arguments,
        ]
    }
}
