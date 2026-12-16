# UI decision map for the next version: decisions of 2026-11-21

These decisions settle the points where the UI records were unclear or disagreed: U1–U19 in a private note, plus the browser shortcut design in a private note.

The next version's UI is a **mix**, not one mockup:

- **A** is the backbone.
- **C** contributes its calendar look, review cards, draft screen and several agent pieces.
- **B** contributes its selection bar now and ⌘K later.
- Later decisions cover the native app and the phone.

The original A/B/C mockups in `docs/mockups/ui-directions/` and the record in `docs/open-decisions-design.md` are history and stay untouched. Updates add a "decided" layer beside them.

## Terms

- **Draft**: a write that is prepared but not yet written. It comes from the AI agent or from you ("Save for later"). It is kept locally for 7 days with its origin, never with tokens. When opened, it is prepared again with a fresh preview, and it is written only once you confirm. _Avoid:_ pending plan, queued action.
- **Review view**: the view in the sidebar's Work group (from A) where drafts wait for a decision. Its nav item carries the badge. _Avoid:_ inbox, tray.
- **Direction mix**: the recorded UI choice: A's backbone with C's calendar look, review cards and AI pieces, and B's ⌘K later, plus the decisions below. _Avoid:_ "direction A", "the chosen mockup".

## Why

The app is growing from an activity log into a tool that searches and writes to work systems, tracks time and is driven by an AI agent. The user picked parts from all three mockup directions. Several records disagree, and a worker briefed with "A was chosen" nearly overwrote the history. This document fixes which part comes from where, so the plans and mockups can be brought up to date and the next version can be built from them.

## Locked decisions

### Q1: What moves from C into the Review view

| Option                                  | User experience | Correctness | Risk  | Cost  |
| --------------------------------------- | --------------- | ----------- | ----- | ----- |
| Cards only                              | mixed           | good        | good  | good  |
| **Cards plus C's draft-opening screen** | good            | good        | mixed | good  |
| All of C's review experience            | good            | mixed       | poor  | mixed |

**Decision: C's review cards plus C's draft-opening screen.**

- **The cards:** what, where, why, who asked; Review / Discard.
- **Opening a draft** highlights its sources on the calendar, shows the agent's reason labelled as model text, lists "Sources it used", and shows a re-checked preview.
- **Waiting for the tray:** the agent activity feed, the status line and Pause stay with C's deferred docked tray.

Why the other options lost:

- **Cards only** loses the screen where you judge whether to trust the agent.
- **All of C** brings supervision features (feed, status, Pause) that belong to the deferred tray. They need a live connection state the first agent step does not build.

### Q2: Calendar block patterns

| Option                                          | User experience | Correctness | Risk  | Cost |
| ----------------------------------------------- | --------------- | ----------- | ----- | ---- |
| **C's grammar wins; meetings get another mark** | good            | good        | mixed | good |
| Keep meeting marks; other patterns for time     | mixed           | good        | good  | good |
| Lanes separate the meanings                     | mixed           | mixed       | mixed | good |

**Decision: solid / hatched / dashed mean done / booked / drafted time everywhere.** Tentative meetings become a lighter fill with a small label. Free meetings get a faint outline without dashes. This replaces today's marks, where tentative is hatched and free is dashed (`_calendar-shared.scss:240–253`).

Why the other options lost:

- **Other patterns for time** break the consistency C's look was adopted for.
- **Lanes** don't fix the pattern collision; see Q11 for lanes.

Risk: people relearn the tentative mark once.

### Q4: Browser keys

| Option                                                                 | User experience | Correctness | Risk  | Cost |
| ---------------------------------------------------------------------- | --------------- | ----------- | ----- | ---- |
| **Desktop chord without ⌘, plus P/N/T; no g sequences; no Export key** | good            | good        | good  | good |
| GitHub/Gmail style with g sequences                                    | mixed           | mixed       | mixed | good |
| The designer's table plus E for Export                                 | mixed           | good        | mixed | good |

**Decision: the designer's table.**

- **The browser keys:**

  | Command                                                        | Key             |
  | -------------------------------------------------------------- | --------------- |
  | Collect                                                        | `R`             |
  | Timeline, Day, Work week, Week                                 | `1`–`4`         |
  | Settings                                                       | `,`             |
  | Filter                                                         | `/`             |
  | Previous / next / today in the calendar (new `calendar` scope) | `P` / `N` / `T` |
  | Previous / next event in the details (new `details` scope)     | `P` / `N`       |

- **One table:** each is an alternate chord on the existing table entry. Every existing chord stays.
- **Desktop app:** the same keys work there, and the macOS menu doesn't change.
- **No key:** Back has none, because the browser's Back does it. Export and Copy Link have none, because a single press would write a file or overwrite the clipboard.

