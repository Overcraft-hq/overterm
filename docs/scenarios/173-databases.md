# Databases — the Swift scenarios' checks

Issue-tracker #173 / #174 (Bahattin). 11 scenarios, 546 checks. How to read and change this file: [README](README.md).

Sorted: kept 462 · kept (window) 1 · unit 76 · unit, to write 5 · dropped 2

## `database` — 290 checks

Where it stands (#174): `databases::database`, `database_agents`, `database_console` and
`database_schema` ask what SQLite can answer without a server — the rows below say which.
Left: what needs a server or a fake of it (a lost connection, Kafka's registry, TAIL,
Connect and ksqlDB, the compose origin, Docker's found databases beyond `databases::found`),
what the Rust page doesn't have yet (Import, a table's structure and Copy DDL, a schema that
couldn't be read, F12 and ⌘K's Go to Table…, the grid's filter bar and sort by the server),
and the accessibility audit.

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `databaseScenario` (E2ERunner+Database) | 7 | unit | its secret not in the file: `overterm-database tests/connection_answers.rs::no_secret_is_ever_in_the_file`; the statement at the caret: `overterm-database tests/sql_answers.rs::the_statement_at_the_caret`; FROM's tables and an alias's columns: `overterm-database tests/completion_answers.rs::what_a_completion_offers`; a DELETE's rows counted: `overterm-database tests/row_count_answers.rs::a_count`; a DELETE without WHERE refused: `overterm-database tests/sql_answers.rs::what_a_statement_says_and_does`; a read-only connection refuses a write: `overterm-database-sqlite tests/driver.rs::a_read_only_file_is_read_only_at_its_own_level` (checks 3, 13, 14, 16–18, 21) |
| `databaseScenario` (E2ERunner+Database) | 17 | kept | `databases::sqlite` asks its first: a connection saved in Overterm's folder listed on the page, connected, its console opened and a statement typed and run, its schema's tables read, a table's rows in its console, FROM completing the schema's table and an alias's dot its table's columns (from the catalog, through the editor's completion source); `databases::database` asks its rows with NULL kept and the history and a query from it; to come there: accepting a completion, the room made for the result, the dot's label and shape with Differentiate Without Colour, the sidebar |
| `databaseBrowseChecks` (E2ERunner+DatabaseBrowse) | 5 | unit, to write | `overterm-database`: a table's statement with ORDER BY written in (ascending, then descending), = on a cell's value, NULL as IS NULL, and a cleared filter taken out of the statement — no Rust rule writes them yet (checks 5, 6, 15, 19, 20) |
| `databaseBrowseChecks` (E2ERunner+DatabaseBrowse) | 29 | kept | `databases::database`: a table's first page and grid, the filter bar (completion, the server's filter, the error at the bar, Undo/Redo, the file's rest kept), h/c/Space/⇥ in the grid and the record, a sort over unsaved edits asking, a grouped result with no bar sorting here |
| `databaseFilterChecks` (E2ERunner+DatabaseUX) | 3 | kept | `databases::database_console`: the panel's filter finds a table already read, the tree opened to it, cleared back to every connection; to come: a column already read found |
| `databaseFoundChecks` (E2ERunner+DatabaseFound) | 26 | kept | `databases::found` asks its first — Docker asked nothing before the page shows, the database container listed under Found Here and not the web one, the form filled in from it —; `databases::database` the rest: databases found running in Docker — listed before any key, without an inspect, the form filled in, a stopped one's Start, Connect Without Saving writing nothing and seen by no agent, Save… keeping it, the setting off, Docker let go |
| `databaseHistoryChecks` (E2ERunner+DatabaseUX) | 3 | kept | `databases::database_agents`: the history keeps an agent's statement as an agent's and the person's as theirs; `databases::database`: a search narrows by every word |
| `databaseKeyboardChecks` (E2ERunner+DatabaseKeyboard) | 3 | unit | where a failed statement is marked and the server's words: `overterm-database tests/error_place.rs::sqlite_counts_bytes`, `overterm-database tests/error_place.rs::each_engines_words_as_swift_reads_them`; the table an alias stands for: `overterm-database tests/target_answers.rs::what_a_name_stands_for` (checks 2, 3, 13) |
| `databaseKeyboardChecks` (E2ERunner+DatabaseKeyboard) | 26 | kept | `databases::database_console`: a failed statement marked where its server said, in its words, Go to the Statement's Error taking the caret to its word, the statement edited and the mark gone (text written before moves it with its statement: `overterm-database-page src/console.rs` tests the mark); to come: F12 and ⌘-click opening a table in the panel, ⌘K's Go to Table… and a console on each connection |
| `databaseLostChecks` (E2ERunner+DatabaseUX) | 6 | kept | `databases::database`: a lost connection — a read asked again on a new one, a write never sent again, the dot, Reconnect |
| `databaseProductionChecks` (E2ERunner+DatabaseProduction) | 11 | kept | `databases::database`: production only as marked, its row's words and its console's label (and one not marked without), a DROP asking for the connection's name typed with the yes held, a wrong name dropping nothing, Cancel dropping nothing, the name typed dropping it, a local one's DROP asked as before with no name to type; to come: marking one at once from the form |
| `databaseSavedQueryChecks` (E2ERunner+DatabaseUX) | 4 | kept | `databases::database`: a saved query listed under its connection, put in its console unrun, the keyboard in the editor; to come: listed in ⌘K — `databases::observability` asks that of a Prometheus query already (put in its console unrun, listed in ⌘K and put in by it) |
| `databaseSchemaChangeChecks` (E2ERunner+DatabaseSchemaChange) | 1 | unit | a row written changes no catalog: `overterm-database tests/schema_change_answers.rs::what_a_statement_changes` (check 7) |
| `databaseSchemaChangeChecks` (E2ERunner+DatabaseSchemaChange) | 8 | kept | `databases::database_schema`: an agent's CREATE and DROP TABLE, asked and allowed, seen by the tree without a refresh, completion offering the new table, the history keeping it as the agent's |
| `databaseStopChecks` (E2ERunner+DatabaseUX) | 3 | kept | `databases::database_console`: Stop on a long statement says the server was asked to stop it, which is free again |
| `databaseTreeKeyChecks` (E2ERunner+DatabaseUX) | 9 | kept | `databases::database_console`: the page takes the keyboard, ↓ onto a schema, → reading its tables and stepping into it, m's menu, ← up to the schema and closing it; to come: Esc back to the terminal — a page can't give the keyboard back yet (the window's `set_page` is its own) |
| `databaseUnreadChecks` (E2ERunner+DatabaseUnread) | 11 | kept | `databases::database`: a schema that couldn't be read has its row with the server's words, not taken for empty, Retry and Refresh |
| `duckdbChecks` (E2ERunner+DuckDB) | 4 | unit | a file made and opened, a LIST as duckdb prints it, a CSV beside it read: `overterm-database-duckdb tests/driver.rs::files_and_memory`, `overterm-database-duckdb tests/driver.rs::statements_and_values` |
| `kafkaChecks` (E2ERunner+Kafka) | 6 | unit | Fetch's flexible version: `overterm-database tests/kafka_wire_answers.rs::versions`; topics and groups: `overterm-database-kafka tests/standin.rs::the_catalog_is_topics_and_groups`; publish: `overterm-database-kafka tests/standin.rs::publish_writes_one_record_to_the_leader`; PEEK: `overterm-database-kafka tests/standin.rs::peek_reads_by_offset_the_newest_first_and_opens_gzip` (checks 2–7) |
| `kafkaChecks` (E2ERunner+Kafka) | 2 | kept | `databases::database`: the fake Schema Registry and an Avro value shown as JSON — the registry isn't in the Rust driver yet (checks 1, 8) |
| `kafkaRESTChecks` (E2ERunner+KafkaConnect) | 1 | kept | `databases::database`: the fake Kafka Connect and ksqlDB the next checks use |
| `databasePopoverPicture` (E2ERunner+DatabaseBrowse) | 1 | kept (window) | `databases::database`: a picture of the popover's window |
| `gridKey` (E2ERunner+DatabaseBrowse) | 1 | dropped | the scenario's helper making a key event for the grid; a Rust scenario presses keys through the app's own input |
| `databaseOriginChecks` (E2ERunner+DatabaseFound) | 10 | kept | `databases::database`: a connection remembers its compose service — This Checkout, another project on its port not opened, made again on another port and looked for there, its row and form saying where it is from |
| `databaseAgentAccessChecks` (E2ERunner+DatabaseGaps) | 3 | kept | `databases::database_agents`: a connection closed to agents isn't listed and is refused by name; one that asks asks over the pane before a read, declined reading nothing; to come: allowed, answered |
| `databaseExplainChecks` (E2ERunner+DatabaseGaps) | 3 | kept | `databases::database_console`: Explain's plan in the console's result (not a tab of its own, as the Rust console has one result), nothing run, SQLite's missing Analyze said — `overterm-database src/explain.rs`'s tests the statements |
| `databaseGroupChecks` (E2ERunner+DatabaseGaps) | 5 | kept | `databases::database`: a pasted URL made a connection (New Connection from URL…, `u`: the form filled in, what wasn't read counted, its password not in the file — `overterm-database src/connection_url.rs`'s tests read the URLs); to come: a folded group skipped by the keyboard |
| `databaseImportChecks` (E2ERunner+DatabaseGaps) | 4 | kept | `databases::database`: a CSV imported into a table, the question saying what is skipped, an empty field NULL |
| `databaseLoadMoreChecks` (E2ERunner+DatabaseGaps) | 2 | kept | `databases::database_console`: Load More runs again for more (`database.rowLimit` rows more) until not cut |
| `databaseParameterChecks` (E2ERunner+DatabaseGaps) | 1 | unit | a placeholder's typed value written in as SQL: `overterm-database tests/error_place.rs::a_typed_value_as_sql`, `overterm-database tests/sql_answers.rs::what_a_statement_says_and_does` (check 1) |
| `databaseParameterChecks` (E2ERunner+DatabaseGaps) | 1 | kept | `databases::database_console`: the value asked, written in, and offered again the next time (check 2) |
| `databaseStructureChecks` (E2ERunner+DatabaseGaps) | 3 | kept | `databases::database`: an open table's keys and definition, the menu's Copy DDL |
| `databaseTransactionChecks` (E2ERunner+DatabaseGaps) | 1 | unit | a BEGIN leaves a transaction open, SQLite says: `overterm-database-sqlite tests/driver.rs::a_transaction_is_known` (check 1) |
| `databaseTransactionChecks` (E2ERunner+DatabaseGaps) | 3 | kept | `databases::database_console`: closing the console asks while a transaction is open (declined, it stays), ROLLBACK ends it, then closing asks nothing |
| `type` (E2ERunner) | 1 | dropped | the scenarios' typing helper's own check (a character it can type); a Rust scenario types through the app's own input |
| `audit` (E2ERunner+AccessibilityAudit) | 3 | kept | `databases::database`: the panel's pressable elements and rows labelled, buttons for what takes a click (the accessibility tree) |
| `databaseProductionClassChecks` (E2ERunner+DatabaseProduction) | 3 | kept | `databases::database`: a marked bucket store labelled, unmarked at once, its DROP never asking for the name |
| `kafkaAuthChecks` (E2ERunner+Kafka) | 5 | unit | the token URL https or this Mac's http, a token kept for its life, signing in with OAUTHBEARER (the fake token URL and client included): `overterm-database-kafka src/oauth.rs::a_token_url_is_https_or_this_macs_http`, `overterm-database-kafka src/oauth.rs::a_token_lives_as_its_answer_says`, `overterm-database-kafka tests/standin.rs::oauthbearer_signs_in_with_the_token_urls_token` (checks 1, 3, 6–8) |
| `kafkaAuthChecks` (E2ERunner+Kafka) | 3 | kept | `databases::database`: the form asking OAUTHBEARER's token URL, complete, a client certificate needing TLS (checks 2, 4, 5) |
| `kafkaSchemaChecks` (E2ERunner+Kafka) | 5 | kept | `databases::database`: a registry address, the grid's schema column, Avro as JSON, plain text kept, an unknown id as bytes — the Schema Registry isn't in the Rust driver yet |
| `offsetChecks` (E2ERunner+Kafka) | 3 | unit | an empty group's offsets reset to where the plan said: `overterm-database-kafka tests/standin.rs::an_empty_groups_offsets_are_reset_old_to_new_first` (checks 1, 4, 5) |
| `offsetChecks` (E2ERunner+Kafka) | 2 | kept | `databases::database`: RESET OFFSETS asked with each partition's old → new; declined, nothing moves (checks 2, 3) |
| `tailChecks` (E2ERunner+Kafka) | 9 | kept | `databases::database`: TAIL's live tab — followed while shown, no group made, a new record and its filter, stopped and resumed by the tab — not in the Rust driver yet (it says TAIL isn't here) |
| `topicChecks` (E2ERunner+Kafka) | 4 | unit | CREATE TOPIC, CONFIGS, ALTER TOPIC, DELETE TOPIC: `overterm-database-kafka tests/standin.rs::topics_are_made_configured_and_deleted` (checks 1–3, 6) |
| `topicChecks` (E2ERunner+Kafka) | 3 | kept | `databases::database`: DELETE TOPIC asks for the name, a wrong one deletes nothing, the tree drops it (checks 4, 5, 7) |
| `connectChecks` (E2ERunner+KafkaConnect) | 5 | unit | the tree's connectors and their state, PAUSE, UPDATE keeping the keys it wasn't given: `overterm-database-http tests/kafka_rest.rs::connectors_are_read_and_changed_through_connects_api`; UPDATE's old → new: `overterm-database tests/console_answers.rs::connect_answers::changes_and_values` (checks 2, 4, 8–10) |
| `connectChecks` (E2ERunner+KafkaConnect) | 13 | kept | `databases::database`: a Kafka Connect connection's CREATE, CONFIG masked, STATUS's trace, RESTART, REPLACE, a declined UPDATE, agents' reads and writes asked, DELETE's name typed |
| `ksqlChecks` (E2ERunner+KafkaConnect) | 2 | unit | a pull query's rows and a push query: `overterm-database-http tests/kafka_rest.rs::ksqldb_runs_statements_and_reads_queries_a_line_at_a_time` (checks 4, 5) |
| `ksqlChecks` (E2ERunner+KafkaConnect) | 6 | kept | `databases::database`: a ksqlDB connection's tree, a stream's columns, Stop ending a push query and its connection, TERMINATE |

<details><summary>The checks</summary>

- `databaseScenario`: a connection is saved · a connection is saved in Overterm's folder · and its secret is not · View ▸ Database opens the panel · the connection opens · its tables are listed · with their columns · the editor · the connection's console opens · and runs the query · its rows, NULL kept · the console makes room for them · ⌘↩ runs the statement at the caret · FROM completes the schema's tables · and accepting writes the name · an alias completes its table's columns · a DELETE is asked with the rows it takes · a refused DELETE without WHERE isn't sent · what was run is in the connection's history · a query from the history goes in after the caret's statement · a read-only connection refuses a write · the connection's dot is labelled with its state · and still is as a shape, with Differentiate Without Colour · the sidebar
- `databaseBrowseChecks`: a table's first page shows · its grid · no bar until asked for · the total column · a header click writes ORDER BY · a second sorts descending, past the first page · the header says the server sorts · / opens the bar, the keyboard in it · a column is completed · ↩ filters on the server · and the console has the statement · Undo takes back the filter alone · a second statement is never sent · the server's error shows at the bar, the rows kept · cleared, the filter is gone from the statement · Undo gives the old statement back · and Redo the new one · the rest of the file is as it was · = filters by the cell's value · NULL is asked as IS NULL · h hides the column · a copy has the columns shown · c lists the columns · Space shows the row as a record · ⇥ goes into it · the record's row is in view, marked · a field found by name, ↩ goes to its column · Esc closes the record · a sort over unsaved edits asks, and Cancel runs nothing · the rows are editable · a grouped result runs · it has no bar · its rows sort here, the statement as it was · / says why there is none
- `databaseFilterChecks`: a column already read is found, the tree opened to it · nothing matching: no rows · cleared: every connection again
- `databaseFoundChecks`: the fake engine starts · nothing is saved · Docker isn't watched before the panel shows · the databases running are listed, no key pressed · without an inspect of any · the empty panel draws them, each with its state · its menu has both ways in, and Docker · ↩ opens the form, filled in · closed, nothing is saved · a stopped one says so, with Start · the cache is still listed · Connect Without Saving makes a connection of this run · it connects, with the container's password · its row stands for the container's · its console opens · in the run's own folder, no session's · nothing of it is written: not it, its password nor what it ran · no agent sees it, nor what was found · Save… is the form · and keeps it, its password with the saved ones' · its console goes on, a file that is kept · still connected · and it isn't found again · the setting off, none is listed · on again, they are · another panel up, Docker is let go
- `databaseHistoryChecks`: an agent's statement is kept as an agent's · …and the person's as theirs · a search narrows to every word
- `databaseKeyboardChecks`: a console answers · a failed statement is marked where it failed · the mark says the server's words · Go to the Statement's Error takes the caret there · the keyboard in the text · the server's words over it · which leave it there · and so does the result's button · text written before moves the mark with its word · the statement edited, it is gone · and the command says there is none · put right, it runs unmarked · F12 on an alias opens its table in the panel · its columns and structure under it · ⌘-click goes there too · to the table pressed · an unknown one says so · ⌘K has Go to Table… · ⌘K has Go to Table… once · typed words match table and connection · told apart by schema and connection · a connection never opened isn't asked · a table picked shows its rows · the command opens ⌘K on the tables · its other key opens the structure · ⌘K has a console on each connection · its row has no address · and opened none to say so · picked, it opens there
- `databaseLostChecks`: the console's session · a read on a lost connection is asked again on a new one · a write is never sent again: the tab says the connection was lost · the session is lost, not open · its dot says so · Reconnect opens it again
- `databaseProductionChecks`: a connection named …-prod isn't production by its name · its panel row has no label · marked, its row is labelled at once · and the local one's isn't · its console's toolbar says production · a DROP on production is asked with its name to type · naming the connection, in production's scope, the name greyed until typed · never the plain question · with the wrong name typed, nothing was dropped · with its name typed, it runs · a local connection is asked as before
- `databaseSavedQueryChecks`: a saved query goes into its console, not run · …and the editor has the keyboard · ⌘K lists it · ↩ on its row does the same
- `databaseSchemaChangeChecks`: the panel shows the connection's tables · an agent's CREATE TABLE runs · the panel lists the table without a refresh · and its columns are read again for completion · the tree draws it · the history keeps it as the agent's · a row written reads no catalog again · an agent's DROP TABLE runs · and the panel stops listing it
- `databaseStopChecks`: a long statement runs · Stop says it stopped on the server · and the server is free again
- `databaseTreeKeyChecks`: the Database panel takes the keyboard · ↓ picks the first row · → opens the connection · → on a schema reads its tables · …and → again steps into it · m opens the table's menu, the right click's list · ← on a closed table goes up to its schema · ← on the open schema closes it · Esc gives the keyboard back to the terminal
- `databaseUnreadChecks`: the Ledger connection is saved · a schema that couldn't be read has a row for it · a schema that couldn't be read says why, in the server's words · and is not taken for an empty one · → steps onto the row · m opens its menu · the panel draws it, with Retry · ↩ retries: the tables are listed and the row goes · …the keyboard on the schema · Refresh on a locked file says it again · Retry's button clears it
- `duckdbChecks`: a DuckDB file is made · a DuckDB connection opens · a LIST reads as duckdb prints it · a CSV beside it is read by a query
- `kafkaChecks`: a fake Schema Registry · Fetch is asked in a flexible version · a Kafka connection opens · its tree is topics and groups · a message is published · the topic is in the tree · PEEK reads it back, its key and value · PEEK shows a registry-framed Avro value as JSON
- `kafkaRESTChecks`: a fake Kafka Connect and ksqlDB
- `databasePopoverPicture`: the popover's window
- `gridKey`: a key event
- `databaseOriginChecks`: it remembers its service · This Checkout has it, bound to nothing · its container gone, the other project's on its port isn't opened · stopped, it says so, with Start · made again on another port, the saved connection opens there · made again on another port, it is looked for there · what is saved is as it was · and it isn't found again, the other project's is · its row says where it is from · its form says so too
- `databaseAgentAccessChecks`: a connection closed to agents isn't listed · one that asks asks before a read · …then answers it
- `databaseExplainChecks`: Explain shows the plan in a tab · …not timed: nothing ran · SQLite's missing Analyze is said
- `databaseGroupChecks`: a pasted URL becomes a connection · …what wasn't read is said by count · …its password not in the file · a folded group's connections aren't walked by the keyboard · …and are once it opens
- `databaseImportChecks`: the orders table is listed · the question says what is skipped · a CSV is imported · its rows are in the table, an empty field NULL
- `databaseLoadMoreChecks`: Load More runs it again for twice as many · …until it isn't cut
- `databaseParameterChecks`: a placeholder's value is asked and written in · …and remembered the next time
- `databaseStructureChecks`: an open table reads its keys · …and its definition · the table's menu has Copy DDL
- `databaseTransactionChecks`: a BEGIN leaves a transaction open, SQLite says · …and closing the console asks · Roll Back ends it · …and closing asks nothing
- `type`: typeable character
- `audit`: \(place): every pressable element is labelled · \(place): every list row is labelled · \(place): what takes a click is a button
- `databaseProductionClassChecks`: a marked bucket store's row is labelled · one unmarked while shown loses its row's label at once · a DROP on the unmarked one never asks for its name
- `kafkaAuthChecks`: a fake token URL · OAUTHBEARER asks for its token URL · a token URL in the clear is refused · OAUTHBEARER's connection is complete · a client certificate needs TLS · a token is fetched once and kept · a token client · a Kafka connection signs in with OAUTHBEARER
- `kafkaSchemaChecks`: a registry address is taken · the grid gains a schema column · an Avro value reads as JSON · plain text is left as it was · an id the registry doesn't have is shown as bytes and said
- `offsetChecks`: a group to reset · RESET OFFSETS asks with each partition's old → new · declined, nothing moves · confirmed, the group's offsets move · to where the question said
- `tailChecks`: TAIL opens a live tab · the tab follows while it shows · its header says the topic, read as no group · a record published after it starts comes in · the filter finds it by its key · no consumer group was made · another tab picked stops it · shown again, it goes on from its last offset · closing its tab stops it
- `topicChecks`: CREATE TOPIC makes it · CONFIGS shows what is set on it first · ALTER TOPIC changes a config · DELETE TOPIC asks for the topic's name · a wrong name deletes nothing · its name typed, it is deleted · the tree no longer lists it
- `connectChecks`: a Kafka Connect connection opens · its tree is connectors and plugins · CREATE makes a connector · it is in the tree with its state · CONFIG masks a secret · STATUS shows a failed task's trace · RESTART … FAILED restarts it · PAUSE pauses it · UPDATE is asked with what changes, old → new · UPDATE keeps the keys it wasn't given · REPLACE replaces the whole config · a declined UPDATE writes nothing · an agent reads a config, its secret masked · an agent's RESUME is refused while agents only read · allowed, it is asked, then runs · an agent's UPDATE is asked after its DIFF is read, and merges · DELETE asks for the connector's name · and sends nothing that writes
- `ksqlChecks`: a ksqlDB connection opens · its tree is streams, tables, queries and topics · a stream's columns are in the tree · a pull query's rows · a push query runs · Stop ends it, said as ended with its connection · and its connection is closed · TERMINATE stops a query

</details>

## `databaseOps` — 50 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `databaseOpsScenario` (E2ERunner+DatabaseOps) | 5 | unit | which results can be edited and by what key, a grouped one refused, the statements a Save runs with DEFAULT for an unset key: `overterm-database tests/editing_answers.rs::which_results_can_be_edited`, `overterm-database tests/editing_answers.rs::a_results_columns_and_key`, `overterm-database tests/editing_answers.rs::the_statements_a_save_runs` (checks 3, 4, 11, 12, 24) |
| `databaseOpsScenario` (E2ERunner+DatabaseOps) | 29 | kept | `databases::database_ops`: editing a SQLite result in the grid — pending marks, Save asked and run together, read again, the history, closes counting edits, a read-only connection never offered —, the Server page in the right slot, Check Integrity, ⌘K and db_server, nothing read while hidden |
| `databaseGridKeyChecks` (E2ERunner+DatabaseUX) | 9 | kept | `databases::database_ops`: Focus Results, ↩/F2 editing, ⌫ marking a row deleted (said beyond its tint), ⌘S asking, Next/Previous Result Tab |
| `postgresPages` (E2ERunner+DatabaseOps) | 7 | kept | `databases::database_ops`: PostgreSQL's Server page — overview, Activity with this session marked, paused, Users and grants |

<details><summary>The checks</summary>

- `databaseOpsScenario`: the editor · the console runs Select Top · a SQLite result is offered for editing · its rows are editable, found by the primary key · the grid is on screen · nothing runs before Save · four changes are pending · the grid shows the added row · an edited cell is marked · a deleted row is marked · a new row's unset key is DEFAULT · the preview is the statements a Save runs · Save asks first, every statement shown · then runs them together · and reads the rows again · nothing is pending after · what ran is in the history · a declined Save runs nothing · the window's close counts them · closing its tab asks, and Cancel keeps it · eleven runs after · never push out a run with edits · discarded: nothing left to ask · a grouped result runs · and isn't editable, said why · a read-only connection's rows run · and are never offered for editing · Server opens in the right slot · and reads the file's numbers · SQLite's page has the overview alone · Check Integrity runs integrity_check · ⌘K offers its Server page, not a Users page · db_server tells an agent the same · hidden, it reads nothing
- `databaseGridKeyChecks`: Focus Results gives the grid the keyboard · the grid · ↩ and F2 edit the column last clicked · ⌫ marks the selected row deleted · a deleted row's cells say so beyond their tint · ⌘S saves them, asked first · …the question is Save's own · Next Result Tab moves to the next tab · Previous Result Tab goes back
- `postgresPages`: PostgreSQL's page has every part · its overview reads connections of max · Activity lists this connection's session, marked · paused, it reads nothing more · Users lists the roles · a role's grants are read · the server page stops while Users shows

</details>

## `databaseOpsClickHouse` — 26 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `databaseOpsClickHouseScenario` (E2ERunner+DatabaseOpsClickHouse) | 3 | unit | a MergeTree's rows by its primary key, the sorting key fixed, the mutations a Save runs: `overterm-database tests/editing_answers.rs::a_results_columns_and_key`, `overterm-database tests/editing_answers.rs::the_statements_a_save_runs` (checks 5, 7, 9) |
| `databaseOpsClickHouseScenario` (E2ERunner+DatabaseOpsClickHouse) | 23 | kept | `databases::database_ops_click_house`: the fake ClickHouse, the bar's mutations, Save's question and row counts one at a time, read again; the page without Locks, Activity, KILL QUERY the one stop, db_activity, Users and roles |

<details><summary>The checks</summary>

- `databaseOpsClickHouseScenario`: the fake ClickHouse starts · the editor · the console runs Select Top · a ClickHouse result is offered for editing · a MergeTree's rows are editable, by its primary key · the bar says they are mutations · a row's sorting key can't be changed · nothing runs before Save · the preview is the mutations a Save runs · Save asks first, saying they are mutations · each UPDATE and DELETE counts its key's rows first, one at a time · then the table is changed · and the rows read again · nothing is pending after · ClickHouse's page has no Locks · its overview reads connections of max · Activity lists the running queries, the page's own marked · the running query · the one way to stop it is KILL QUERY: there is no session to end · ending a session is refused, nothing sent · a query is cancelled by KILL QUERY · db_activity tells an agent the same · Users lists users and roles · users.xml's user is said, and offered no write · an SQL user is offered every write · a role's members

</details>

## `databaseOpsKinds` — 41 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `neo4jNodeEditing` (E2ERunner+DatabaseOpsKinds) | 21 | kept | `databases::database_ops_kinds`: Neo4j's nodes edited by elementId as Cypher (typed values, NULL removing, a delete taking relationships) in one transaction, and its Server page — no Neo4j editing in the Rust crates yet |
| `redisOpsPages` (E2ERunner+DatabaseOpsKinds) | 20 | kept | `databases::database_ops_kinds`: Redis's Server page — INFO, clients and CLIENT KILL, the slow log, db_slow_queries, ACL users made, granted and dropped, a password never shown |

<details><summary>The checks</summary>

- `neo4jNodeEditing`: the editor · a label's nodes come back as rows of their properties · Neo4j's nodes are offered for editing · each is found by its elementId · the grid is on screen · an integer property takes only an integer · the preview is Cypher: SET a typed value · NULL removes the property · a node deleted takes its relationships · a node added is created with its label · nothing runs before Save · Save asks, saying a delete takes relationships · then runs them in one transaction · and reads the nodes again · nothing is pending after · a property's result runs · and isn't edited, said why · Neo4j's Server page has every part · its overview counts the nodes · Activity lists the transactions, its own marked · Sizes counts a label's nodes
- `redisOpsPages`: the Redis connection opens · ⌘K offers no second Server page for Redis · but Redis's reads are the shared ones · its parts are the overview, clients and the slow log · the overview reads INFO · Activity lists the clients, this one marked · a client is stopped by CLIENT KILL · killed, it is gone · Slow Queries reads the slow log, a command line together · db_slow_queries tells an agent the same · Users lists ACL's users · Redis's users are made by its own statements · a new user's line never shows its password · it is made · and granted · its grants are its rules, its hash never read · a password is “set”, never shown · it signs in with that password and reads · dropped · and gone

</details>

## `storage` — 16 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `storageScenario` (E2ERunner+Storage) | 2 | unit | a CSV previewed as rows, a log as text: `overterm-database tests/file_preview_answers.rs::previews` (checks 11, 12) |
| `storageScenario` (E2ERunner+Storage) | 14 | kept | `databases::storage`, against `overterm-fakes`' S3: an S3 connection opens, its buckets listed, a bucket's folders and files, a folder's own files, a JSON file and a log previewed beside the list (the file's place, as the right-hand pane was), its secret key never shown; New Bucket, a file and a folder dropped and uploaded each a transfer done, a download done with its file and Cancel on another, the transfers dismissed, Copy… and Move…, New Folder, a folder's delete asked and taking every file in it, a read-only connection offering no upload and uploading nothing dropped |

<details><summary>The checks</summary>

- `storageScenario`: an S3 connection opens · New Bucket makes one · a dropped file and folder are uploaded · each with its progress, done · a download is a transfer of its own, done with its file · Cancel ends a download — or it was done first · finished transfers are dismissed · Copy… makes a second file on the server · Move… puts it in another folder and the old key goes · a file opens in the right-hand pane · a CSV previews as rows · a log previews as text · New Folder makes one · a folder's delete takes every file in it · and it goes · a read-only connection uploads nothing

</details>

## `redis` — 19 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `redisScenario` (E2ERunner+Redis) | 4 | unit | a hash and a string read: `overterm-database-redis tests/server.rs::a_keys_value_whatever_its_type`; a key completed: `overterm-database tests/completion_answers.rs::redis_completion`; the password not in connections.json: `overterm-database tests/connection_answers.rs::no_secret_is_ever_in_the_file` (checks 6, 8, 15, 19) |
| `redisScenario` (E2ERunner+Redis) | 15 | kept | `databases::redis`, against `overterm-fakes`' Redis: saved and opened with its password, the console running a command as typed (no semicolon) and ⌘↩ the line at the caret, the Server page reading INFO, db0's keys scanned with their types into folders, a key read as a hash on its page in the list's place, a field edited and written, a string read whole, a new key made and listed, Pub/Sub (beside Keys in the console) listening on a pattern and hearing what is published, the password neither in connections.json nor on the page; still to come — the zoom given back |

<details><summary>The checks</summary>

- `redisScenario`: a Redis connection is saved · a Redis connection opens with its password · db0's keys are scanned with their types · and laid out as folders · a key opens in the right-hand pane · read as a hash · an edited field is written · a string is read whole · a made key joins the browser · the editor · the Redis console opens · and runs the command · no semicolon is added · ⌘↩ runs the line at the caret · a command's key completes from the browser · the server's page reads INFO · and shows, the zoom given back · Pub/Sub hears what is published · the password isn't in connections.json

</details>

## `observability` — 21 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `observabilityScenario` (E2ERunner+Observability) | 4 | unit | a PromQL graph's series: `overterm-database-http tests/observability.rs::prometheus_graphs_a_window_and_falls_back_to_an_instant`; LogQL's lines newest first: `overterm-database-http tests/observability.rs::loki_reads_lines_backward_and_basic_auth_with_a_user`; a trace's spans and a TraceQL search: `overterm-database-http tests/observability.rs::tempo_searches_and_reads_a_trace_through_v1_where_v2_is_missing` (checks 7, 13, 17, 18) |
| `observabilityScenario` (E2ERunner+Observability) | 17 | kept | `databases::observability`, against `overterm-fakes`' Prometheus, Loki and Tempo: each kind connected and its console opened, Prometheus's metrics and a Loki label's values in the panel, a PromQL query graphed, a dragged span a Custom window earlier first, asked again over it and not refreshed, LogQL's lines newest first, Live putting new lines on top and stopping, a log line's trace opening Tempo's console with its spans, a trace's spans by its id, a saved query listed under its connection and in ⌘K, put in its console and run, ⌘K's console on a connection; a metric completed from the catalog; still to come — the tab named after the query (the Rust console has no result tabs) |

<details><summary>The checks</summary>

- `observabilityScenario`: the fake servers start · \(connection.kind.title) connects · Prometheus lists its metrics · a Loki label's values · the editor · the Prometheus console opens · a PromQL query graphs its series · the tab is named after the query · a dragged span is a Custom window, earlier first · …the graph asked again over it · …and not refreshed: it doesn't move · the Loki console opens · a LogQL query lists its lines, newest first · Live puts new lines on top · and stops when asked · a log line's trace opens Tempo's console · its waterfall: the trace's spans · a TraceQL search lists traces · a metric completes from the catalog · a saved query is listed under its connection · and runs in its console

</details>

## `mongodb` — 23 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `mongoScenario` (E2ERunner+Mongo) | 10 | unit | the console's database first: `overterm-database-mongo src/lib.rs::the_consoles_database_comes_first`; collections and sampled fields: `overterm-database-mongo tests/standin.rs::the_catalog_is_databases_collections_and_sampled_fields`; find's rows, _id first: `overterm-database-mongo tests/standin.rs::finds_come_back_a_row_each_and_the_cursor_is_followed_then_killed`, `overterm-database-mongo src/lib.rs::fields_are_met_in_order_with_id_first`; a nested document and db.'s completion: `overterm-database tests/console_answers.rs::mongo_shell_answers::results`, `overterm-database tests/console_answers.rs::mongo_shell_answers::completion`; a write says what it did: `overterm-database-mongo tests/standin.rs::the_shells_statements_run_and_say_what_they_did`; read-only refused unsent: `overterm-database-mongo tests/standin.rs::read_only_refuses_a_write_before_sending_it` (checks 3, 5, 6, 9, 10, 12, 14, 18–20) |
| `mongoScenario` (E2ERunner+Mongo) | 13 | kept | `databases::mongodb`: the fake mongod, the panel on its own database, the console sorted as asked, the tab's name, a statement said not sent, the read-only console, agents' find and refused write, db_schema |

<details><summary>The checks</summary>

- `mongoScenario`: the fake mongod starts · MongoDB connects · its databases, its own first · on its own database · its collections · a collection's fields, from a sample · the editor · the MongoDB console opens · find's documents are rows · _id first, then each field · sorted as asked · a nested document as the shell writes it · the tab is named for what it did · a write says what it did · and is there · a statement that doesn't read is said, not sent · the read-only console opens · a read-only connection refuses a write · and never sends it · a collection completes after db. · an agent's find comes back as a table · an agent's write is refused · db_schema gives collections with their fields

</details>

## `mongoOps` — 29 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `mongoOpsScenario` (E2ERunner+MongoOps) | 29 | kept | `databases::mongo_ops`: editing a MongoDB result by _id (a field removed, not nulled; _id refused), the preview and Save run one by one, the history; its page — serverStatus, Activity, killOp, the profiler, Sizes, db_activity — no Mongo editing in the Rust crates yet |

<details><summary>The checks</summary>

- `mongoOpsScenario`: the fake mongod starts · the editor · the console runs find · a MongoDB result is offered for editing · its documents are editable, found by _id · a field can be removed, not only nulled · the grid is on screen · the columns · nothing runs before Save · four changes are pending · the grid shows the added document · a removed field says so · the preview is the console's statements · Save asks first, saying it runs one by one · then runs them · the field is gone, not null · and reads the documents again · what ran is in the history · changing an _id is refused, said · MongoDB's page has every part · its overview reads serverStatus · Activity marks this connection's operation · and lists another's, with its user · killOp is how an operation is stopped; nothing ends a session · cancelling sends killOp for it · the profiler off is said, with the line that turns it on · Sizes lists the collection · db_activity tells an agent the same · hidden, it reads nothing

</details>

## `databaseAgent` — 24 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `databaseAgentScenario` (E2ERunner+DatabaseAgent) | 3 | unit | a write refused while agents only read, inside a WITH too, one statement at a time: `overterm-database tests/sql_answers.rs::what_a_statement_says_and_does` (checks 8–10) |
| `databaseAgentScenario` (E2ERunner+DatabaseAgent) | 21 | kept | `databases::database_agent`: the db_ tools offered, names without secrets, schema, query and its history, writes asked, production's typed name, switched off, storage_list and storage_read — no database agent tools in Rust yet |

<details><summary>The checks</summary>

- `databaseAgentScenario`: agents are offered the database tools · db_connections names them · and never a secret · db_schema gives tables with columns · db_query reads rows · what it ran is in the history · db_query takes “statement” for “sql” · a write is refused while agents only read · and a write inside a WITH too · one statement at a time · allowed writes are asked about · and declined, nothing ran · said yes, it runs · db_connections says which is production · a write on production is refused by default, and the agent reads why · allowed, it is asked with the connection's name to type · and without it, nothing ran · with it typed, it runs · switched off, the tools go · and a call says where to switch them on · storage_list gives the buckets · and a folder's files · storage_read reads a file · never the secret

</details>

## `databaseTunnel` — 7 checks

| Part (Swift) | Checks | Sorted | Where, or why |
|---|---|---|---|
| `databaseTunnelScenario` (E2ERunner+DatabaseAgent) | 3 | unit | opened through the tunnel, one ssh closed with it: `overterm-database-drivers tests/drivers.rs::a_connection_behind_a_bastion_is_opened_through_its_tunnel`, `overterm-database tests/tunnel.rs::a_tunnel_opens_once_its_local_end_answers_and_closes_with_its_ssh` (checks 3, 6, 7) |
| `databaseTunnelScenario` (E2ERunner+DatabaseAgent) | 4 | kept | `databases::database_tunnel`: the tunnel saved with the connection without its password, the catalog read and a query run behind it |

<details><summary>The checks</summary>

- `databaseTunnelScenario`: the tunnel is saved with the connection · and its password is not · it opens through the tunnel · and reads the catalog · a query runs on the database behind it · one ssh carries it · closing it ends that ssh

</details>
