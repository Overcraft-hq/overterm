# Shared answers

How the Rust app is shown to answer as the Swift one does: a Swift test writes
its inputs and Overterm's answers to a file, and a Rust test asks the new code
the same questions from the same file. When `main` changes an answer, the file
changes in that pull request, and when `main` comes into `rust`, the Rust test
fails until Rust answers the same — so a fix in Swift is not forgotten in Rust.

| Path | What |
|---|---|
| `Tests/Answers/<area>/<name>.jsonl` | the answers: a line a case, `{"answer":…,"input":…}`, keys sorted, written by Swift |
| `Tests/Answers/<area>/<name>.differs.jsonl` | answers Rust gives on purpose that Swift doesn't: `{"input":…,"rust":…,"why":"…"}`, written by hand |
| `Tests/OvertermTests/Answers/` | `SharedAnswers` (the writer) and each area's Swift test |
| `core/crates/answers` | `overterm-answers` (the reader), and the Rust tests of the areas whose crate exists |

## The areas

| Area | Swift | Rust | Files |
|---|---|---|---|
| `shell-line` | `ShellCommandLine`, `ShellWord`, `ShellPaths.shellQuoted` | `overterm-command-line` | `lines`, `assignments`, `quoted` |
| `masking` | `Secrets`, `GitRemoteURL`'s userinfo — one rule with the Rust side, no difference written | `overterm-masking`, every file | `scrub`, `secret-names`, `url-without-userinfo`, `text-without-userinfo`, `mask-url`, `mask-tokens`, `mask-arguments`, `mask-arguments-scripts` |
| `bridge` | `BrowserMCP`, `BrowserBridge`, `MCPArgumentAliases`, `MCPAsker`, `AgentToolGate`, `MCPApprovals` | `overterm-bridge`; `tools` is for each feature's test too | `tools`, `offered`, `aliases`, `route`, `addresses`, `protocol`, `initialize`, `event`, `asker`, `acting-question`, `no-yes` |
| `kubernetes` | `KubeMarkedHealth` (Argo CD's health rules), `KubePodSummary`, `KubeDeploymentHint`, `KubeStatusTone`, `KubernetesPageModel.isWrong`, `KubeHealth.cutAtManifest`, `KubeHealth.cellCutAtManifest`; what a Prometheus is asked: `KubePromQL`, `KubePromProfile`, `KubeTabQueries`, `KubeClusterCharts`, `KubePodShares`, `KubeSavedQueries`, `KubeMetricsSpan`, `KubePrometheusService` | `overterm-kube-gitops`: `health-row` (a row that doesn't say how its object is, is nothing in Rust and a sentence in Swift), `health-pod`, `health-replica-set`, `health-object`; `overterm-kube-rows`: `row-status`, `manifest-message`, `manifest-cell`; `overterm-kube-prometheus`: the `prometheus-` ones, each query character for character, taken apart where it is a union (its test says what else is called otherwise). An overview's steps are fed to it, for they are a page's in Rust, and `KubeSizing`'s queries aren't there yet | those seven, and `prometheus-profile`, `-probe`, `-page` (differs: a page without usage names no source of it), `-ranking`, `-cluster`, `-volumes`, `-shares`, `-saved`, `-span`, `-service`, `-path` |
| `tasks` | `TaskRecord`, `TaskRecords`, `TaskArchive`, `TaskBoard`, `TaskSetup`, `TaskPorts`, `TaskPortBlock`, `TaskPreset` | `overterm-tasks` | `record`, `around`, `archive`, `archive-message`, `place`, `steps`, `board`, `paths`, `path-problem`, `variables`, `arguments-line`, `filled`, `run-title`, `setup`, `block`, `free-ports`, `preset`, `preset-name` (what can't be read stays, and an archived task keeps its row beside another in its folder: `record`, `steps` and `board` differ) |
| `checkpoints` | `Checkpoint`, `CheckpointCap` | `overterm-checkpoints` | `read`, `message`, `place`, `first-choice`, `label`, `expired`, `refusal`, `size` |
| `git` | `GitStatus`, `UnifiedDiff`, `Worktree`, `CommitLog`, `Refs`, `Stashes`, `GitRemoteURL`, `GraphLayout`; Overgit's `CommitShow`, `CommitDetail`, `LineBlame`, `CommitSearch` (accents aside as `.diacriticInsensitive`), `BranchLog`, `GitInProgress`, `BranchTracking`, `OvergitCommand.split`, `OvergitRewrite`, `BranchTree`, `CheckOutRows`, `DiffPatch` (a hunk's patch, picked lines), `WorktreeStatus`, `WorktreeAttention`, `GitFailure`, `PushRemote`, `ContainerWorktrees`, `OvergitHistoryEdit`, `OvergitUndo`, `ReflogEntry`; a merge's conflicts: `MergeConflict` (by status's XY), `ConflictMarkers`, `MergeConflictList`, `ConflictProgress`, `ConflictBrief`, `WorktreeConflicts`, `WorktreeConflict`, `ConflictSides` (over `overterm_text::MergeConflict`, ranges in UTF-16 for the comparison) | `overterm-git` (and `masking`'s two address files, exactly) | `status-porcelain`, `name-status`, `numstat`, `unified-diff`, `hunk-starts`, `worktrees`, `commit-log`, `decorations`, `branches`, `track`, `tags`, `remotes`, `stashes`, `remote-address`, `graph`, `commit-show`, `commit-detail`, `line-blame`, `blame-arguments`, `blame-said`, `ago`, `history-query`, `commit-search`, `commit-search-matches`, `branch-log`, `branch-log-arguments`, `in-progress`, `in-progress-read`, `tracking`, `split-remote-branch`, `rewrite-question`, `rewrite-arguments`, `merge-conflict`, `conflict-markers`, `conflict-list`, `conflict-progress`, `merge-tree`, `merge-tree-version`, `merge-tree-pairs`, `merge-tree-key`, `merge-tree-arguments`, `worktree-conflict`, `diff-patch`, `diff-patch-subset`, `worktree-*`, `failure*`, `branch-tree` (with its words, checked by `overterm-github`), `branch-tree-matching`, `check-out-rows`, `push-remote-*`, `container-worktrees`, `history-edit*`, `undo`, `undo-what`, `reflog`, `conflict-sides`, `conflict-side-title` |
| `github` | `PullRequestSummary`, `CheckSummary`, `Check`, `PullRequestDetail`, `ReviewThread`, `GH` (gh's JSON as `JSONDecoder` reads it; dates as `ISO8601DateFormatter`), `CIFailure`, `CILog`, `GitHub.message`; the inbox: `PullRequestInbox`, `PullRequestInboxRow`, `PullRequestInboxSeen`; `GitRowSpeech`, `GitAgentText` (through `AgentText.scrub`); `StackConfig`, `StackAncestry`, `BranchStacks`, `RestackPlan`, `RestackRefusal`, `RestackQuestion`, `RestackOutcome`, `StackText`, `StackPush`, `StackRetarget`, `MergedWorktrees`, `PullRequestWrite`, `PullRequestDraft`, `MarkdownBlock` | `overterm-github` | `pull-request-list` (differs: a trailing comma, which isn't JSON), `by-branch`, `grouped`, `merged`, `asks`, `rollup-item`, `actions-job`, `detail`, `review-threads`, `ci-change`, `ci-log`, `ci-log-arguments`, `gh-message`, `inbox-scope`, `inbox-names`, `inbox`, `inbox-seen`, `row-speech-*`, `agent-*`, `stack-*`, `stacks`, `restack-*`, `merged-worktrees`, `merged-refs`, `merged-by-pull-request`, `pull-request-write`, `merge-methods`, `draft*`, `markdown` |
| `http` | `HTTPResponse` | `overterm-net` | `header`, `error-message` |
| `agents` | `AgentPrompt`, `AgentScreenCheck`, `InboxModel`'s reply | `overterm-agents` (its own test, `tests/answers.rs`) | `questions`, `dialogs`, `presses`, `replies` |
| `cli` | `OvertermCLI` (against a bridge of the test's own) | `overterm-cli` | `runs` |
| `api` | `BruFile`, its request extension | `overterm-api` | `bru-read`, `bru-edit`, `bru-request`, `bru-request-edit`, `bru-new`; `APIVariables`, `APIRequestPlan`: `variables`, `variables-map`, `plan-pieces`, `plan`; `CurlParser`, `HTTPFileImporter`, the JSON importers write again: `curl` (differs: a value holding `\r\n`), `curl-words`, `http-file`, `import-pieces`; `PostmanImporter`: `postman` (differs: an array value), `postman-scripts`; `OpenAPIImporter` (JSON documents): `openapi`; `GraphQLSchema`: `graphql-schema`, `graphql-query`, `graphql-complete`; `Protobuf`: `protobuf-descriptors`, `protobuf-encode` (bytes only where every object has one key: Swift writes a dictionary's order), `protobuf-decode`, `protobuf-pieces`; `BruExample`: `example-read`, `example-write`; `APIMock`: `mock-routes`, `mock-answer` (differs: `Prefer` split on commas and semicolons together); `BrunoCollection`, `APIItem`, `DotEnv`, `BrunoClientCertificate`: `collection`, `collection-find`, `collection-pieces`; `MCPServerConfig`, `TOMLLine`, `MCPAddedServers`: `mcp-discover`, `mcp-pieces`, `mcp-added` (differs: an empty value is no secret); `MCPAuthChallenge`, `MCPOAuthServerMetadata`, `MCPOAuth`, `MCPOAuthStore`: `mcp-oauth-discovery`, `mcp-oauth-sign-in`, `mcp-oauth-store` (what is kept compared as JSON: Swift writes its keys in a dictionary's order); `YAMLReader` (Rust reads with saphyr): `yaml` (differs: an alias to no anchor, `|+`'s last blank line), `yaml-openapi`; `APIResponse`, `APIEventParser`, `APIClient.Options`/`TrustLedger`: `response`, `event-stream`, `trust` (`formatSize` follows the locale, unrecorded); `APIScriptRuntime` over `APIScriptPrelude` (Rust: `overterm-api-script`, Boa): `script` (an error the engine words itself compared as such); `APIExecution`: `execution-raw`, `execution-apply`; a session's `HTTPCookieStorage`: `cookies`; `APIRunner`: `runner`; `WebSocketPlan`: `websocket-plan`; `GRPCPlan`, `GRPCClientIdentity.source`: `grpc-plan`; `APIDiscovery`: `discovery-files`, `discovery-titles`; `APIMCP`: `agent-redact`, `agent-masking`, `agent-grpc-report` (its tools: `bridge/tools`); `APIHistoryEntry`: `history-comparable`; `GRPCConnection`, `GRPCFrameReader`: `grpc-frame`, `grpc-read`, `grpc-status`, `grpc-status-names`, `grpc-endpoint` (differs: a port past 16 bits); `MCPClient`: `mcp-pieces-client` (differs: a folder not on disk still ends in a slash — the client's stdio framing is the actor's own, private, and unrecorded) |
| `settings` | `SettingsJSON`, `SettingsSchema`, `SettingValue`, `Settings`, `KeyCombo`, `KeyCommands`, `Keybindings` | `overterm-settings` | `read`, `edit-in-place`, `schema`, `problems`, `values`, `key-combo`, `store`, `visible-text`, `commands`, `key-sequence`, `keybindings` |
| `docker` | `DockerLogDemuxer`, `DockerLineSplitter`, `DockerImageReference`, `DockerUsage`, `PublishedPort`, `DockerBytes` (English numbers whatever the Mac's locale), `DockerPlatform`, `DockerEmulation`, the Engine API's rows, `DockerFilter`, `Testcontainers`, `ComposeConfig`, `ComposeProjects`, `DockerEndpoint`, `DockerSSHTarget`, `DockerSSHForward`, `DockerRuntime`, `DockerEngine`'s paths and Inspect's JSON, `DockerTar`, `DockerBuildRecord`, `DockerBuildDetail`, `DockerBuildProgress`, `DockerScoutReport`, `DockerScoutPackage`, `DockerScoutFilter`, `DockerScoutFailure`, `DockerScout`, `DockerSize`, `DockerContainerSettings`, `ComposePortPlan`, `ComposePorts`, `DockerCommands`, `ComposeFacts`, `ComposeStaleImage`, `DockerCommit`, `DockerVolumeFiles`, `DockerFiles`, `DockerRegistryDigest`, `DockerImageUpdateState`, `DockerImageUpdateFailure`, `DockerProjectUpdates`, `AppleContainers`, `AppleContainerCommands`, `DockerAgentText` | `overterm-docker` | `log-frames`, `json-lines`, `image-reference`, `image-digested`, `usage`, `usage-sum`, `usage-readings`, `published-ports`, `bytes`, `platform-image`, `platform-engine`, `container-rows`, `emulation`, `image-rows`, `volume-rows`, `network-rows`, `events`, `engine-info`, `filter-containers`, `filter-resources`, `compose-*`, `ryuk-image`, `testcontainers-sessions`, `endpoint-*`, `ssh-target`, `ssh-refusal`, `ssh-arguments`, `ssh-remote-socket`, `ssh-host-name`, `runtime`, `runtime-status`, `engine-path`, `engine-older`, `pretty-json`, `tar-*`, `build-*` (`build-detail-plain` differs: a `\r\n` line), `scout-*`, `size-*`, `container-name`, `container-settings`, `restart-words`, `settings-number`, `port-plan`, `port-candidates`, `project-slug`, `project-name`, `compose-override-version`, `active-profiles`, `commands`, `commands-build-log`, `quote`, `facts-*`, `stale-*`, `commit-*`, `volume-*`, `files-*`, `registry-digest`, `update-*`, `project-updates`, `apple-*`, `brief-*` |
| `database` | `SQLText`, `SQLScanner`, `SQLDialect`, `ResultExport`, `DatabaseConnection`, `DatabaseStore`, `SQLCompletion`, `RedisProtocol`, `RedisCommandLine`, `RedisText`, `RedisResult`, `RedisCompletion`, `S3Signer`, `DuckText`, `SQLErrorPlace`, `TableEditing`, `SQLFormatter`, `SQLTemplates`, `SQLTransactions`, `SQLRowCount`, `DynamoText`, `DynamoItems`, `CypherText`, `Neo4jParse`, `RabbitText`, `InfluxText`, `InfluxVersion`, `InfluxParse`, `KsqlText`, `OracleText`, `OracleAddress`, `OracleValueText`, `KafkaText`, `KafkaTail.start`, `ConnectText`, `SearchRequest`, `SearchText`, `SearchResults`, `SearchCatalog`, `SearchAddress`, `SearchAuth`, `SearchAWS`, `BSON`, `BSONValue`, `Decimal128`, `ObjectID`, `BSONText`, `MongoURL`, `MongoSCRAM`, `MongoSRV` (its record readers), `TimeRange`, `ObservabilityRefresh`, `LogLevel`, `LokiLine`, `TraceDetail`, `ObservabilityParse`, `ObservabilityRows`, `ObservabilityText`, `MongoShellParser`, `MongoExtendedJSON`, `MongoCommand`, `MongoText`, `MongoStatement`, `MongoResult`, `MongoCompletion`, `KafkaWire`, `SQLTarget`, `SQLSchemaChange`, `FilePreview` (all but rows), `DatabaseKind` console routing, `KindConsoleText`/`consoleText` | `overterm-database` | `sql-text`, `statement-at`, `completion-context`, `scanner`, `dialect`, `export`, `export-formats`, `numeric-type`, `plain-name`, `sorted`, `connection-entry`, `connections-file`, `completion`, `completion-filter`, `redis-*`, `s3-sign`, `s3-encode`, `console-duck`, `error-place`, `editable-query`, `editable-result`, `edit-statements`, `edit-tokens`, `format`, `templates`, `transactions`, `row-count`, `row-count-sentence`, `row-count-rows`, `console-dynamo`, `dynamo-*`, `console-cypher`, `cypher-names`, `neo4j-answers`, `neo4j-errors`, `console-rabbit`, `rabbit-*`, `console-influx`, `influx-*`, `console-ksql`, `ksql-*`, `console-oracle`, `oracle-*`, `console-kafka`, `kafka-*`, `console-connect`, `connect-*`, `search-*`, `bson-*`, `mongo-*`, `observability-*`, `mongo-shell-*`, `kafka-wire-*`, `sql-target*`, `sql-schema-change*`, `file-preview*`, `kind-console*` |
| `logs` | `LogLine` (a JSON line's fields as Foundation prints them), `LogLine.lines(of:)`, `LogFeed`, `LogErrors`, `LogFileLinks`, `LogLinkPlace`, `FileLink.split` | `overterm-logs` | `parse`, `lines-of`, `level-of`, `inline-level`, `strip-ansi`, `sortable`, `seconds`, `merged`, `trimmed`, `feed`, `errors-recent`, `pin`, `time-of-day`, `pin-text`, `file-tokens`, `file-token-at`, `file-mapped`, `file-candidates`, `file-allowed`, `file-normalized`, `file-matching-tail`, `link-place`, `file-link-split` |
| `blocks` | `CommandLedger` (fed in order: the scrollbar, titles, prompts, exits; its blocks, the map's fractions to nine places, ⌥⌘↓), `CommandBlock`, `PaneCommandList`, `PaneOutputExport` | `overterm-blocks` | `ledger`, `is-prompt`, `completes`, `rows`, `distinct`, `normalized`, `outputs`, `said`, `short`, `bounded`, `export` |
| `clipboard` | `ClipKind`, `ClipboardPrivacy` (through `overterm-masking`'s `has_credential` and `looks_like_blob`), `ClipboardCapture`, `ClipboardFormat` (the Mac's decimal separator written as a point), `ClipboardOptions.refusedHotKeys` | `overterm-clipboard` | `kind`, `color` (components to nine places), `words`, `secret`, `capture`, `bytes`, `line`, `refused-key` |
| `snippets` | `Snippet`, `SnippetStore` (its file read and written by the store itself), `RepoSnippetFile`, `RepoSnippets.question` | `overterm-snippets` | `placeholders`, `filled`, `matching`, `moving`, `delete-question`, `file`, `repo-parse` (a JSON error only as the parser's: its words are Foundation's), `repo-grouped`, `repo-adding`, `repo-new-file`, `repo-question`, `repo-sentence`, `repo-place` |
| `layouts` | `SavedLayout`, `SavedLayouts` (the file read and written again by `SavedLayouts` itself) | `overterm-saved-layouts` | `file`, `folder`, `resolve`, `start-input`, `clean-name`, `leaf` |
| `onboarding` | `FirstRun`, `FreshInstall`, `Welcome`, `StartState` (fed launches, events, ×, what covers it, in order), `StartText`, `SetupCheck` | `overterm-onboarding` | `first-run`, `panels-to-hide`, `hidden`, `chooses-theme`, `ghostty-config`, `ghostty-sets-theme`, `welcome-lines`, `theme-choice`, `theme`, `start-state`, `stored`, `start-text`, `tips`, `setup`, `choice-title`, `duration`, `step-times`, `collapsed` |
| `search` | `FuzzyMatch`, `CheckoutSearch`, `GoToFileQuery`, `PaneTextSearch`, `SpotlightModel`'s rows and words | `overterm-search` | `fuzzy`, `ranked`, `go-to-file`, `grep-arguments`, `regex-refusal`, `parse-grep`, `parse-grep-crlf` (differs: a file with Windows' line endings), `collect`, `pane-matches`, `context`, `rows`, `words`, `needle` |
| `browser` | `BrowserToolbar`, `BrowserTabRow`, `BrowserLinks`, `BrowserSearchEngine` (Punycode decoded as RFC 3492 says), and how Foundation's `URL(string:)` reads an address — every rule stands on it (a name in its own letters as IDNA's ASCII: lowercased and Punycode, not all of UTS 46) | `overterm-browser` (its 24 tools held to `bridge`'s `tools` too) | `url`, `toolbar`, `toolbar-actions`, `tab-row-layout`, `tab-row-over`, `compact` (widths to six places), `domain`; `BrowserLinks`, `BrowserSearchEngine`: `links`, `typed-url`, `placement`; `BrowserStartView`'s typed port and address, `BrowserStatusLine`: `typed-port`, `typed-address`, `status-line`; `BrowserServers`, `BrowserDriving`: `agent-listener`, `server-named`, `driving`; `BrowserAccess` over `BrowserPageSession`: `access`, `migrate`; `AgentHosts`, `AgentHostGate` (a run of calls, each answered when asked): `agent-hosts`, `agent-host-question`, `agent-host-gate`; `BrowserExtensionSites`: `extension-patterns`, `extension-access` |

## Adding an area

Each area is added by the issue that ports it, in its own folder; there is no
shared list to edit but the table above.

1. **Swift.** A test class in `Tests/OvertermTests/Answers/<Area>AnswerTests.swift`
   gives `SharedAnswers.check(area, name, cases)` every case of one file at
   once. An input and an answer are anything JSON says — dictionaries, arrays,
   strings, numbers, booleans, `NSNull()` for none; a struct is written as a
   dictionary of its fields, a date as whole seconds. Inputs are unique in a
   file. Take the cases from the area's own tests, and add the awkward ones:
   empty, cut short, quoted, another script.
2. **Write.** `OVERTERM_ANSWERS=write swift test --filter AnswerTests` writes
   the files; without it the test fails when a file is missing or stale, saying
   the first line that changed. Read the diff before committing: it is what the
   app answers, and a reviewer reads it as that.
3. **Rust.** A test in `core/crates/answers/tests/<area>.rs` (the area's crate a
   dev-dependency here), or in the area's own crate with `overterm-answers` as
   its dev-dependency:

   ```rust
   overterm_answers::load("shell-line", "assignments").check(|input| {
       json!(shell::assignment(overterm_answers::text(input, "word")).map(|it| it.name))
   });
   ```

   `check` asks every case and fails with every answer that differs, each with
   its line, input, and both answers.
   Where part of an answer can't be alike on both sides (a system's own error
   text), `check_normalized` takes it out of both, and the call says why.
   A second implementation held to Swift exactly, where the differences were
   written for another, checks `answers.exactly()`.
4. **Garbled input.** A reader of what comes from outside — a program's output,
   a server's answer, a file — is also given each case garbled:
   `answers.survives("output", 64, read)`. It may answer anything, but must not
   panic. The garbling is the same every run; `OVERTERM_GARBLE_SEED=<n>` tries
   another, and a failure names the seed and the input.

## When an answer differs

- **Rust is wrong**: fix Rust.
- **Rust is meant to differ** (a bug Swift keeps, a choice made again): write
  the case to `<name>.differs.jsonl` with Rust's answer and why. It is held to
  that: Rust answering anything else fails, and so does a difference that no
  longer is one, or whose input Swift no longer asks.
- **Swift changed on `main`**: the file changed with it; port the change (it is
  on the carry list, docs/rust-carry.md) and the test passes again.

## What a file never holds

Anything of a real person, machine or key: the files are read by whoever clones
the repository. The Swift writer refuses this Mac's home folder, account name
and computer name; credentials in the cases are made up (a vendor's documented
example, `made-up-pw`). Paths are absolute and invented (`/repo/acme`): a
relative one would be resolved against the test's folder.

Screens and state are not compared this way: they are written again. Nor are
the two languages run in one process.
