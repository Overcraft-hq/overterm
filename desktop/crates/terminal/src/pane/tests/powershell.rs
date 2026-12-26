//! What `overterm.ps1` tells the pane, from the real PowerShells there are:
//! Windows' own always, PowerShell 7 where somebody installed it. The profile
//! is the isolated home's, never the person's.

use super::protocols::steps;
use super::told::*;
use super::*;
use ghostty_config::{ShellFeatures, ShellIntegration};
use ghostty_vt::{CommandStep, CursorShape, PromptKind};
use overterm_platform::process::find_program;

fn shells() -> Vec<PathBuf> {
    let environment = std::env::vars_os().collect();
    let found: Vec<_> =
        ["powershell", "pwsh"].iter().filter_map(|name| find_program(name, &environment)).collect();
    assert!(!found.is_empty(), "every Windows has one");
    found
}

/// Its end is what PSReadLine takes every prompt's for, and draws again.
const PROMPT: &str = "function prompt { '$ > ' }\n";

/// PowerShell's own modules and no other. A cmdlet of one that isn't loaded is
/// looked for in all there are, and in a new home nothing is known of any:
/// where there are hundreds, as on GitHub's machines, one unknown command is
/// too long a wait.
pub const MODULES: &str = "$env:PSModulePath = \"$PSHOME\\Modules\"\n";

fn open_with<'a>(
    shell: &std::path::Path,
    profile: &str,
    settings: TerminalSettings,
    cx: &'a mut TestAppContext,
) -> (Shell, &'a mut VisualTestContext) {
    let profile = format!("{MODULES}{profile}");
    let (pane, cx) = open_shell_in(shell.to_str(), &[("profile.ps1", &profile)], settings, cx);
    until(&pane, cx, |pane| prompts(pane, 1));
    (pane, cx)
}

fn shows(pane: &Pane, text: &str, cx: &mut VisualTestContext) {
    until(pane, cx, |pane| pane.text().contains(text));
}

#[gpui::test]
fn powershell_marks_its_prompts_and_commands(cx: &mut TestAppContext) {
    for shell in shells() {
        let (pane, cx) = open_with(&shell, PROMPT, TerminalSettings::default(), cx);
        let (all, _watching) = steps(&pane, cx);
        // What was told of the first prompt may have come before that.
        all.lock().unwrap().push(CommandStep::Input);
        let one = told(&pane, "Start-Sleep -Milliseconds 50; cmd /c exit 7", &all, cx);
        let command = Some("Start-Sleep -Milliseconds 50; cmd /c exit 7".to_owned());
        assert_eq!(one[0], CommandStep::Output { command });
        let (code, ran) = ended(&one).expect("an end");
        assert_eq!(code, 7);
        assert!((Duration::from_millis(25)..Duration::from_secs(10)).contains(&ran), "{ran:?}");
        assert!(one.contains(&CommandStep::Prompt(PromptKind::Primary)), "{one:?}");
        // PowerShell's own idea of it is unchanged.
        told(&pane, "\"was $? $LASTEXITCODE.\"", &all, cx);
        shows(&pane, "\nwas False 7.", cx);
        // An error is not the last program's code, nor is what can't be read.
        for (line, expected) in [
            ("Get-Item nowhere-at-all", 1),
            ("'fine'", 0),
            ("cmd /c exit 9", 9),
            ("nowhere-at-all", 1),
            ("cmd /c exit 9; 'fine'", 0),
        ] {
            let one = told(&pane, line, &all, cx);
            assert_eq!(ended(&one).map(|(code, _)| code), Some(expected), "{line}: {one:?}");
        }
        // What is odd in a command arrives as it was typed.
        let odd = "'a;b%20c' + \"ş日\" # ? \\";
        let one = told(&pane, odd, &all, cx);
        let CommandStep::Output { command } = &one[0] else { panic!("{one:?}") };
        assert_eq!(command.as_deref(), Some(odd));
        // An empty line is no command.
        all.lock().unwrap().clear();
        run(&pane, "", cx);
        until(&pane, cx, |_| all.lock().unwrap().last() == Some(&CommandStep::Input));
        assert_eq!(ended(&all.lock().unwrap()), None);
    }
}