Why the other options lost:

- **Sequences** need a pending state, a timeout and a hint, and `aria-keyshortcuts` cannot express them.
- **An Export key** risks writing files by accident.

### Q7: Whose drafts wait in Review

| Option                                                   | User experience | Correctness | Risk  | Cost |
| -------------------------------------------------------- | --------------- | ----------- | ----- | ---- |
| Agent drafts only                                        | mixed           | good        | good  | good |
| **Both: Save for later in write dialogs, origin marked** | good            | good        | mixed | good |

**Decision: both.**

- Every write dialog gets "Save for later".
- Review lists your drafts beside the agent's, each marked by origin.
- Both share one draft store, the same 7-day expiry, the same fresh preview and the same confirm.
- Risk: your own drafts are text on disk for 7 days, like the agent's.

Why the other option lost: agent drafts only means two kinds of unfinished writes with no common place.

### Q9: "Not logged yet"

| Option                               | User experience | Correctness | Risk  | Cost |
| ------------------------------------ | --------------- | ----------- | ----- | ---- |
| **Core computes it, DTO carries it** | good            | good        | good  | good |
| The dashboard computes it            | good            | mixed       | mixed | good |

**Decision: core computes "not logged yet" per day** from attendance and time entries, next to the time suggestions, and sends it in the DTO. The dashboard only shows it.

Why the other option lost: it combines sources, it would change with the source filter, and it belongs with the suggestions, which already live in core.

### Q11: Lanes in the calendar column

| Option                                                                 | User experience | Correctness | Risk  | Cost |
| ---------------------------------------------------------------------- | --------------- | ----------- | ----- | ---- |
| **Lanes in Week and Work week once Time exists; Day keeps one column** | good            | mixed       | mixed | good |
| No lanes                                                               | mixed           | good        | good  | good |
| Lanes everywhere                                                       | mixed           | mixed       | mixed | good |

