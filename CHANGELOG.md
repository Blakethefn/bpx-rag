# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.5.2] - 2026-12-08

### Added

- Optional newest-first date sorting for CLI and MCP search, based on indexed file modification times.

## [0.5.1] - 2026-12-04

### Added

- Opt-in Claude and Codex worker delegation through `bpx_agents` and `bpx-rag agents`, with usage-aware routing, configurable concurrency limits, read and edit modes, persistent results, cancellation, and timeouts.

### Fixed

- Usagewatch evaluates Codex quota freshness using the underlying event timestamp and excludes invalid, stale, future, and pre-reset readings from delegation routing.
- Codex workers no longer create an invalid partial MCP server configuration at startup.
- Standalone CLI workers start in a separate session so they survive termination of the submitter's process group.

### Documentation

- Documented supervisor setup, job submission and result retrieval, opt-in settings, permissions, and worker limitations.

## [0.5.0] - 2026-12-03

### Added

- `bpx-rag usagewatch` reports Claude and Codex plan usage, and tells the current agent to write a handoff note before a limit. Subcommands: `refresh`, `status`, `decide`, `ingest --service <name>`, `run`, and `move`. The daemon starts `usagewatch run` beside the file watcher, using its own executable. Its state lives in `${XDG_STATE_HOME:-~/.local/state}/usagewatch`, and its log is `usagewatch.log` beside `bpx-rag.log`. It is off by default. Set `enabled = true` in `${XDG_CONFIG_HOME:-~/.config}/usagewatch/config.toml` to turn it on. While it is off, the daemon does not poll, `decide` reports quiet, and `move` does nothing. A repo-local `.usagewatch.toml` is ignored. Its mode comes from `USAGEWATCH_MODE`, then `default_mode` in that config file, then `checkpoint`.

- `bpx-rag serve` clients share one detached daemon. A client attaches to the runtime socket or starts a single daemon in its own session. Later clients reuse that process, and closing a client leaves the model and index cache loaded.
- Loaded vector indexes stay cached across source switches. A small exact search no longer drops a still-valid large index. Indexes stay loaded until resident HNSW memory would pass 900 MiB, then the least recently used one is evicted.

### Removed

- Cursor usage is no longer supported. The usagewatch board holds only Claude and Codex, `ingest --service cursor` is rejected, and the `[move] cursor` config key and its default `agent -p` command are gone. A legacy `cursor` key in a config file is ignored, and a cursor entry in an existing board is dropped on load.

### Fixed

- Identifier search keeps the FTS match as the outer loop. SQLite 3.51 probed the identifier table once per chunk.
- Source HNSW sidecars stay current across same-count edits. Change rows that predate this fix get their `source_id` filled on the next database open, without moving the global generation.

### Documentation

- README covers the CUDA CPU fallback, `BPX_NO_GPU=1`, the 30 s and 3-attempt CPU retry, and the watch lease and status file location.
- Public `benchmarks/` folder with the source-stats backfill results, the 1k and 1M synthetic dataset runs, and the scripts that render them.

## [0.4.1] - 2026-11-18

### Added

- Scoped retrieval with hierarchical lookup, backed by source-scoped ANN sidecars, so a search can be limited to one source or path before vector scoring.
- Findings for Rust sources: unused symbols and unreachable files, derived from indexed evidence and read with `bpx_findings`. Names resolve inside the module that can see them. Sealed files keep their findings while other files are incomplete. A file is reported unreachable only when its package root does not reach it.

### Changed

- CLI names. `init` writes a default config when none exists and does not change a file that is already there. `--init` still does that, and a command written after the flag is not run. The source flag on `add`, `sync`, `embed`, and `scrub` is `--source`; `--label` still works. `watch enable` and `watch disable` record the per-source setting and do not start or stop the watcher (`watch on` and `watch off` still work). `eval pool create` generates a relevance-judgment pool and `eval pool import` imports grades. `eval pool --output <file> --key-output <file>` and `eval import-pool` still work. `remove` deletes one source's indexed rows and does not delete files on disk. `scrub` deletes matching index rows and does not delete files on disk.
- The watcher lock and status file sit beside `knowledge.db`. Each process no longer picks its own runtime directory, which could let two watchers run against one database.
- Source statistics are maintained by triggers. Backfill seeds them from coverage sums instead of probing once per chunk.

