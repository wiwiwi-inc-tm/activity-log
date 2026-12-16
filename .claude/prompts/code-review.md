# Code review

Compare the current branch with `main`. Rate each area pass, nit or issue. Explain every nit and issue.

## Correctness

- Does the code do what the PR or commit description says?
- Are edge cases handled (empty collections, missing env vars, network errors)?
- Are there off-by-one errors, unchecked unwraps, or silent failures?

## Architecture and boundaries

- Shared domain types live in `core/src/model/`, not duplicated in `api/` or `cli/`.
- Reusable logic belongs in `core`, not copied across crates.
- Angular consumes only generated DTOs from `dashboard/src/app/generated/`. Never hand-write backend types.
- No thin compatibility or re-export wrapper files.

## Type safety

- Rust: no unnecessary `.unwrap()`, `.clone()`, or `as` casts.
- TypeScript: no `any`, no weakened types, prefer discriminated-union narrowing over `as`.
- Generated DTO contract is not manually edited.

## Tests

- Rust tests are colocated (`mod.rs` + `tests.rs` in the same directory).
- New logic has at least one happy-path and one error-path test.
- Existing tests still pass (`pnpm verify`).

## Api and wire compatibility

- Public API fields preserve wire compatibility unless the task explicitly changes the contract.
- If the contract changed, `pnpm types:generate` was re-run and the generated Angular types are up to date.

## Style and naming

- Follows existing patterns (namespaced scripts, module layout, comment policy).
- Comments only where behavior is non-obvious.
- No leftover TODOs, debug prints, or commented-out code.

## Security and config

- No secrets or tokens committed.
- Check new environment variables against the [environment table](../../core/README.md#environment-variables).

## Summary

Record each verdict in the table.

| Area         | Verdict | Notes |
| ------------ | ------- | ----- |
| Correctness  |         |       |
| Architecture |         |       |
| Type Safety  |         |       |
| Tests        |         |       |
| Wire Compat  |         |       |
| Style        |         |       |
| Security     |         |       |

Then list any blocking issues and suggested follow-ups.
