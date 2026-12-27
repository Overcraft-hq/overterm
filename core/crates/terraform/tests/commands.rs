//! What a line or a process would have Terraform do.

use overterm_terraform::command::{Command, command, commands, may_be, of_process};
use proptest::prelude::*;

fn one(line: &str) -> Command {
    let mut all = commands(line);
    assert_eq!(all.len(), 1, "{line}: {all:?}");
    all.remove(0)
}

fn process(line: &str) -> Option<Command> {
    of_process(&line.split(' ').map(str::to_owned).collect::<Vec<_>>())
}

#[test]
fn what_a_line_says() {
    let apply = one("env TF_WORKSPACE=acme-live terraform -chdir=envs/live apply");
    let expected = Command {
        tool: "terraform".into(),
        operation: Some("apply".into()),
        folder: Some("envs/live".into()),
        workspace: Some("acme-live".into()),
        ..Command::default()
    };
    assert_eq!(apply, expected);
    assert!(apply.is_write());
    for (line, said) in [
        ("sudo terraform state rm aws_instance.web", "terraform state rm"),
        ("cd envs/dev && terraform plan -out=x | tee log", "terraform plan"),
        ("aws-vault exec acme-live -- tofu destroy", "tofu destroy"),
        ("bash -c 'terraform workspace delete acme'", "terraform workspace delete"),
        ("terragrunt run --all apply", "terragrunt run --all apply"),
        ("terragrunt run-all destroy", "terragrunt run --all destroy"),
        ("terragrunt apply-all", "terragrunt run --all apply"),
        ("terraform", "terraform"),
        ("terraform -version", "terraform"),
        ("TF_DATA_DIR=/work/acme/data terraform.exe init", "terraform init"),
    ] {
        assert_eq!(one(line).said(), said, "{line}");
    }
    for line in ["echo terraform apply", "git status", "", "terraform-docs md ."] {
        assert_eq!(command(line), None, "{line}");
    }
    let both = commands("terraform plan\r\nterraform apply; tofu output");
    assert!(both.iter().map(Command::is_write).eq([false, true, false]));
}

#[test]
fn a_write_is_never_taken_for_a_read() {
    for line in [
        "terraform apply",
        "terraform -chdir=envs/live destroy",
        "terraform import a.b c",
        "terraform taint a.b",
        "terraform untaint a.b",
        "terraform force-unlock 1234",
        "terraform refresh",
        "terraform test",
        "terraform state mv a.b a.c",
        "terraform state push x",
        "terraform state replace-provider a b",
        "tofu workspace delete acme-old",
        // What `workspace` was called; the CLI takes it still.
        "terraform env delete acme-old",
        "terraform plan -auto-approve",
        "terraform plan --auto-approve=true",
        "terraform init -migrate-state",
        "terraform init -migrate-state=1",
        "terraform init --force-copy",
        "TF_CLI_ARGS_init=-migrate-state terraform init",
        "TF_CLI_ARGS='-lock=false -force-copy' terraform init",
        // Behind Terragrunt's own.
        "terragrunt state rm a.b",
        "terragrunt run state rm a.b",
        "terragrunt run -- apply -auto-approve",
        "terragrunt run --all import a.b c",
        "terragrunt run --graph destroy",
        "terragrunt graph apply",
        "terragrunt stack run apply",
        "terragrunt apply --all",
        "terragrunt --working-dir envs/live apply",
        "terragrunt --terragrunt-working-dir envs/live apply",
        "terragrunt run --all --queue-include-dir plan apply",
        "terragrunt --flag-of-tomorrow envs/live run --all destroy",
        "terragrunt backend delete",
        "terragrunt exec -- terraform apply",
        "terragrunt exec --working-dir x -- sudo tofu state rm a.b",
        // The shell says which, so nobody can.
        "terraform $ACTION",
        "terraform state `cat verb` a.b",
        "terraform \"$@\"",
        "terragrunt $ACTION",
        "terragrunt run --all $ACTION",
        "terragrunt --flag-of-tomorrow $ENV run --all destroy",
        "for at in a b; do terraform -chdir=$at apply; done",
        "terraform >log apply",
        "terraform apply>log",
        "terraform $ACTION>log",
        // Behind what runs it.
        "/usr/bin/time -l terraform apply",
        "eval 'terraform apply'",
        "chamber exec acme -- terraform apply",
        r"find . -name main.tf -execdir terraform apply \;",
        "terraform \\\n  -chdir=envs/live \\\n  apply",
    ] {
        assert!(commands(line).iter().any(Command::is_write), "{line}: {:?}", commands(line));
    }
    for line in [
        "terraform plan",
        "terraform plan -destroy",
        "terraform validate",
        "terraform fmt -check",
        "terraform init",
        "terraform init -migrate-state=false",
        "terraform plan -auto-approve=0",
        "terraform show -json acme.tfplan",
        "terraform -chdir=apply plan",
        "terraform plan -out=apply.tfplan",
        "terraform plan -var apply",
        "terraform workspace select destroy",
        "terraform state list",
        "terraform plan -out=$OUT",
        "terragrunt run --all plan",
        "terragrunt graph-dependencies",
        "terragrunt hcl fmt",
        "terragrunt --working-dir apply plan",
        "terragrunt run --all --config destroy plan",
        "terragrunt exec -- ls apply",
        "terraform",
        // Where the output goes is no word of the command's.
        "terraform plan>out.txt",
        "terraform plan > apply",
        "terraform providers > providers.txt",
        "terraform providers 2>&1",
        "terraform providers >& log",
        "terraform plan 2> >(tee apply)",
        "terraform state list >$OUT",
        "terraform workspace list 2>/dev/null",
        "terragrunt --flag-of-tomorrow $ENV plan",
        "terragrunt find test",
        "terragrunt find --queue-include-dir test",
        "terragrunt scaffold acme destroy",
        "terragrunt stack generate",
        "TF_CLI_ARGS_apply=-auto-approve terraform plan",
        "terraform -help",
    ] {
        assert!(!commands(line).iter().any(Command::is_write), "{line}: {:?}", commands(line));
    }
}