### Performance

- Scoped vector candidate reads score the file first and use global ANN allowlists for path and language filters.
- Scoped BM25 and language coverage queries are optimized.

### Fixed

- CUDA failures fall back to CPU ONNX. A failed CPU embedder initialization retries after a 30 s cooldown, up to 3 attempts, instead of disabling semantic search until restart.
- Status checks do less IO, and the watcher stops retrying runtime writes when sandbox permissions block them.
- Embedding coverage migration is hardened.
- HNSW replay capacity is reserved before replay.
- Scoped search keeps its isolation, and vector startup loads only the selected source.
- Code titles are truncated on a UTF-8 character boundary. Multibyte characters previously could panic.
- Linux filenames containing backslashes are kept as written, and directory prefixes match without rewriting them.
- The writer lock is taken beside the store it writes.

## [0.4.0] - 2026-11-06

### Breaking changes

Read these before upgrading. Details are under Changed and Removed below.

- **CLI commands are flat verbs.** `knowledge add|sync|status|remove|read` are now `add|sync|status|remove|read`. `knowledge embed-backfill` is `embed`, `knowledge scrub-sensitive` is `scrub`, `analyze-file` is `relate`, and `evaluate` is `eval`. Scripts that call the old names fail.
- **MCP tool names changed.** `bpx_knowledge_add|sync|status|remove|read` are `bpx_add|sync|status|remove|read`, `bpx_file_relationships` is `bpx_relate`, and `bpx_embeddings` is split into `bpx_models` and `bpx_embed`. Client configurations and agent instructions that name the old tools must be updated.
- **The data and config directories are `bpx-rag`, not `bpcontext`.** With only the old directory present, bpx-rag refuses to start and prints the `mv` or `ln -s` command.
- **The database is migrated on first open.** Stop every process that writes the database and back up `knowledge.db` before the first open with this version. Older builds can still open and write a migrated database, because triggers in the file cover their writes. To go back, restore the backup. See "Upgrading an existing database" and "Rolling back" in the README.
- **Symbol lookup is empty for existing sources until each one syncs.** Run `bpx-rag sync --label <label>` once per source after upgrading.
- **Sync behavior changed for unreadable files.** A file that cannot be read is now skipped with a reason instead of failing the sync, and its rows are removed. Failures of the directory walk still fail the sync.
- **`add` removes the source if its first sync fails**, so a failed add no longer leaves an empty registered source.
- **Search runs only against the knowledge store.** The per-project content index, session memory, and the `bpcontext` launcher binary were removed.
- **A build with `device = "cuda"` in its config needs the `gpu-cuda` feature.** Without it, retrieval is keyword-only.

### Added