#[gpui::test]
fn powershell_says_its_folder_the_title_and_has_a_bar_at_the_prompt(cx: &mut TestAppContext) {
    for shell in shells() {
        let (pane, cx) = open_with(&shell, PROMPT, TerminalSettings::default(), cx);
        let said = Arc::new(Mutex::new((PathBuf::new(), Vec::new())));
        let telling = Arc::clone(&said);
        let _watching = cx.update(|_, cx| {
            cx.subscribe(&pane, move |_, event, _| {
                let mut told = telling.lock().unwrap();
                match event {
                    PaneEvent::Said(Event::Directory(directory)) => {
                        assert!(directory.host.is_some());
                        told.0.clone_from(&directory.path);
                    }
                    PaneEvent::Title(title) => told.1.push(title.clone()),
                    _ => {}
                }
            })
        });
        let cursor = |pane: &TerminalPane| {
            let cursor = pane.terminal.frame().cursor;
            (cursor.shape, cursor.blinking)
        };
        until(&pane, cx, |pane| cursor(pane) == (CursorShape::Bar, true));
        let name = "a b%20;#ş日";
        run(&pane, &format!("$null = mkdir '{name}'; cd '{name}'"), cx);
        until(&pane, cx, |_| said.lock().unwrap().0.ends_with(name));
        let folder = said.lock().unwrap().0.clone();
        let expected = home(&pane, cx).join(name);
        assert_eq!(folder.canonicalize().unwrap(), expected.canonicalize().unwrap());
        run(&pane, "$null = [Console]::ReadKey()", cx);
        until(&pane, cx, |pane| cursor(pane).0 == CursorShape::Block);
        let title =
            |ends: &str| said.lock().unwrap().1.last().is_some_and(|one| one.ends_with(ends));
        until(&pane, cx, |_| title("[Console]::ReadKey()"));
        pane.update(cx, |pane, cx| pane.type_text("x", cx));
        until(&pane, cx, |_| title(name));
        until(&pane, cx, |pane| cursor(pane).0 == CursorShape::Bar);
        // A folder of the registry's is none a new tab could be opened in.
        run(&pane, "cd HKCU:\\Software", cx);
        until(&pane, cx, |_| title("HKCU:\\Software"));
        assert_eq!(said.lock().unwrap().0, folder);
    }
}

#[gpui::test]
fn what_the_persons_profile_does_works_as_before(cx: &mut TestAppContext) {
    let profile = "Set-StrictMode -Version Latest\n\
                   $ErrorActionPreference = 'Stop'\n\
                   function Write-Error { 'wrong' }\n\
                   $global:Seen = @()\n\
                   function prompt {\n\
                       $global:Seen += $?\n\
                       Write-Host 'top'\n\
                       '$ > '\n\
                       'never shown'\n\
                   }\n";
    for shell in shells() {
        let (pane, cx) = open_with(&shell, profile, TerminalSettings::default(), cx);
        let (all, _watching) = steps(&pane, cx);
        all.lock().unwrap().push(CommandStep::Input);
        told(&pane, "'first'", &all, cx);
        told(&pane, "cmd /c exit 5", &all, cx);
        told(&pane, "\"seen $($Seen[-2..-1]), $($Error.Count) errors.\"", &all, cx);
        shows(&pane, "\nseen True False, 0 errors.", cx);
        told(&pane, "\"$(@(Get-ChildItem Env:OVERTERM_*).Count) of ours.\"", &all, cx);
        shows(&pane, "\n0 of ours.", cx);
        let text = pane.update(cx, |pane, _| pane.text());
        assert!(!text.contains("wrong") && !text.contains("never shown"), "{text}");
        // One around ours, as a tool's script makes it, and one in its place.
        for (set, shown, is_told) in [
            (
                "$old = $function:prompt; function prompt { '$ around ' + (& $old) }",
                "$ around $ >",
                true,
            ),
            // Marked from the one after.
            ("function prompt { '$ another > ' }", "$ another >", false),
        ] {
            all.lock().unwrap().clear();
            run(&pane, set, cx);
            // The whole of the last line: the one that sets it, half drawn,
            // ends as the prompt does.
            until(&pane, cx, |pane| {
                let is_there = match all.lock().unwrap().last() {
                    Some(CommandStep::Input) => is_told,
                    Some(CommandStep::Output { .. }) => !is_told,
                    _ => false,
                };
                is_there && pane.text().trim_end().lines().last() == Some(shown)
            });
            all.lock().unwrap().push(CommandStep::Input);
            told(&pane, "'between'", &all, cx);
            let one = told(&pane, "cmd /c exit 6", &all, cx);
            assert_eq!(ended(&one).map(|(code, _)| code), Some(6), "{set}: {one:?}");
            let begun = one.iter().filter(|step| matches!(step, CommandStep::Prompt(_))).count();
            assert_eq!(begun, 1, "{set}: {one:?}");
        }
        let file = home(&pane, cx).join("profile.ps1");
        assert!(std::fs::read_to_string(file).unwrap().ends_with(profile));
    }
}

