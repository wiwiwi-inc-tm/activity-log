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

## Cache (`cache/`)

- One file per connection and verified principal (`cache_scope`). Without a verified identity, or with a query or fragment in a configured URL, the connection is collected uncached
- Entries collected under one `CollectionKey` are never carried, kept or shown under another (`runtime/keys/`)
- Files live in the OS cache folder (`ACTIVITY_LOG_CACHE_DIR` overrides it), never the working directory. A folder failing `Folder::check_private` is neither read nor written, and it is checked again under the lock
- Write each chunk under `{file}.lock`: re-read, merge only its days (newer `fetched_at` wins, ties keep the stored day), publish. Leave alone a file that does not decode or is of a later version
- Annotations (`annotate`) are never cached
