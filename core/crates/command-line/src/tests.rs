//! Swift's cases (`ShellCommandLineTests`), with the same answers.

use super::*;

fn first(line: &str) -> Command {
    commands(line).into_iter().next().unwrap_or_else(|| panic!("no command in {line}"))
}

fn tools(line: &str) -> Vec<String> {
    commands(line).into_iter().map(|it| it.tool).collect()
}

fn owned(words: &[&str]) -> Vec<String> {
    words.iter().map(|&it| it.into()).collect()
}

fn set(name: &str, value: &str) -> Assignment {
    Assignment { name: name.into(), value: value.into() }
}

#[test]
fn words_are_the_shells_with_their_quotes_off() {
    assert_eq!(words("  terraform   plan "), ["terraform", "plan"]);
    assert_eq!(
        words("terraform -chdir='envs/acme prod' plan"),
        ["terraform", "-chdir=envs/acme prod", "plan"]
    );
    assert_eq!(words(r#"-p 'it'\''s' "a \"b\"" c\ d ''"#), ["-p", "it's", "a \"b\"", "c d", ""]);
    assert_eq!(words("sh -c 'unclosed here"), ["sh", "-c", "unclosed here"]);
    assert_eq!(words("a | b && c"), ["a", "|", "b", "&&", "c"], "operators, not split at");
    assert_eq!(words("a\nb"), ["a", "b"]);
    assert_eq!(words("a\r\nb"), ["a", "b"]);
}

#[test]
fn segments_split_at_operators_outside_quotes() {
    let expected: Vec<Vec<&str>> = vec![
        vec!["cd", "envs/prod"],
        vec!["terraform", "plan"],
        vec!["tee", "out"],
        vec!["echo", "a|b"],
        vec!["ls"],
    ];
    assert_eq!(segments("cd envs/prod && terraform plan | tee out; echo 'a|b' & (ls)"), expected);
    assert_eq!(segments("a\nb"), [["a"], ["b"]]);
    assert!(segments(" ; && ").is_empty());
}

#[test]
fn the_command_is_found_behind_assignments_and_wrappers() {
    let command =
        command(&words("env TF_WORKSPACE=prod terraform -chdir=envs/prod apply")).unwrap();
    assert_eq!(command.tool, "terraform");
    assert_eq!(command.wrappers, ["env"]);
    assert_eq!(command.assigned("TF_WORKSPACE"), Some("prod"));
    assert_eq!(command.arguments, ["-chdir=envs/prod", "apply"]);

    let sudo = first("AWS_PROFILE=acme sudo -u root -E /opt/homebrew/bin/terraform apply");
    assert_eq!(sudo.executable, "/opt/homebrew/bin/terraform");
    assert_eq!(sudo.tool, "terraform");
    assert_eq!(sudo.wrappers, ["sudo"]);
    assert_eq!(sudo.assignments, [set("AWS_PROFILE", "acme")]);

    let watched = first("watch -n 2 -d terragrunt run --all apply");
    assert_eq!(watched.tool, "terragrunt");
    assert_eq!(watched.arguments, ["run", "--all", "apply"]);

    let unset = first("env -u TF_DATA_DIR TF_DATA_DIR= time tofu plan");
    assert_eq!(unset.wrappers, ["env", "time"]);
    assert_eq!(unset.assigned("TF_DATA_DIR"), Some(""));
    assert_eq!(unset.tool, "tofu");
}

#[test]
fn the_last_assignment_is_the_one_the_command_sees() {
    let command = first("TF_WORKSPACE=a env TF_WORKSPACE=b terraform plan");
    assert_eq!(command.assigned("TF_WORKSPACE"), Some("b"));
    assert_eq!(command.assigned("AWS_PROFILE"), None);
}

#[test]
fn every_command_of_a_line_in_order() {
    assert_eq!(
        tools("cd envs/prod && terraform init && terraform apply plan.out | tee log"),
        ["cd", "terraform", "terraform", "tee"]
    );
}

#[test]
fn no_command_where_there_is_none() {
    assert_eq!(command(&[]), None);
    assert_eq!(command(&owned(&["FOO=1", "BAR=2"])), None);
    assert_eq!(command(&owned(&["sudo", "-u", "root"])), None);
    let odd = command(&owned(&["-x"])).unwrap();
    assert_eq!(odd.tool, "-x", "an option with no wrapper before it is the command");
    assert_eq!(assignment("=x"), None);
    assert_eq!(assignment("A-B=x"), None);
    assert_eq!(assignment("TF_VAR_acme=a=b"), Some(set("TF_VAR_acme", "a=b")));
}

#[test]
fn reserved_words_are_skipped() {
    assert_eq!(tools("if terraform plan; then terraform apply; fi"), ["terraform", "terraform"]);
    let last = commands("if terraform plan; then terraform apply; fi").pop().unwrap();
    assert_eq!(last.arguments, ["apply"]);
    assert_eq!(tools("{ terraform apply; }"), ["terraform"]);
    assert_eq!(tools("! terraform apply"), ["terraform"]);
    assert_eq!(tools("for d in envs/*; do terraform -chdir=$d apply; done"), ["terraform"]);
    assert_eq!(tools("while true; do terraform apply; done"), ["true", "terraform"]);
    assert_eq!(
        tools("if ! terraform plan; then echo no; else terraform apply; fi"),
        ["terraform", "echo", "terraform"]
    );
    assert_eq!(tools("case $ENV in prod) terraform apply;; esac"), ["terraform"]);
    assert_eq!(tools("[[ -f plan.out ]] && terraform apply plan.out"), ["terraform"]);
    assert_eq!(first("echo if then").arguments, ["if", "then"], "only at the command's place");
}

#[test]
fn credential_and_exec_wrappers_are_followed() {
    let vault = first("aws-vault exec acme -- terraform apply");
    assert_eq!(vault.tool, "terraform");
    assert_eq!(vault.wrappers, ["aws-vault"]);
    assert_eq!(vault.arguments, ["apply"]);
    for line in [
        "aws-vault exec acme terraform apply",
        "aws-vault exec --duration 1h acme -- terraform apply",
        "aws-vault --backend=file exec acme -- terraform apply",
        "op run --env-file .env -- terraform apply",
        "op run -- terraform apply",
        "doppler run -p acme -c prd -- terraform apply",
        "mise exec -- terraform apply",
        "mise x terraform@1.9 -- terraform apply",
        "direnv exec . terraform apply",
        "timeout 600 terraform apply",
        "timeout -s KILL 10m terraform apply",
        "nice -n 10 terraform apply",
        "doas -u root terraform apply",
        "xargs -n 1 terraform apply",
        "asdf exec terraform apply",
        "sudo aws-vault exec acme -- env TF_WORKSPACE=prod terraform apply",
    ] {
        let command = first(line);
        assert_eq!(command.tool, "terraform", "{line}");
        assert_eq!(command.arguments, ["apply"], "{line}");
    }
    let all = first("sudo aws-vault exec acme -- env TF_WORKSPACE=prod terraform apply");
    assert_eq!(all.wrappers, ["sudo", "aws-vault", "env"]);
    // Another subcommand: the wrapper's word is the command.
    assert_eq!(first("op read op://acme/terraform").tool, "op");
    assert_eq!(first("aws-vault list").tool, "aws-vault");
    assert_eq!(first("mise install terraform").tool, "mise");
    assert_eq!(command(&owned(&["aws-vault", "exec", "acme"])), None);
}

#[test]
fn commands_inside_strings_are_read() {
    let bash = first("AWS_PROFILE=acme bash -c 'terraform apply -auto-approve'");
    assert_eq!(bash.tool, "terraform");
    assert_eq!(bash.arguments, ["apply", "-auto-approve"]);
    assert_eq!(bash.wrappers, ["bash"]);
    assert_eq!(bash.assigned("AWS_PROFILE"), Some("acme"));
    assert_eq!(tools("sh -c 'cd envs/prod && terraform apply'"), ["cd", "terraform"]);
    assert_eq!(tools("zsh -lc \"terraform apply\""), ["terraform"]);
    assert_eq!(tools("bash -o pipefail -c 'terraform plan | tee log'"), ["terraform", "tee"]);
    assert_eq!(tools("bash deploy.sh"), ["bash"]);
    assert_eq!(tools("bash"), ["bash"]);

    let split = first("env -S 'TF_WORKSPACE=prod terraform apply'");
    assert_eq!(split.tool, "terraform");
    assert_eq!(split.arguments, ["apply"]);
    assert_eq!(split.assigned("TF_WORKSPACE"), Some("prod"));
    assert_eq!(tools("env --split-string='terraform apply' -auto-approve"), ["terraform"]);
    let attached = first("env -S'terraform apply' -auto-approve");
    assert_eq!(attached.arguments, ["apply", "-auto-approve"]);

    assert_eq!(tools("doppler run --command 'terraform apply'"), ["terraform"]);
    assert_eq!(tools("mise exec -c 'terraform apply'"), ["terraform"]);
    assert_eq!(tools("watch 'terraform plan'"), ["terraform"]);
    assert_eq!(tools("aws-vault exec acme -- bash -c \"env -S 'terraform apply'\""), ["terraform"]);
    let nested = first("sudo aws-vault exec acme -- bash -c 'terraform apply'");
    assert_eq!(nested.wrappers, ["sudo", "aws-vault", "bash"]);
}

#[test]
fn strings_inside_strings_are_read_only_so_deep() {
    let mut line = String::from("terraform apply");
    for _ in 0..10 {
        line = format!("bash -c '{}'", line.replace('\'', r"'\''"));
    }
    assert_eq!(tools(&line), Vec::<String>::new());
}

fn lines(commands: Vec<Command>) -> Vec<String> {
    let words = |it: Command| [vec![it.tool], it.arguments].concat().join(" ");
    commands.into_iter().map(words).collect()
}

/// A shell reads bytes: an accent after a quote or a separator is the next word's.
#[test]
fn a_mark_swallows_no_quote_and_no_separator() {
    for line in ["echo \"\u{301}a\"; terraform apply", "echo '\u{301}a'; terraform apply"] {
        assert_eq!(lines(commands(line)), ["echo \u{301}a", "terraform apply"]);
    }
    assert_eq!(
        lines(commands("terraform plan;\u{301} terraform apply")),
        ["terraform plan", "\u{301} terraform apply"],
        "a command of that name"
    );
    assert_eq!(assignment("TOKEN=\u{301}acme"), Some(set("TOKEN", "\u{301}acme")));
}

#[test]
fn a_line_goes_on_after_a_backslash() {
    let line = "terraform \\\n  -chdir=envs/prod \\\n  app\\\nly";
    assert_eq!(first(line).arguments, ["-chdir=envs/prod", "apply"]);
    assert_eq!(words("a \"b\\\nc\" d\\"), ["a", "bc", "d"]);
}

#[test]
fn a_wrapper_by_its_path() {
    for line in [
        "/usr/bin/env terraform apply",
        "/usr/bin/sudo -u root terraform apply",
        "/usr/bin/time -l terraform apply",
        "/opt/acme/bin/aws-vault exec acme -- terraform apply",
    ] {
        assert_eq!(lines(commands(line)), ["terraform apply"], "{line}");
    }
    assert_eq!(first("/usr/bin/env kubectl get pods").wrappers, ["env"]);
}

#[test]
fn what_else_runs_a_command() {
    let read = |line| lines(commands(line));
    assert_eq!(read("eval 'cd envs/prod && terraform apply'"), ["cd envs/prod", "terraform apply"]);
    assert_eq!(read("eval \"$(direnv hook zsh)\""), ["direnv hook zsh"], "none is named $");
    assert_eq!(read("eval $(terraform output)"), ["terraform output"]);
    assert_eq!(read("chamber exec acme net -- terraform apply"), ["terraform apply"]);
    assert_eq!(read("chamber list acme"), ["chamber list acme"]);
    assert_eq!(read("find . -name '*.tf'"), ["find . -name *.tf"]);
    let line = r"find . -execdir terraform fmt \; -exec terraform apply {} + -print";
    assert_eq!(read(line)[1..], ["terraform fmt", "terraform apply {}"]);
    let line = r"sudo find . -exec sh -c 'cd {} && terraform apply' \;";
    assert_eq!(read(line)[1..], ["cd {}", "terraform apply"]);
    assert_eq!(commands(line)[2].wrappers, ["sudo", "find", "sh"]);
    for line in ["find . -exec", r"find . -exec \;", "find -exec find -exec find"] {
        assert_eq!(first(line).tool, "find", "{line}");
    }
}

/// zsh's `INTERACTIVE_COMMENTS` is off: what follows a `#` at its prompt runs.
#[test]
fn a_comment_is_one_only_where_a_shell_reads_it() {
    let line = "terraform plan # ; terraform apply";
    assert_eq!(lines(commands(line)), ["terraform plan #", "terraform apply"]);
    assert_eq!(lines(commands_in_script(line)), ["terraform plan"]);
    assert_eq!(lines(commands(&format!("bash -c '{line}'"))), ["terraform plan"]);
    let same = lines(commands(&format!("eval '{line}'")));
    assert_eq!(same, ["terraform plan #", "terraform apply"], "eval's is this shell's");
    let script = "# Apply it.\nterraform plan a#b '#c' # ; ls\nterraform apply";
    assert_eq!(lines(commands_in_script(script)), ["terraform plan a#b #c", "terraform apply"]);
}

#[test]
fn a_windows_program_is_its_name() {
    assert_eq!(first("node.exe server.js").tool, "node");
    assert_eq!(first("C:/tools/Git.EXE status").tool, "Git");
    assert_eq!(first(".exe").tool, ".exe");
    assert_eq!(first("ünü").tool, "ünü");
}