/// Where there are hundreds, the first prompt would wait for it.
#[gpui::test]
fn nothing_of_ours_makes_powershell_look_through_the_modules(cx: &mut TestAppContext) {
    let profile = "$global:Looked = [Collections.ArrayList]::new()\n\
                   $ExecutionContext.InvokeCommand.PreCommandLookupAction =\n\
                       { param($name) $null = $global:Looked.Add($name) }\n";
    // A name alone that no command has, or one in a module that need not be
    // loaded yet.
    let far = "$seen = @($Looked) -notlike '*\\*'; \
               $far = $seen | Where-Object { $c = Get-Command $_ -ErrorAction Ignore; -not $c -or \
               $c.CommandType -eq 'Cmdlet' -and $c.ModuleName -ne 'Microsoft.PowerShell.Core' }";
    for shell in shells() {
        let profile = format!("{profile}{PROMPT}");
        let (pane, cx) = open_with(&shell, &profile, TerminalSettings::default(), cx);
        run(&pane, "cmd /c exit 3", cx);
        until(&pane, cx, |pane| prompts(pane, 2));
        run(&pane, far, cx);
        until(&pane, cx, |pane| prompts(pane, 3));
        run(&pane, "\"$($seen.Count -gt 3), far: $far.\"", cx);
        shows(&pane, "\nTrue, far: .", cx);
    }
}

#[gpui::test]
fn powershell_can_be_left_alone(cx: &mut TestAppContext) {
    for shell in shells() {
        for (integration, features) in [
            (ShellIntegration::None, ShellFeatures::default()),
            (ShellIntegration::Detect, ShellFeatures { cursor: false, title: false }),
        ] {
            let marks = integration != ShellIntegration::None;
            let settings = TerminalSettings {
                shell_integration: integration,
                shell_features: features,
                ..TerminalSettings::default()
            };
            let (pane, cx) = open_with(&shell, PROMPT, settings, cx);
            let (all, _watching) = steps(&pane, cx);
            run(&pane, "'do' + 'ne'", cx);
            until(&pane, cx, |pane| pane.text().contains("\ndone") && prompts(pane, 2));
            assert_eq!(!all.lock().unwrap().is_empty(), marks);
            let shape = pane.update(cx, |pane, _| pane.terminal.frame().cursor.shape);
            assert_eq!(shape, CursorShape::Block);
        }
    }
}

/// A program that asked for keys in Kitty's way and died leaves a shell that
/// would get them so.
#[gpui::test]
fn the_keyboard_is_powershells_again_after_a_program_that_died(cx: &mut TestAppContext) {
    for shell in shells() {
        let (pane, cx) = open_with(&shell, PROMPT, TerminalSettings::default(), cx);
        run(&pane, "[Console]::Write(\"$([char]27)[=31u\" + 'as' + 'ked')", cx);
        shows(&pane, "\nasked", cx);
        until(&pane, cx, |pane| pane.modes.kitty_keyboard == 0);
        run(&pane, "'it ' + 'works'", cx);
        shows(&pane, "\nit works", cx);
    }
}

#[gpui::test]
fn a_click_moves_the_cursor_in_powershell(cx: &mut TestAppContext) {
    for shell in shells() {
        let (pane, cx) = open_with(&shell, PROMPT, TerminalSettings::default(), cx);
        run(&pane, "'o' + 'ut'", cx);
        until(&pane, cx, |pane| pane.text().contains("\nout") && prompts(pane, 2));
        pane.update(cx, |pane, cx| pane.type_text("echo abcdef", cx));
        // The text is there a moment before the cursor is back in its place.
        let at = |line: &str, col: u16, cx: &mut VisualTestContext| {
            until(&pane, cx, |pane| {
                let cursor = pane.terminal.frame().cursor.at;
                find(pane, line).is_some_and(|(_, row)| cursor == Some((col, row)))
            });
        };
        at("$ > echo abcdef", 15, cx);
        click_and_type(&pane, "echo abcdef", 7, "1", cx);
        at("$ > echo ab1cdef", 12, cx);
        click_and_type(&pane, "ab1cdef", 5, "2", cx);
        at("$ > echo ab1cd2ef", 15, cx);
        click_and_type(&pane, "ab1cd2ef", 20, "3", cx);
        at("$ > echo ab1cd2ef3", 18, cx);
        // In what was printed before: it stays.
        click_and_type(&pane, "\nout".trim_start(), 1, "4", cx);
        shows(&pane, "$ > echo ab1cd2ef34", cx);
    }
}