- Per-file passage cap. `bpx-rag search --max-per-file N` and the MCP `bpx_search` argument `max_per_file` (1 to 50, default 1) control how many passages one search returns from a single file. The default of 1 is the previous behavior, and the output is identical when the option is unset or set to 1. Larger values allow several passages from one file. When the other files cannot fill the limit, the remaining slots take more passages from the same file, in score order. Zero is rejected. The option applies per query and changes only which passages are selected from the existing candidate pool. Ranking, candidate generation, and citations are unchanged.
- Query embedding cache. A process that searches repeatedly reuses the embedding of a query it has already run, instead of running the model again. The cache is in memory and holds up to `query_cache_entries` vectors under `[embeddings]` (default 256; `0` disables it). It evicts the least recently used entry. Entries are keyed by model and exact query text, so a model change never reuses a vector, and failed or invalid embeddings are never cached. Results, ranking, and diagnostics are unchanged. The benefit is for long-running processes such as `bpx-rag serve` and the MCP server. Each CLI command starts a new process and gets no reuse.
- Search diagnostics. Each search reports what every layer did: `ran` with its candidate count, `skipped` with a reason (for example, the candidate pool was full or the query was under three bytes), or `failed` with an error. `--explain` prints these as a `layers:` line. Intentional skips are never warnings. Ranking is unchanged. `--explain` and `bpx_search` with `explain` also put a `Warning: vector retrieval is not running ...` line first when vectors are off (the model is disabled or missing, could not load, or `device = "cuda"` was configured on a build without `gpu-cuda`), because ranking then uses the keyword layers only.
- `eval retrieval` records the layer diagnostics for each query in its case report.
- `eval retrieval --layer-policy` selects the trigram and fuzzy gating policy for evaluation: `current-gating` (the default, and the shipped behavior), `own-pool-gating`, or `unconditional`. Search itself always uses `current-gating`. The alternatives are measured in the local roadmap and are not adopted.
- Watch mode. `bpx-rag watch on|off <label>` turns it on or off for one source (default off, so existing behavior is unchanged). `bpx-rag watch run` runs a watcher in the terminal, and `bpx-rag serve` runs one in the background when a database exists and no other watcher holds it. A relationship-only server creates no database. `bpx-rag watch status` shows whether a watcher is running and each source's state. The MCP tool `bpx_watch` (`on`, `off`, `status`) does the same. A watcher reconciles each source with a full sync when it starts, so changes made while nothing was watching are indexed. After that it reindexes only the files that events name, and it takes the same writer lock as manual sync. A killed watcher is reported as not running, and a restart reconciles again. Only one watcher runs per database.
- Freshness. Each search result shows `freshness: fresh|stale|unknown (basis)`. `fresh (metadata match, content not hashed)` means the file's size and modification time match the index. It does not prove the content is unchanged: an edit that keeps the size and restores the modification time is reported as fresh until the next sync, which compares content hashes. `fresh (hash)` means the content hash matched. A file is `stale` when its content changed (`changed`) or it was deleted (`missing`). It is `unknown` when the source directory is unavailable (`source unavailable`), the file cannot be read (`unreadable`), or the index has no metadata for it yet (`not recorded`). Freshness is checked only for the results that are returned, and it does not hash files or change indexed content. A stale result adds a note to the output. Freshness works with watch mode off.
- Symbol lookup. `bpx-rag symbol NAME` (CLI) and the `bpx_symbol` MCP tool find declarations by name across registered sources and return each match's path and line range. Exact match by default; `--prefix` (or `prefix: true`) matches names that start with NAME. Matching is case-sensitive. Duplicate names are all returned. Symbols are extracted from the Tree-sitter parse that chunking already does, for Rust, Python, TypeScript, JavaScript, and Go, and for other grammars whose declarations expose a `name` field. Files with a parse error and files above 2 MiB have no symbols and keep their chunks.

### Changed

- **Upgrade boundary.** The first open with this version rebuilds the identifier index once: one row per chunk, computed from the stored text. Chunk rows, embeddings, and the embedding generation are not changed, and no file is re-chunked or re-embedded. Stop every `bpx-rag` process that writes the database before the first open (`serve`, `watch run`, and CLI `add`, `sync`, `remove`, `scrub`, `embed`), and back up `knowledge.db`. The writer lock does not protect older builds, which never take it; see the mixed-version notes under Fixed.
- **MCP tool names.** The old names map to the new ones as follows: `bpx_knowledge_add` → `bpx_add`, `bpx_knowledge_sync` → `bpx_sync`, `bpx_knowledge_status` → `bpx_status`, `bpx_knowledge_remove` → `bpx_remove`, `bpx_knowledge_read` → `bpx_read`, `bpx_embeddings` → `bpx_models` (status and download) or `bpx_embed` (backfill), and `bpx_file_relationships` → `bpx_relate`. Client configurations and agent instructions that name the old tools must be updated.
- `max_per_file` is a preferred cap, not a strict one. The CLI and MCP accept 1 through 50, and the library enforces the same range. Zero and larger values are rejected. The default of 1 is unchanged.

