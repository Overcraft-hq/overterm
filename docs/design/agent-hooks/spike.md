# Agents' own hooks as a signal: the spike (ERA-G2)

Overcraft-hq/issue-tracker#28 asked for a spike before ERA-G2 (#72): can
each agent CLI take a hook for one launch only, without replacing the
user's own hooks, and how does the hook reach Overterm? Decision D-24
(#56) put full support on Claude Code and Codex and made (c), the hooks,
this spike. What follows was checked on 2026-12-05.

## Claude Code — sound, built

Checked by running Claude Code 2.1.322 itself, with nothing of the
user's: `CLAUDE_CONFIG_DIR` and `HOME` were scratch folders, and the API
was a fake Messages server on 127.0.0.1 (`ANTHROPIC_BASE_URL`, a fake key
approved in the scratch config), so nothing reached Anthropic and
nothing of `~/.claude` was read or written.

- **One launch:** `claude --settings <file-or-json>` loads extra settings
  for that run.
- **Merged, not replaced:** a `SessionStart` hook in the scratch
  "user" `settings.json` and another in the `--settings` file both fired
  on one launch. The user's hooks keep running beside Overterm's.
- **Events and payloads** (JSON on the hook's stdin; every event has
  `session_id`, `transcript_path`, `cwd`, `hook_event_name`, and most
  have `permission_mode`):
  - `UserPromptSubmit`: `prompt`. The turn begins.
  - `PreToolUse`: `tool_name`, `tool_input`, `tool_use_id`. A tool is
    about to run, either allowed outright or just approved.
  - `PermissionRequest`: `tool_name`, `tool_input`,
    `permission_suggestions`. Fires as the permission dialog opens,
    including under `-p`.
  - `Notification`: `message` and `notification_type`
    (`permission_prompt` was seen; `idle_prompt` and `elicitation_dialog`
    are documented). Fired in the interactive run as the dialog showed.
  - `Stop`: `stop_hook_active` and `last_assistant_message`. The turn
    ended.
- **`"async": true`** hooks run in the background (checked
  interactively): they never hold the agent up and can decide nothing.
  This matters because a `PermissionRequest` or `PreToolUse` hook's
  stdout and exit code are decisions, and exit 2 blocks the tool.
- **How it reaches Overterm:** the bridge (`BrowserBridge`) already
  listens on 127.0.0.1 with a path and a token per pane. It now also
  serves `POST /hook/<pane>`, with the same token check, the address in
  the pane's `OVERTERM_HOOK_URL`, and listens while `agents.hooks` is on
  even when no tool group is. The hook's command is one fixed line of
  Overterm's (`AgentHooks.command`), never built from anything in a
  repository. The hook's JSON moves to fd 3. curl reads its config (the
  `Authorization` header, whose token is expanded by `printf`, a shell
  builtin) on stdin, so the token never appears in an argument or a file
  (#104 rule 1). The command always exits 0.
- **Interaction found:** the user's own `--settings` in Settings ▸ Agents'
  arguments would be a second `--settings` flag. Which of the two Claude
  Code keeps was not checked.
- **Not covered:** a `disableAllHooks` in the user's or a project's
  settings turns Overterm's hooks off too. That is the user's call, and
  screen reading still covers it.

## Codex — not built: the per-launch way isn't sound yet

Read from Codex's own source and docs (codex-rs; learn.chatgpt.com/docs/hooks).
Codex isn't installed here, so none of this was run.

- `notify` (argv, one JSON argument, `agent-turn-complete` only) is
  passed per launch with `-c notify=[...]`, but that **replaces** the
  user's own `notify`. Codex merges tables in config and inserts other
  values whole.
- Codex now has lifecycle hooks (`PreToolUse`, `PermissionRequest`,
  `UserPromptSubmit`, `Stop` and others, JSON on stdin) that merge across
  sources. A `-c hooks.…` override is a source of its own
  ("SessionFlags"). Such hooks are **unmanaged and must be trusted**
  first, though: either a saved trust hash, or
  `--dangerously-bypass-hook-trust`, which lifts trust for *every* hook in
  that run, the repository's included. Neither is acceptable to set for
  the user. Codex keeps its OSC 9 and the screen check.

## Gemini CLI — probably sound, not built

From its source (`settingsSchema.ts`): every `hooks.<Event>` array is
merged by concatenation, and the system-defaults layer
(`GEMINI_CLI_SYSTEM_DEFAULTS_PATH`, the file Overterm already writes for
one launch) comes before the user's. Events: `BeforeTool`, `AfterAgent`,
`BeforeAgent`, and `Notification` (`ToolPermission`), JSON on stdin.
Gemini CLI isn't installed here, so this wasn't run. It is the next
candidate. The real system-defaults file caveat still applies: where one
exists, Overterm writes none.

## opencode, pi — not built

- **opencode:** plugins are in-process JS, and `OPENCODE_CONFIG_CONTENT`
  can name one. Whether that layer's `plugin` array is concatenated with
  the user's, and whether opencode's v2 asks the user to approve a plugin
  named only there, is unclear from its docs.
- **pi:** `-e` extensions add to the user's (documented), and Overterm
  already loads one (`pi-notify.ts`). Its `tool_call`, `input` and
  `agent_end` events could post the same way. pi has no permission prompt,
  so the only news it can send is turn start and turn end. This is a
  small follow-up.

## What was built (ERA-G2, first version)

Claude Code only:

- `AgentHooks` (pure, in `OvertermCore`): the settings file, the command
  line, events parsed from the payloads above, a tool's detail masked
  through `Secrets`.
- `AgentHookPane`: a pane's phase (working, asking, idle) as its hooks
  last said it.
- `TabActivity.hookAsked` / `hookAnswered`.
- The Inbox card's `hookTool` line.
- The window's `agentHookPanes`, plus `agentHookChanged`, which the
  prompt queue (ERA-N4) and Ask Agent's send (ERA-U7) build on.

Reading the screen stays as the fallback for every other agent, and for
any pane whose hooks have said nothing.
