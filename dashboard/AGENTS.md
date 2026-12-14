# dashboard/AGENTS.md

Path-specific rules for `dashboard/`. Root [AGENTS.md](../AGENTS.md) applies too.

## Types and contract

- Backend shapes come only from `src/app/generated/`, imported explicitly. No wrapper files that re-export them. Angular-only types live apart
- No `any` (lint), no weakened types. Narrow with discriminated unions instead of `as` (review)
- Decide on a `BackendFailure`'s or `Failure`'s `kind`, never on `.message` (lint `messageDecisions`)
- Transports reject only with a `BackendFailure`, except an aborted call, which rejects with the signal's `reason`; a call aborted before it is sent sends nothing. Validate runtime messages with `decodeRuntimeMessage` before use

## Patterns

- Keep existing Angular patterns unless the task asks for a redesign. Use Angular Material, CDK or a maintained library before a custom component
- State that survives a reload or is linkable lives in the URL: routes for views, query parameters for filter, range and settings. Components navigate and services read the router. Transient UI state stays in services
- Browser APIs, observers, listeners, timers and router state use `@signality/core`. Hand-write only where it has no composable, with a comment saying why. It is pinned exactly while 0.x; read the release notes before bumping
- One root date adapter, `provideDashboardDates()`. No component provides its own
- Path URLs, not hash URLs
- Deep links are untrusted. Open them through `DeepLinkService.open`, which validates them; they only navigate
- Plain flow lists use `appAutoAnimate`. Keyed, code-placed items use `components/list-motion/`. Motion runs only under `prefers-reduced-motion: no-preference`

## Styles

- Use named breakpoints (`ui.down('phone')`, `BreakpointState`), never raw width queries where a name exists. `breakpoints.test.mjs` checks only SCSS/TS parity. Use `var(--content-max-width)` for content caps
- Hover goes through `ui.hover`. A scroller sets `overscroll-behavior` per axis. Text in a field people type in is at least 16 px without hover (`ui.field-text`). Keep pinch zoom. Surfaces stay inside the safe area (`touch-styles.test.mjs`, layout specs)
- Every theme's text meets WCAG AA (4.5:1), and so does the accent used as text. The brand mark meets 3:1. Register theme IDs and labels in `THEMES`, include dark IDs in `DARK_THEMES` and define the tokens in `src/styles.scss` (`theme-contrast.test.mjs`)
- Switches stay at least 3:1 off and on in every theme, with a touch target of at least 44 px (layout specs, `pnpm dashboard:test:layout`)

## Accessibility

- Template lint requires key events with click and mouse events, focus support on interactive elements and associated labels
- While the details are open (a modal at every size), the header, sidebar, main content and skip link are `inert`. Content leaving through navigation is `inert` at once
- The details and a page that enters focus their title through `viewChild`, never a document query. Dialogs keep their own `autoFocus` (the release notes: `first-tabbable`, `restoreFocus`). Closing gives focus to the layer it uncovers (`TopLayer.whenExposed`). If the leaving page held focus, focus goes to whatever now owns it, never to the page behind
- Announce with CDK `LiveAnnouncer` or a live region that holds only text, never its button

## Shortcuts

- Registry ownership: [shared-contracts.md §8](../docs/plans/shared-contracts.md#8-shortcut-registry-ownership-r-f14-step-10-nf-6-in-step-10a). `models/shortcuts.ts` is the one table. Only `ShortcutService` listens for keys on document or window (`shortcut-listeners.test.mjs`)
- In fields and typeahead widgets only `whileTyping` chords fire. Inside dialogs, `modal` layers or `inert` nothing fires, except `?` closing the shortcut help. Auto-repeat and composition run nothing
- With Single-key shortcuts off, character chords disappear from the keys, the key tags, `aria-keyshortcuts` and the help. The macOS menu does not change
- A control with a key carries `[appShortcut]` or a binding, `aria-keyshortcuts` and `<app-key-tag>`