- Default search output gains the `freshness:` field on each result line, and a note when a result is stale. Ranking, the result set, and citations are unchanged.
- Sync records each file's modification time before it reads the file's content (`mtime_ns`, `stat_checked_ns`). The first sync after upgrading records these for unchanged files, inside its transaction, with no re-chunking and no re-embedding. Until then those files report `unknown (not recorded)`.
- Source directories are watched only when watch mode is on for them. The `stale_threshold_minutes` and `sync_stale_minutes` settings in the `context` section of `config.toml` are still unused. Stage 7 did not use them and did not remove them.
- Symbol index migration. The first sync after upgrading backfills symbols for each existing source. The backfill reads the files that sync already reads and writes only the symbol rows. It does not re-chunk or re-embed. Until a source syncs, `symbol` reports how many of its files are pending.
- **Symbol lookup is pending after upgrading a database that already has symbols.** The migration adds `symbols_hash` empty and does not stamp existing rows, because older writers may have changed content without updating symbols. The rows are kept, but lookup returns nothing from a source, and reports its pending file count, until that source syncs. Run one `bpx-rag sync --label <label>` per source after the upgrade. Stamping at migration was rejected: it would cite line ranges from files an older writer had edited.
- **Rollback.** Stop every process that uses the database, restore the pre-upgrade `knowledge.db` backup, delete `knowledge.db-wal` and `knowledge.db-shm`, and start the previous binary. Without a backup the previous builds still open and write a migrated database, and the identifier triggers stay in the file. See Rolling back in the README.
- **Breaking:** commands are flat verbs. `knowledge add|sync|status|remove|read` became `add|sync|status|remove|read`. `knowledge embed-backfill` is now `embed`, `knowledge scrub-sensitive` is now `scrub`, `analyze-file` is now `relate`, and `evaluate` is now `eval`.
- **Breaking:** MCP tools use short names. `bpx_knowledge_add|sync|status|remove|read` are now `bpx_add|sync|status|remove|read`. `bpx_file_relationships` is now `bpx_relate`. `bpx_embeddings` is split into `bpx_models` (status and download) and `bpx_embed` (backfill).
- **Breaking:** the data and config directories are `bpx-rag`, not `bpcontext`. When only the old directory exists, bpx-rag refuses to start with an empty store and prints the `mv` or `ln -s` command.
- Search runs only against the knowledge store. The per-project content index and session memory were removed, along with the `bpcontext` compatibility launcher.
- Source scope: `add` takes repeatable `--include` and `--exclude` globs. The MCP `bpx_add` tool accepts `include` and `exclude` arrays. The old single `glob` still works as one include.
- Top search results list the files they link to or are linked from.
- Source status shows how many chunks still have vectors from another model, and names the `embed` command to fix it.
- Fuzzy matching keeps the content vocabulary in memory and reloads it after the database changes. The first fuzzy query in each process pays for the load: about 30 ms with 100k indexed terms and about 200 ms with 500k. The loaded vocabulary uses about 100 bytes per term. Each misspelled word is compared with about 200 terms at 100k, instead of 500 terms from a fixed sample.
- Identifier index. Compound identifiers (`camelCase`, `PascalCase`, `snake_case`, `kebab-case`, and acronym boundaries such as `HTTPServer`) are stored as split words in a new `knowledge_identifiers` table. The first time a database is opened, the table is backfilled from the stored chunk text. This needs no re-indexing and no re-embedding, and existing embeddings are kept.
- Identifier layer. A query whose content words all appear in one chunk's identifier words is reported as the `identifier` layer, in `--explain` output and in the JSON `why.layers`. A single content word does not match. Indexed content is unchanged, and exact identifier search still uses the original content.
- Identifier search checked on an independent prose set (30 queries, 40 documentation files) with no change in ranking, and on a separate identifier set where identifier MRR@10 rose from 0.762 to 0.983. Recall was already at its ceiling on both sets.

