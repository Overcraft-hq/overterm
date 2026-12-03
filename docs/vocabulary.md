# Vocabulary

The usage language Overterm's pages share: what a key, a word, a
confirmation and a setting mean wherever they appear. A new page or verb
follows it; a place that doesn't is a bug, tracked in the consistency list
(Overcraft-hq/issue-tracker#60). This file is the rules; the code that
brings a page in line is that list's work, not this file's.

Where a rule is checked, `VocabularyTests` (`Tests/OvertermTests`) holds
it as a table: a row says what a key or word means on every page, and
what differs on purpose is an exception listed there and here, with why.
A rule without a test says so.

Source: issue-tracker#59 (CON-N1), from the v1.6.2 product review, 2.2–2.3.

## Keys

> **Decided — D-2 (issue-tracker#44), answer (c).** Only the structural
> keys are aligned on Docker, Kubernetes and Activity: ↩ opens the detail,
> Space shows or hides it, Esc closes it, ⌫ is the page's destructive verb
> (Activity's is `k`'s twin), the raw view is `y` (Docker's `i` still
> works). The names stay (Inspect, YAML), Activity keeps htop's letters,
> and a key that moved keeps its old job for one release, said in
> CHANGELOG. CON-U1 brought the pages there in 1.6.9; the rows below and
> the tests' tables are that answer.

1. **↩, Space, Esc on a list.** ↩ opens the detail, Space shows or hides
   it, Esc closes it — Docker, Kubernetes and Activity alike. On Activity,
   going to a process's tab is `g` (↩ with the detail showing still goes
   there in 1.6.9). *Tested:* `testTheStructuralKeysAreTheSameOnEveryList`.
2. **⌫ is the page's destructive verb**, asked as the verb asks: Docker's
   Remove, Kubernetes' Delete, Activity's Stop (`k`'s). *Tested:* same.
3. **`/` the filter, `?` the keys, `:` the command bar, `G` the next
   grouping**, on every list that has them; a list without grouping
   leaves `G` free (Docker). `:` names a section, then a filter
   (`ResourceCommandBar`, CON-G4) — Kubernetes' names a kind, its
   sections' kinds, and a context (k9s's).
   *Tested:* same. Inside the filter, a name means one thing on every
   page: `status:` the lifecycle, `is:` the flags, `name:` the name, `a|b`
   either, `-word` not. *Exceptions kept* when CON-U5 unified the filters
   (no old word was removed): `s:` is Docker's service and Kubernetes'
   status; `is:` is still Docker's status beside the others' flags; and
   on GitOps `status:`, `state:` and `is:` are one word, its states
   (failed, drift, paused…) being both.
   *Tested:* `testNoFilterNameMeansTwoThingsAcrossPages` — a new name
   meaning two things fails, and so does an exception no longer needed.
   The window's keys sheet: DISC-N1 (#57).
4. **Activity's letters are htop's** — `k`, `t`, `l`, `s`, `F`, `Z`, `u`
   and the sort keys `P` `M` `T` `N` `I`. The one documented exception to
   the pages' letters: they are the keys the people on that page already
   know, so Activity is not fitted to Docker's letters; its `?` says so.
   *Tested:* `testActivitysLettersDifferOnlyWhereTheyAreHtops` — Activity
   may differ from Docker and Kubernetes only on htop's letters.
5. **The raw view is `y`** on Docker and Kubernetes; Docker's `i` still
   works. Each page keeps its name for it (Inspect, YAML). Docker and
   Kubernetes also share logs `l`, follow logs in a tab `t`, shell `e`,
   debug `E`, ask an agent `a`. *Tested:*
   `testDockerAndKubernetesShareTheirVerbsLetters`.
6. **A key that can't act says why** in the page's status line, in the
   words of the verb's "why it can't" (`ResourceVerb`'s disabled reason) —
   never silence, never a beep alone. *Not tested yet:* where it doesn't
   hold today wasn't listed.

## Confirmations and production

7. **A destructive verb's confirmation** goes through one component,
   `WriteConfirmation`: the action button marked destructive and given no
   key, Return cancels; where the name must be typed, Return acts once the
   name matches. *Today:* Docker's, Redis', the SQL console's DROP and
   TRUNCATE and Files' Move to Trash questions don't use it, and Return
   confirms them — CON-U2, CON-U3 (#60), P04 (#14), decision D-1 (#43).
   *Not tested here yet.*
8. **Production**: a write there is asked and the target's name typed;
   nothing is locked. The class is suggested from names and only raised
   by hand; a setting edited outside the page is held until confirmed
   (`SettingsHeldBanner`). *Today:* Kubernetes contexts and Terraform
   roots; database connections, remote Docker engines and API
   environments have no class — P10 (#20), decision D-3 (#45).

## Words

9. **An ellipsis (…)** in a title only, and always, when a question or a
    page comes before the action. *Today:* uneven — CON-U8 (#60). *Not
    tested yet.*
10. **Asking an agent**: "Ask Why" for a failure's summary, "Ask an Agent
    About <This X>…" otherwise (This Process, These Lines, This Output,
    This Chart…); one symbol, `sparkles`. A button's short label is "Ask
    Why" or "Ask an Agent". Handing an agent a job rather than a question
    is said as the job: "Ask an Agent to Fix It" (a CI failure), "Ask
    <agent> to Resolve" (conflicts) — CON-U4 (#60). *Tested:*
    `testAskingAnAgentIsSaidTwoWays` — "Ask an Agent Why…", a bare "Ask an
    Agent…", "Ask an Agent About It…", "Ask Agent…" and the ask symbols
    `questionmark.bubble` and `bubble.left.and.text.bubble.right` fail
    anywhere in the sources.
11. **A command that reaches a real system** is typed into a visible tab
    and the person presses Return. Titles: "Follow Logs in a Tab", "Shell
    in a Tab", "Terminal in This Root"; a button's short label is
    "Follow" or "Shell". A help's longer sentence may say more ("Follow its
    logs in a terminal tab"); a title doesn't. Ellipses stay as rule 9
    has them (CON-U8, #60). *Tested:* `testATabsCommandIsTitledOneWay` —
    the old ways of saying it ("Log in a Tab", "Open a Shell on It in a
    Tab"…) fail as titles anywhere in the sources.
12. **What needs you** — the strip's chip, the Inbox, the overview and the
    menu bar item — is said by one summary function, in the same words in
    all four. *Not tested yet.*

## Agent settings

13. **Two settings a feature**: `<feature>.agentAccess` for reads,
    `<feature>.agentWrites` for writes that are asked; every one held when
    settings.json is edited outside. The help says which agents it covers:
    "Agents started from Overterm (Claude Code, Codex, opencode, Gemini
    CLI; pi has no MCP)". Stored keys are never renamed: the browser's and
    the API client's are `agentControl`, and a few narrower switches sit
    beside an access (`browser.agentHosts`, `notes.agentDrawings`,
    `terraform.agentWriteGuard`) — only the page's titles line up: an
    access is "Agents can read …", a write "Agents can ask to change …",
    the browser's and the API client's, which act without a question,
    "Agents can use …" (CON-U10, #60; MCP-U3, #76; decision D-5, #47).
    *Tested:* `testAgentSettingsAreNamedAndHeld`, and the titles by
    `SecurityPatchTests.testAgentSettingsReadAlike`.

## A list page's parts

14. **An empty list** says one true sentence; where the next step is
    clear, it is a button. *Today:* each page has its own empty, error and
    loading views — CON-G1, CON-N3 (#60). *Not tested yet.*
15. **The detail beside a list** is one pane, resized by dragging, its
    width remembered per page. *Today:* three rules, none draggable —
    CON-U6, CON-N3 (#60). *Not tested yet.*
16. **A sidebar panel** takes the keyboard only on a click or a command;
    ↑ ↓ move, Return opens, a key opens the row's menu; its content
    changing never takes the keyboard. *Today:* the keyboard scenario
    checks the last part (`keyboard`) — A11Y-U2 (#58), P14 (#24).