#[test]
fn what_prints_secrets() {
    for line in [
        "terraform output",
        "terraform output -json db_password",
        "terraform show",
        "tofu console",
        "terraform state show a.b",
        "terraform state pull",
        "echo $(terraform state pull)",
        "terragrunt state pull",
        "terragrunt run --all output",
        "terragrunt run-all output",
        "terragrunt output-all",
        "terragrunt stack output",
        "tofu plan -show-sensitive",
    ] {
        assert!(commands(line).iter().any(Command::prints_secrets), "{line}");
    }
    for line in ["terraform plan", "terraform state list", "terraform validate"] {
        assert!(!commands(line).iter().any(Command::prints_secrets), "{line}");
    }
}

#[test]
fn what_may_have_a_lock() {
    for line in [
        "terraform plan",
        "terraform apply saved",
        "tofu console",
        "terraform init -migrate-state",
        "terraform state rm a.b",
        "terraform workspace new live",
        "terraform force-unlock a",
        "terraform $COMMAND",
        "terraform of-tomorrow",
        "terragrunt run --all plan",
        "terragrunt exec -- terraform refresh",
        "make apply",
    ] {
        assert!(command(line).unwrap().may_lock(), "{line}");
    }
    for line in [
        "terraform",
        "terraform -version",
        "terraform validate -json",
        "terraform fmt -check",
        "terraform state list",
        "terraform show -json",
        "terraform workspace select live",
        "terragrunt output",
    ] {
        assert!(!command(line).unwrap().may_lock(), "{line}: {:?}", command(line));
    }
}

#[test]
fn where_it_runs() {
    let folder = |line| one(line).folder;
    assert_eq!(folder("terragrunt --working-dir envs/live plan").as_deref(), Some("envs/live"));
    assert_eq!(folder("terragrunt plan --working-dir=envs/live").as_deref(), Some("envs/live"));
    assert_eq!(folder("TG_WORKING_DIR=envs/live terragrunt plan").as_deref(), Some("envs/live"));
    let line = "terragrunt exec --working-dir envs/live -- terraform plan";
    assert_eq!(folder(line).as_deref(), Some("envs/live"));
    // Terraform refuses it without the sign.
    assert_eq!(folder("terraform -chdir envs/live plan"), None);

    // What the shell has yet to say is no name, and it is said that there was one.
    for line in [
        "TF_WORKSPACE=$ENV terraform plan",
        "terraform -chdir=\"$ROOT/net\" plan",
        "terraform plan -var-file=$ENV.tfvars",
        "terraform plan -var-file=<(sops -d acme.enc)",
        "terraform plan -var-file <(sops -d acme.enc)",
        "TF_CLI_ARGS=$MORE terraform plan",
    ] {
        let plan = one(line);
        assert!(plan.is_unsettled && !plan.is_write(), "{line}");
        assert_eq!((&plan.workspace, &plan.folder), (&None, &None), "{line}");
        assert_eq!(plan.files().count(), 0, "{line}");
    }
    assert!(!one("terraform -chdir=envs/dev plan -var-file=dev.tfvars").is_unsettled);
}