### Fixed

- **Identifier index consistency under older builds.** Identifier rows are keyed by chunk rowid. Before this fix, a build without the identifier index could delete a chunk and leave its identifier row behind. SQLite can reuse that rowid, so a new chunk could return the old chunk's words as a match, which gave a wrong citation. The same stale row could make a later sync fail with `constraint failed` for that source until the database was repaired by hand. Triggers on the chunk metadata table now delete a chunk's identifier row when its metadata is deleted, and queue new metadata rows for indexing. Triggers live in the database file, so older builds that insert and delete chunks through the same table are covered as well. The version 2 migration rebuilds every identifier row from stored text, which also removes rows left by earlier builds. Queued chunks are indexed by the next open or sync by a current build. A current process that was already running when an older build wrote new chunks does not match them in the identifier layer until it reopens the database or syncs. Chunks written by older builds are queued the same way, so they are indexed in the identifier layer when a current build next opens or syncs the database.
- **Symbol lookup never cites stale line ranges.** Symbol rows now record the content hash they were extracted from. When an older build changes a file's content without updating its symbols, lookup omits that file's symbols and `symbol` reports the file as pending until the next sync rebuilds them. Sync rebuilds them from the content it reads, without re-chunking or re-embedding.
- **One undecodable file no longer blocks its source.** A text file that is not valid UTF-8 is skipped and reported with its reason, for example `not valid UTF-8: invalid utf-8 sequence of 1 bytes from index 3`. The other files sync normally. If the file was indexed before, its rows are removed in the same transaction. The file is indexed again once its content is valid, including under watch mode, which reindexes it when the file changes. The sync summary and `watch status` list the skipped files. Binary detection is unchanged: a null byte still marks a file as binary and it is not reported.
- **An unreadable file no longer blocks its source.** A file that cannot be opened or read (permission denied, an I/O error, or removed since the walk) is skipped and reported with its reason, for example `unreadable: Permission denied (os error 13)`, under the same policy as invalid UTF-8. The other files sync normally, and the sync summary and `watch status` list the skipped file. If the file was indexed before, its rows are removed in the same transaction, because the index can no longer be checked against it. It is indexed again once it can be read. Under watch mode the source stays in `watching` instead of going to `error` with backoff. A failure of the directory walk itself, such as a directory that cannot be listed, still fails the sync, since the files inside are unknown and skipping them would delete their rows. This replaces the earlier fail-closed behavior, which aborted the whole sync and, under watch mode, put the source in `error`.
- `remove` is one transaction. A failure part-way through removing a source (for example, between deleting its chunk rows and its metadata) used to leave metadata with no chunk rows, or chunks with no source. It now rolls back and leaves the source exactly as it was.
- A starting watcher no longer exits because `watch status` probed the lease at the same moment. `watch status` and `serve` check for a running watcher by taking the exclusive lease for an instant. A watcher that tried for the lease in that instant concluded that another watcher was running, printed `A watcher is already running ... (pid unknown)`, and exited 0 with nothing watching. It now retries for up to one second (`lease_wait`) before reporting another watcher, and a real watcher still holds the lease for as long as it runs. This was the cause of the intermittent `watch_cli` failure `the watcher never reported watching`, which earlier notes attributed to inotify limits.
- A failed first sync no longer leaves an empty registered source. `bpx-rag add` and `bpx_add` register the source and run its first sync together: if the sync fails, the source and any rows it wrote are removed and the original error is returned, so a retry under the same label works. Before, the source stayed registered with 0 files and `last sync: never`, and the retry was refused with `a knowledge source named '<label>' already exists`. A duplicate label is still refused with that message and leaves the existing source untouched. If the process is killed between registration and the end of the first sync, the empty source remains; `bpx-rag remove <label>` clears it.
- Opening an up-to-date database no longer takes the write lock. The embedding-state row is now inserted only when it is missing, because even an `INSERT OR IGNORE` that inserts nothing takes SQLite's write lock. Before, every open (and so every search, which opens the database) failed with `database is locked` after the 5 second busy timeout whenever another process held a write transaction, even with nothing to change. The same was true of the previous release. Earlier notes in this file and in the README that said a search never writes were wrong and are corrected: an open that has work to do (a migration, or identifier rows queued by an older build's writes) still takes the write lock, and a search drains that queue. Fuzzy matching's vocabulary table is created with the schema, not on the first fuzzy search.
- `--max-per-file` and `max_per_file` are rejected outside 1 through 50 by every surface. Before, the CLI accepted any value of 1 or more.

