# core/AGENTS.md

Path-specific rules for `core/`. Root [AGENTS.md](../AGENTS.md) applies too.

## Remote APIs

- Jira, GitLab, GitHub and Figma reach their servers only through their `*Api` types over `provider/remote_api::RemoteClient`
- Each value is one path segment (`path_segments_mut`) and query values go through `query_pairs_mut`, never `format!`
- Credentials go only to the configured origin: same scheme, host and port. A redirect is followed only within that origin, so `http` stays within an `http` origin and an `https` origin never moves to `http`. Any other redirect stops. A request to another origin is never sent
- GitHub derives and pins its REST and GraphQL origins from the configured web origin ([ADR 0007](../docs/adr/0007-github-api-origin.md))
- A URL holding user info leaves the connection not configured, and no request is sent
- A server's error text reaches people only through `remote_error`'s sanitizer (`clean_message`: `remote_message` for an error body, `QueryRefusal.message` for GraphQL errors, whose typed codes and paths stay in `QueryRefusal.errors`). Read at most part of the body, keep only the server's explanation fields, redact secrets, drop credentials, query and fragment from URLs, escape control and bidirectional characters, cut to 300 characters. Transport failures get fixed messages without the URL
- A remote failure is classified by `ApiError` kind and status, never by its text

## Retry and offline collection

- `ApiError::problem` and the retry decision share one rule for a busy server. It answers with 429, 503 with a readable `Retry-After`, 403 with a readable `Retry-After` or `X-RateLimit-Remaining: 0`, or a GraphQL `RATE_LIMITED` error. A busy response takes precedence over a confirmed OAuth or GraphQL scope error. A busy check reports `throttled` and keeps the account key. It is unavailable unless the host can use the offline fallback below. A busy collection shows as degraded with `throttled`.
- `core/src/provider/backoff/` keeps positive `Retry-After` waits in memory per connection and verified account, or under the unverified credential or Calendar feed. Each CLI run has its own state. Each remote send and retry needs admission. The shared client checks redirect origin and hop limit first. Calendar rejects a downgrade first, then checks admission before applying the default redirect policy. Busy HTTP headers count at receipt. Both GraphQL paths use that same instant when the body confirms `RATE_LIMITED`. Overlapping waits can only extend the deadline. Seconds beyond `u64` stay unbounded. Zero, malformed values and a bare 429 start no wait. No background work starts at expiry.
- `runtime/host/` issues an `Issued` handle under the state lock for each check generation. Check, collection and annotation futures scope their clients to that handle. A replaced check cannot send again. An admitted request can still finish. A reply for a known account counts against that account even if another account has since verified. Replacement credentials may verify, including on repeated edits while unverified. The same verified account resumes its outstanding wait. Changing the effective API base or replacing the feed link, removing the connection or ending the process discards the corresponding waits. Equivalent addresses and label edits that preserve the connection ID keep its waits. Without an explicit `name`, a label edit can change the ID because the config reader derives the name from the label.
- A check remembers a positive wait through its one permitted short retry. If it ends unavailable with `throttled` and no identity evidence, even after the wait expires, the host may reuse only a usable check under the same collection key. That run remains offline, can read fresh matching days or carry allowed rows, and never fetches, writes days or annotates. The failed check stays visible. After expiry, the next collection selecting the connection starts or joins one check before online work. **Check again** also respects live waits. A different account or denial evicts the previous account's entries before collection.

## Calendar feed

- The configured feed URL is a secret. `collect/calendar/feed/` is its own boundary. It refuses every HTTPS-to-HTTP hop with a host-only typed error, follows upgrades and same-scheme redirects within the normal limit, sends no referrer, and keeps only the original host in errors and diagnostics

## Secrets (`vault/`)

- `DataKey` is never printed or logged. Structured saves seal new secrets before writing them. The editor follows the separate rules under Settings
- Binaries build `Secrets` once (`desktop`, `cli`, `api`). Builds with the `test-support` feature have no OS store and use only `ACTIVITY_LOG_SECRET_KEY_FILE`. Use `tests/real_secret_store.rs` with `real-store-tests` only on its own item, never the config key. On macOS it requires its own keychain file. Windows and Linux require `CI=true` and `ACTIVITY_LOG_REAL_STORE_TESTS=1` on a CI runner

## Files