#[test]
fn only_files_are_kept_of_what_it_is_given() {
    let plan =
        one("terraform plan -var-file=live.tfvars -backend-config=backend/live.s3.tfbackend");
    assert!(plan.files().eq(["live.tfvars", "backend/live.s3.tfbackend"]));
    let apply =
        process("terraform apply -var-file acme-live.tfvars --var-file=common.tfvars").unwrap();
    assert_eq!(apply.operation.as_deref(), Some("apply"), "a flag's value is no operation");
    assert_eq!(apply.var_files, ["acme-live.tfvars", "common.tfvars"]);

    for line in [
        "terraform init -backend-config=password=acme-SECRET -backend-config live.hcl",
        "terraform init -backend-config token=acme-SECRET -backend-config=live.hcl",
        // A letter of its own for whoever reads by what is seen as one.
        "terraform init -backend-config=token=\u{301}SECRET -backend-config=live.hcl",
        "AWS_SECRET_ACCESS_KEY=SECRET terraform init -backend-config=live.hcl -var a=SECRET",
        "TF_CLI_ARGS_init='-backend-config=token=SECRET -backend-config=live.hcl' terraform init",
    ] {
        let init = one(line);
        assert_eq!(init.backend_files, ["live.hcl"], "{line}");
        assert!(!format!("{init:?}").contains("SECRET"), "{init:?}");
    }
    for line in ["make TOKEN=SECRET apply", "./deploy-live.sh SECRET", "make -j 4 -C SECRET apply"]
    {
        assert!(!format!("{:?}", command(line).unwrap()).contains("SECRET"), "{line}");
    }
}

#[test]
fn what_probably_runs_it() {
    let make = command("make -C envs/live apply").unwrap();
    assert!(make.is_probable && make.is_write());
    assert_eq!(make.said(), "make apply");
    assert!(command("./deploy-live.sh").unwrap().is_probable);
    assert!(command("deploy.ps1 destroy").unwrap().is_write());
    for line in ["just --set token acme-hunter2 apply", "task -d envs/live apply>log"] {
        assert_eq!(command(line).unwrap().operation.as_deref(), Some("apply"), "{line}");
    }
    assert!(!command("make $TARGET").unwrap().is_write());
    let short = command("tf -chdir=envs/dev state rm a.b").unwrap();
    assert!(short.is_probable && short.is_write());
    assert_eq!(short.folder.as_deref(), Some("envs/dev"));
    // What surely does comes first, and is all there is to `commands`.
    assert_eq!(command("make lint; terraform plan").unwrap().tool, "terraform");
    assert_eq!(commands("make apply"), []);
    assert_eq!(command("./build.sh apply"), None);
}

#[test]
fn what_a_process_says() {
    let said = |line| process(line).map(|command| command.said());
    let apply = Some("terraform apply".to_owned());
    assert_eq!(said("/opt/homebrew/bin/terraform apply -input=false"), apply);
    assert_eq!(said("/bin/bash -p /work/acme/bin/terraform apply"), apply, "a version manager");
    assert_eq!(said("bash +O extglob /work/acme/bin/terraform apply"), apply);
    assert_eq!(said(r"C:\tools\Terraform.exe apply -input=false"), apply, "as Windows starts it");
    assert_eq!(said(r"C:\Git\bin\bash.exe C:\mise\shims\terraform apply"), apply);
    assert!(may_be("terraform.exe") && may_be("tofu") && may_be("zsh"));
    assert!(!may_be("terraform-provider-acme_v5") && !may_be("vim") && !may_be(""));
    assert_eq!(said("bash -eu -o pipefail +x /work/acme/bin/terraform apply"), apply);
    for line in [
        "bash -o",
        "bash -o terraform",
        "/bin/bash /work/acme/build.sh",
        "/usr/bin/git status",
        "/bin/bash",
        "",
        "sh -c x",
    ] {
        assert_eq!(said(line), None, "{line}");
    }
    assert_eq!(of_process(&[]), None);
    // It has been through a shell: this is a folder of that name.
    let named = of_process(&["terraform", "-chdir=a b", "plan"].map(str::to_owned)).unwrap();
    assert_eq!(named.folder.as_deref(), Some("a b"));
}

#[test]
fn a_long_line_is_read_in_time() {
    let started = std::time::Instant::now();
    for part in [
        "terraform apply;",
        "terragrunt exec -- ",
        "terragrunt run ",
        "-var-file=a ",
        "run-all ",
        "TF_CLI_ARGS=-a ",
    ] {
        for before in ["", "terragrunt ", "terraform "] {
            commands(&(before.to_owned() + &part.repeat((256 << 10) / part.len())));
        }
    }
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}

proptest! {
    #[test]
    fn nothing_stops_it(line in "(terraform|terragrunt|tf|make|bash|exec|run|graph|-c|--|--all|-var-file|-chdir=|apply|state|[ a='\"$`;|&\\\\\u{301}é\n])*") {
        commands(&line);
        command(&line);
        of_process(&line.split(' ').map(str::to_owned).collect::<Vec<_>>());
    }

    /// Whatever else is on its line, an apply is one.
    #[test]
    fn an_apply_is_found(before in "[a-z0-9 é\u{301}]*", after in "( -[a-z]{1,8}(=[a-z0-9é\u{301}]*)?)*") {
        let line = format!("echo \"{before}\"; terraform apply{after}");
        prop_assert!(commands(&line).iter().any(Command::is_write), "{}", line);
    }
}