- A stored embedding that contains a NaN or infinite value fails the search with an error. The exact vector search used to pass such a score to its sort, which panicked inside the standard library. Finite embeddings are unaffected, and the approximate index already rejected non-finite vectors when it loaded them.
- A failed query embedding is reported in the search output as a warning. Lexical results still return.
- Corrupt knowledge rows fail the query instead of being skipped or defaulted. BM25 and trigram search used to drop any row that failed to decode, and malformed line numbers became `0`. Vector search now rejects an embedding whose length does not match the query dimension, instead of scoring a truncated vector. Malformed chunk metadata, source enrichments, and wikilink metadata during sync are reported as errors.
- Creating the vocabulary table for fuzzy matching no longer ignores its own errors.
- Unknown enrichment names are rejected when a source is added.
- Status no longer double counts chunks that have vectors from more than one model.
- The store directory is created owner-only, and the database file is restricted to its owner on Unix.
- The CUDA wrapper no longer carries machine-specific paths. Those move to the untracked `scripts/bpx-rag-cuda.env`.
- Sync inserts files in path order, so chunk and file rowids no longer depend on hash-map order. Rowids break ties in search, so repeated syncs of the same tree now rank the same way.
- Fuzzy matching reads vocabulary terms in sorted order. Before, the term sample depended on SQLite's scan order, so corrections could change between runs.
- Fuzzy matching searches the whole vocabulary. Before, only the first 500 terms in sorted order were candidates, so a misspelled word whose correct term sorted late (for example `zookeepr`) was not corrected once the index held more than 500 terms.
- Fuzzy matching leaves a query word unchanged when it already matches an indexed term, including when the only difference is case. Before, `Cat` was rewritten to `cat`, which added duplicate fuzzy hits.

### Removed

- Session content index, search-memory learning, and the `bpcontext` launcher binary.
- Unused helpers and the knowledge graph's multi-hop and link-count API. Graph queries use one filtered lookup.

### Internal

- The build has no warnings.
- Code is organized by feature: `search/`, `knowledge/` (with `query/`, `sync/`, `ann/`, `schema/`, `links.rs`, `scope.rs`), `chunk/`, `embed/`, `relations/`, `eval/`, and `mcp/`.
- Inline test modules live in sibling `tests.rs` files.

## [0.1.0] - 2025-04-02

### Added

- CLI with commands: `serve`, `hook`, `execute`, `search`, `index`, `fetch`, `promote`, `stats`, `sources`
- MCP server over JSON-RPC stdio with 8 tools (`bpx_execute`, `bpx_execute_file`, `bpx_batch_execute`, `bpx_search`, `bpx_fetch_and_index`, `bpx_index`, `bpx_promote`, `bpx_stats`)
- SQLite FTS5 indexing with semantic chunking
- Multi-layer search: BM25, trigram, and fuzzy matching
- Head/tail preview generation with configurable ratio
- URL fetching with HTML-to-markdown conversion and caching
- Claude Code hook support (pretooluse, posttooluse, precompact)
- Session-scoped databases with automatic cleanup
- Context savings tracking and stats
- TOML configuration with `--init` scaffolding
- Obsidian/TaskVault integration via `promote` command