- Write private state only with `platform::private_file::Folder::replace`. A failed replace names its step and leaves the target as it was. Refuse an unprotectable location before writing
- Keep each reader's own checks. `config.toml` is read whatever its owner: by `settings::read_config_bytes`, by `Folder::read` under the write lock, and by `Folder::read` for the `config edit` snapshot. Each calls `warn_if_shared`. Only the first successful read per process, including an editor read, checks access. It warns only if `readable_by_others` returns `Ok(true)`. Owner-only reads (`Folder::read_owner_only`) for the key file and the Figma book. `cache/state_file` for the cache. `private_file::owned_by_user` on the opened handle for the 0.0.7 import. Bounded, non-following, owner-checked reads (`read_owned_input`) for Figma's desktop tab snapshot

## Settings (`settings/`)

- Every writer of `config.toml` takes the same interprocess lock, reads the file again, checks for conflicts and validates the result before publishing. Readers never lock or write
- Structured saves use the `settings::edit_config` protocol. Check the writer's `Precondition` against the fresh read. Refuse a changed binding without the secret (`BindingChanged`) and a new secret with nothing to bind it to (`SecretUnbound`)
- `config edit` runs the editor on a private copy outside the lock. Publish changes only if the original file is unchanged. For newly typed secrets, request the key before locking. If no key is available, save the typed plaintext with a warning. A changed binding leaves the old sealed value unusable and warns the user to enter the secret again
- Without an OS config folder or an explicit path there are no sources and every save fails. Nothing falls back to a temporary folder

## Collectors

- `core/src/collect/git/`: `discovery/` finds repository paths and opens them with strict trust checks. `identity/` resolves and matches emails across connections. In `history/` the commit walk starts from every readable ref (`walk_roots`; one that cannot be read or peeled is skipped, with one warning per repository), and from `refs/stash`, the refs under it and symbolic refs that lead to them (`names_a_stash`) at their first parent, where that commit can be read (a shallow or partial clone may lack it: skipped and counted in the same warning): a stash's own commits (work in progress, index, untracked files) are no history, what it was made on is, also once no branch holds it (WSL's script excludes those refs and the refs and `HEAD` that lead to them through symbolic-ref chains, adds the readable first parents, and reports an unreadable one, `UnreadableStashBase`, for the same warning). Only the newest stash's base is a root: a commit reachable only through an older stash's base (its branch deleted) is not in the history. The local walk currently misses commits reachable only from a detached `HEAD`. WSL includes detached `HEAD` through `git log --all` and checks it separately for tips older than `--since`. `stash/` reads live stashes separately (`collect_stashes`): the stack is the `refs/stash` reflog, read forward, one entry per distinct stash commit with its newest message, dated by its author time (when it was stashed) and kept by author and range like commits, none where there is no reflog; a stash read that fails warns once per repository and costs none of its commits. Only stashes still on the stack exist: git keeps them until they are popped or dropped and records nothing of an apply, pop or drop, so there is no "unstashed" event. WSL connections read no stashes yet
- `core/src/collect/figma/`: collects the verified Figma principal's versions, autosave checkpoints, comments and replies from pasted links or keys, desktop tabs, and configured team folders. Each connection checks all missing or stale days before its first fetch. If they include yesterday or today in UTC, it reuses a complete tree for 24 hours and lists each folder’s files once. Otherwise it discovers only missing teams. A failed or paged listing preserves the old tree.

## Cache (`cache/`)

- The runtime normally fetches only missing or stale days, in contiguous chunks of up to 92 UTC days by default, newest first. Same-range requests join unless `force` upgrades a normal run. Rechecks and config installs restarting that active refresh preserve its mode. A different range replaces the run.
- One file per connection and verified principal (`cache_scope`). Without a verified identity, or with a query or fragment in a configured URL, the connection is collected uncached
- Entries collected under one `CollectionKey` are never carried, kept or shown under another (`runtime/keys/`)
- Files live in the OS cache folder (`ACTIVITY_LOG_CACHE_DIR` overrides it), never the working directory. A folder failing `Folder::check_private` is neither read nor written, and it is checked again under the lock
- Write each chunk under `{file}.lock`: re-read, merge only its days (newer `fetched_at` wins, ties keep the stored day), publish. Leave alone a file that does not decode or is of a later version
- Annotations (`annotate`) are never cached
- `CollectedBatch` couples entries with `Omissions` by UTC day, including empty days. Keep both together through cache writes, same-key carry and eviction. Cache v8 accepts days without evidence. Only `partialResponse` caps freshness at 15 minutes. `RunReport::project` lists distinct reasons per connection in optional `meta.incomplete` for the displayed days, independently of `pending`. The dashboard and CLI warn without changing exports.

## Update contract

- An `installUncertain` failure always has a `null` offer.