**Decision (the user's call, against the recommendation of no lanes):**

- Once the Time view exists, the Week and Work week views draw C's lanes: activity, plus booked time with its drafts.
- The Day view keeps one wide column with the patterns only.
- The step 11 grid needs a lane concept at that point.

Why the other options lost:

- **No lanes** makes unlogged gaps harder to see in the multi-day views.
- **Lanes everywhere** wastes the Day view's width.

### Q14: Phone bar in the browser

| Option                                                          | User experience | Correctness | Risk | Cost |
| --------------------------------------------------------------- | --------------- | ----------- | ---- | ---- |
| **Grouped bar: Timeline · Calendar (switch inside) · Settings** | good            | good        | good | good |
| Browser keeps today's five tabs                                 | mixed           | mixed       | good | good |

**Decision: the browser gets the grouped bar too.**

- It shows Timeline · Calendar · Settings, with a Day / Work week / Week switch inside Calendar.
- The desktop app adds Work when the Work group exists, giving Timeline · Calendar · Work · Settings (native 14).

Why the other option lost: it means two phone layouts and two ways to reach a view.

### Q17: Writes over plain http

| Option                                       | User experience | Correctness | Risk  | Cost |
| -------------------------------------------- | --------------- | ----------- | ----- | ---- |
| Warning plus second confirmation             | good            | good        | mixed | good |
| **Writes refused on http, except localhost** | mixed           | good        | good  | good |
| No difference                                | good            | mixed       | poor  | good |

**Decision: a connection whose URL is plain `http`, other than localhost, can read but never write.**

- It is one typed rule with no new setting. The mockup's `insecure = true` is dropped.
- The source's Access section says why writes are off.

Why the other options lost:

- **A warning** still lets a write be changed in transit.
- **No difference** ignores that risk.

Cost: an internal http server needs TLS before writes work.

## Routine choices

- **Q3, day header:** logged-of-present on the main line with its amber bar, or "of tracked span" without attendance. Meeting time (with tentative extra) becomes a small second line.
- **Q5, the single-key switch:** "Single-key shortcuts" in a Keyboard card in Settings › General.
  - It is on by default and stored on the device like the theme.
  - It turns off every unmodified character key, `/` and `?` included (WCAG 2.1.4).
  - Escape and the ⌘/Ctrl chords keep working. Key tags, `aria-keyshortcuts` and the help drop the keys that are off.
  - The same card has a "Keyboard shortcuts" row that opens the help on every device.
- **Q6, layouts:** letters match by physical key (`KeyboardEvent.code`), punctuation by the character typed. This also fixes ⌘R on non-Latin layouts.
- **Q8, phone write confirmation:** a page, like the details. It slides in, Back cancels it and it stays in history. There is no sheet anywhere.
- **Q10, Review actions:**
  - **Edit:** opens the regular write dialog filled in; saving replaces the draft.
  - **Discard:** leaves an audit line in Logs (what, origin, when).
  - **No longer valid:** a grey card shown when the fresh preview refuses the draft, with its reason as a typed kind; only Edit and Discard remain.
- **Q12, Stack in Work items:** a merge request opened in Work items shows the same shared Stack section (step 16), computed on open for that item within the budget rules.
- **Q13, agent pieces from C now:**
  - a calendar legend for done / booked / drafted and the meeting marks;
  - "No agent connected · Set up" in Review, linking to the AI access setting;
  - a "from agent" badge on agent drafts and on the agent's confirmed writes in the timeline.

  Not now: the agent status line, which waits with the tray.

- **Q15, Access:** a section in the source pane, as generic read step choice 6 decided. There is no sidebar access summary; a small AI badge shows on the source chip only when AI access is on.
- **Q16, AI access before any agent can connect:** stored and enforced from the first read step, but shown in Access only once an agent can connect (the MCP transport). Until then Access shows search, open and writes.
- **Q18, names and look:** "Review" everywhere, with the badge on the Review nav item; "Inbox" leaves the plans. Multi-select uses B's selection bar look in every view.

## Verified facts

- `docs/open-decisions-design.md` records the following:
  - A as the backbone, with C's calendar look and review cards, and B's ⌘K later.
  - Full C rejected for its docked tray (it folds the sidebar to icons at 1280 px) and its agent-first build.
  - Agent drafts saved for 7 days.
  - `rmcp` approved.
  - AI access per connection: Off / Read only / Read and prepare changes, with Advanced.
  - The docked tray deferred.
- Today's calendar draws tentative meetings hatched and free ones dashed (`_calendar-shared.scss:240–253`).
- The shortcut help dialog exists (`components/shortcut/shortcut-help-dialog`), built from the table and grouped by scope. It opens only with `?` or from the macOS Help menu.
- Layouts-design's "option A" (routes and slots) is not mockup direction A.

## Risks

- The tentative mark changes meaning for existing users (Q2).
- Lanes (Q11) halve the width per lane in Week views where titles already truncate; the grid needs a lane concept.
- Your own drafts and agent drafts keep request text on disk for 7 days.
- Writes on internal http servers are refused until they get TLS (Q17).
- The AI access policy is enforced before any agent can connect, so its tests carry it alone until the MCP step.

## Deferred

- C's docked agent tray, with the activity feed, agent status line and Pause. Reopen if the agent is supervised all day.
- B's ⌘K command bar, after the actions exist, on top of the shortcut registry.
- `g` key sequences, if users ask for them. The design records what adding them would cost.
- Desktop chords and View-menu items for previous / next / today.

## Open threads

- Cleanup that the plan worker does without asking:
  - the stale merged-plan rows (N-1 "one extra phone button", §8 items 7–9, N-15);
  - "option A" naming both the layout and the mockup direction;
  - the two lines in `provider-actions.md` (:678, :898) that name "direction A", which become "the direction mix".
- Building: browser shortcuts after step 11's Z. The rest of these decisions apply when the generic read step, Time and Review are built.

## A2UI evaluation, 2026-11-22

The user approved six additions from a private note §7. A2UI itself is not adopted (its §6). They are added to `docs/plans/provider-actions.md` (PA); nothing above changes.

- **P1, reason and sources** (PA §5, "Agent requests in the desktop", item 7): `request_write` carries `reason` (plain text, 500 characters) and `sources: Vec<EntryRef>` (at most 20). Core resolves them against the agent's projection when it prepares and opens the draft; the draft DTO carries core's titles and times, never the agent's. They sit on `request_write`, not in `WriteRequest`, which every origin shares; `AgentEntry` needs an `id`.
- **P2, "who asked" is agent text** (PA §7, Drafts and the Review view): "You asked: …" is shown in the "Text from the agent" styling; a draft you saved shows "Saved by you", from `origin`.
- **P3, tool schemas from the Rust types** (PA §9, phase 1b): input and output schemas from `AgentRequest` and the agent response types, with a text fallback; check `rmcp`'s `schemars` first.
- **P4, no agent-generated UI** (PA §10, Decided, item 7), with the revisit triggers inline: an in-app agent conversation, rich views in the agent host that a fixed MCP App cannot serve, Activity Log as a remote A2A agent, and the ecosystem prerequisites. Not in `docs/open-decisions-design.md`, which is one round of 2026-11-17 without dated entries.
- **P5, rich views in the agent host stay open** (PA §7, beside the line deferred with C's tray): a plain MCP App with a fixed `ui://` view first, never a confirm.
- **P6, the gesture rule for `open_url`** (PA §7, Action bar): only from a direct user activation in the app; a dashboard test pins it.
