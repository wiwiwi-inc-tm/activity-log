# Changelog

All notable changes to this project are documented in this file.
The format follows [Keep a Changelog](https://keepachangelog.com/), and
versions adhere to [Semantic Versioning](https://semver.org/).
## [1.1.0] - 2026-12-21


### <!-- 1 -->✨ Features
- **(git)** Show live stashes as dated Git entries *(009ac95)* by @Salkin1337
- **(dashboard)** Name each Figma activity and stop repeating the file in its details *(df04ec6)* by @Salkin1337
- **(figma)** Carry the file's project and comment thread numbers *(d390fe2)* by @Salkin1337
- **(figma)** Mark the named version that ends each run of autosaves *(d2c67ca)* by @Salkin1337
- **(dashboard)** Show a run of Figma autosaves as one Timeline row *(7bebcae)* by @Salkin1337
- **(export)** Name the Figma project and thread numbers in Markdown *(112044d)* by @Salkin1337
- **(jira)** Connect to Jira Cloud with an account email and API token *(b25f407)* by @Salkin1337
- **(core)** Read an empty GitHub or GitLab URL as the public server *(0a8b59d)* by @Salkin1337
- **(settings)** Show every bool setting as a switch *(93a43b2)* by @Salkin1337
- **(jira)** Suggest a Jira Cloud site first *(86d9caa)* by @Salkin1337
- **(dashboard)** List Confluence under Coming soon *(ba7802e)* by @Salkin1337 in [#15](https://github.com/wiwiwi-inc-tm/activity-log/pull/15)
- **(core)** Read and verify update offers *(726982a)* by @Salkin1337
- **(release)** Sign update files and publish an update manifest *(cd66730)* by @Salkin1337
- **(dashboard)** Show an available update and offer to install it *(802054a)* by @Salkin1337
- **(desktop)** Check for updates and install them after confirmation *(a6867b5)* by @Salkin1337
- **(dashboard)** Show release notes, download progress and an install confirmation *(bd4e7b3)* by @Salkin1337
- **(desktop)** Restrict packaged content and open meeting images on demand *(d6e10cc)* by @Salkin1337
- Report incomplete activity alongside usable results *(3ca66f0)* by @Salkin1337
- Refresh the visible activity range on demand *(573e137)* by @Salkin1337
- **(dashboard)** Share update controls across menu footers *(98a9fea)* by @Salkin1337
- **(find)** Add direct Timeline search and opt-in desktop suggestions (#110) *(827105f)* by @Salkin1337 in [#110](https://github.com/wiwiwi-inc-tm/activity-log/pull/110)


### <!-- 2 -->🐛 Bug Fixes
- **(windows)** Treat an elevated session's own files as owned *(0ba5964)* by @Salkin1337
- **(git)** Keep stash commits out of the commit history *(46aaf18)* by @Salkin1337
- **(git)** Walk history from what stashes were made on and past unreadable refs *(390420a)* by @Salkin1337
- **(git)** Read stashes only from the stash reflog *(19f8391)* by @Salkin1337
- **(dashboard)** Refuse Git entries of an unknown kind or without their fields *(7cb0092)* by @Salkin1337
- **(git)** Skip a stash base the repository cannot read *(5d3dfb6)* by @Salkin1337
- **(git)** Treat a ref that leads to the stash as the stash *(a6adb19)* by @Salkin1337
- **(git)** Keep WSL stash commits out through HEAD and warn of unreadable bases *(72bf433)* by @Salkin1337
- **(git)** Drop a needless borrow in a stash test (clippy) *(bce2a30)* by @Salkin1337
- **(figma)** Refuse an empty comment number like any other malformed one *(d3e0a68)* by @Salkin1337
- **(figma)** Start each autosave run at the named version before it, which a cached day keeps true *(83d3d21)* by @Salkin1337
- **(dashboard)** Keep a run's times whole on a narrow Timeline row *(bd5c6f7)* by @Salkin1337
- **(figma)** Walk run starts only for the user's autosaves, by typed order and end, without failing a file *(6951030)* by @Salkin1337
- **(cli)** Let piped answers stop after the last required one *(d438927)* by @Salkin1337
- **(jira)** Compare a Cloud page's account before decoding it *(9d94f18)* by @Salkin1337
- **(jira)** Read a blank Atlassian Email as none and refuse one with a colon *(d403583)* by @Salkin1337
- **(core)** Refuse [optional] on a setting type the macro cannot build *(5c3787c)* by @Salkin1337
- **(jira)** Tell a Cloud page's account from its headers before reading its body *(42b7311)* by @Salkin1337 in [#11](https://github.com/wiwiwi-inc-tm/activity-log/pull/11)
- **(core)** Refuse a default on a bool setting *(aa14afc)* by @Salkin1337
- **(core)** Never let a default stand in for a value that does not read *(a8c5ac1)* by @Salkin1337
- **(dashboard)** Accept readsAs only on a bool field *(5f195e5)* by @Salkin1337
- **(settings)** Tell an unreadable address from an unset one in the conflict check *(f5acbdc)* by @Salkin1337
- **(settings)** Give bool fields their own shape and keep a switch's edit typed *(a46bd19)* by @Salkin1337
- **(settings)** Hold Save on a switch's issue and refuse fields of unknown shape *(b54e4dc)* by @Salkin1337 in [#12](https://github.com/wiwiwi-inc-tm/activity-log/pull/12)
- **(api)** A reloaded stream test no longer waits forever for a coalesced update *(f8ea00a)* by @Salkin1337 in [#14](https://github.com/wiwiwi-inc-tm/activity-log/pull/14)
- **(deps)** Update Tauri to 2.13, which moves its Linux stack to glib 0.22 *(b963372)* by @Salkin1337
- **(dashboard)** Center Check again in the source health card *(1166983)* by @Salkin1337 in [#78](https://github.com/wiwiwi-inc-tm/activity-log/pull/78)
- **(core)** Show the token setup guide once, under its link *(5e4914a)* by @Salkin1337 in [#79](https://github.com/wiwiwi-inc-tm/activity-log/pull/79)
- **(deps)** Update minimatch to 11.0.10 *(7a9c281)* by @Salkin1337 in [#81](https://github.com/wiwiwi-inc-tm/activity-log/pull/81)
- **(desktop)** The Windows installer finds its hook includes *(8d181a8)* by @Salkin1337 in [#82](https://github.com/wiwiwi-inc-tm/activity-log/pull/82)
- **(dashboard)** Keep update check failures in Settings and clear the shortcut tag *(b3ae05c)* by @Salkin1337
- **(desktop)** Keep one TLS provider so remote sources still connect *(8538df8)* by @Salkin1337
- **(dashboard)** Give the update button a full touch target *(5c2f5de)* by @Salkin1337
- **(dashboard)** Full touch targets in the update dialogs and checked replies *(621aeec)* by @Salkin1337
- **(figma)** Decide team discovery across all days being fetched *(fbbf550)* by @Salkin1337
- **(core)** Honor provider retry waits across collections *(6bdf822)* by @Salkin1337
- **(dashboard)** Recover source edits on the connection that owns them *(0973b93)* by @Salkin1337
- **(desktop)** Recover updater state and schedule checks from completion *(75cceb6)* by @Salkin1337
- **(release)** Reject unusable macOS app paths before staging *(06474bf)* by @Salkin1337


### <!-- 4 -->♻️ Refactor
- **(figma)** Build entries and activities through constructors *(1c4d12a)* by @Salkin1337
- **(core)** Let settings and account names be absent *(adb71f6)* by @Salkin1337
- **(core)** Pick token setup and combined issues from a connection's values *(5e6af70)* by @Salkin1337
- **(jira)** Name mode problems by what is wrong *(ed5c1d3)* by @Salkin1337
- **(core)** Move the config key and its stores to core/src/vault *(33f4bb5)* by @Salkin1337
- **(dashboard)** Make the bool switch's edit a ValueEdit *(750582d)* by @Salkin1337
- **(desktop)** Keep the confirmation tests beside their module *(3ba1037)* by @Salkin1337
- **(desktop)** Let the updater plugin check, download and install updates *(5afaa56)* by @Salkin1337
- **(release)** Sign updates with one key and publish release notes *(8576730)* by @Salkin1337
- **(core)** Use rustix for Unix file and process operations *(f1f2113)* by @Salkin1337
- **(git)** Separate repository discovery, identity, history and stashes *(47b65d3)* by @Salkin1337


### <!-- 5 -->📚 Documentation
- The Windows check runs in Release and by hand *(b41379d)* by @Salkin1337
- Describe Jira Cloud connections *(81a756a)* by @Salkin1337
- Name vault::StoreError where AGENTS.md lists the classified causes *(0fc00bd)* by @Salkin1337 in [#13](https://github.com/wiwiwi-inc-tm/activity-log/pull/13)
- Describe URL defaults and bool switches *(57ac795)* by @Salkin1337
- **(mockups)** Add the 2.0 baseline screenshots *(37099e1)* by @Salkin1337 in [#17](https://github.com/wiwiwi-inc-tm/activity-log/pull/17)
- **(plans)** Add the 2.0 plan sources as the roadmap's source of truth *(b4b7869)* by @Salkin1337 in [#80](https://github.com/wiwiwi-inc-tm/activity-log/pull/80)
- Describe app updates, release signing and key rotation *(3ca2887)* by @Salkin1337
- Match the update docs to the final behaviour *(0b325a5)* by @Salkin1337
- Describe the deb and rpm staging risk and fix the key steps *(a419776)* by @Salkin1337
- Describe the in-app update flow and the single signing key *(72c6862)* by @Salkin1337
- Format existing 2.0 plans with the pinned Prettier *(8f822ab)* by @Salkin1337
- Explain verification groups and native release checks *(d62c0c1)* by @Salkin1337
- Scope agent instructions to the code they govern *(d54efc3)* by @Salkin1337
- Move component guides beside their code and check CLI help in preflight *(94a7723)* by @Salkin1337
- Focus setup guides and CLI help on current settings *(c629bcf)* by @Salkin1337
- Describe source form ownership and recovery after a lost reply *(86aca34)* by @Salkin1337


### <!-- 7 -->🧪 Testing
- **(windows)** Refuse an administrators' file that others may write *(bf39d5b)* by @Salkin1337
- **(release)** Pin the signing key custody checks *(1b9838d)* by @Salkin1337
- **(core)** Read a refused connect without the read timeout on Windows *(c82fff3)* by @Salkin1337
- **(desktop)** Pin the read timeout, the daily interval and the AppImage gate *(ee6ebf0)* by @Salkin1337
- **(desktop)** Fail fast when the daily or stall test regresses *(8de5ba1)* by @Salkin1337
- **(dashboard)** Isolate layout specs to honor Settings provider overrides *(250a6fa)* by @Salkin1337
- **(dashboard)** Wait for fonts before measuring timeline scroll restoration *(4e1da6f)* by @Salkin1337
- **(dashboard)** Load the weekday font before checking calendar scroll positions *(d66dc89)* by @Salkin1337
- **(ci)** Distinguish audit findings from unavailable reports offline *(c3f6a07)* by @Salkin1337
- **(core)** Measure projection and serialization across collection progress *(24e4c56)* by @Salkin1337
- **(core)** Clarify projection measurements and remove unused trace probes *(6933dd9)* by @Salkin1337
- **(desktop)** Share IPC requests and separate updater clocks *(5b9b4e3)* by @Salkin1337
- Keep lock and updater overrides out of production *(c6e7c11)* by @Salkin1337


### <!-- 8 -->🔧 Miscellaneous
- **(types)** Drop trailing spaces from generated declarations *(e35335e)* by @Salkin1337


### <!-- 9 -->📦 Other
- Keep byte-exact fixtures on LF line endings *(f056166)* by @Salkin1337 in [#4](https://github.com/wiwiwi-inc-tm/activity-log/pull/4)
- **(deps)** Bump cross-spawn from 7.0.6 to 7.1.2 *(369ce13)* by @dependabot[bot] in [#6](https://github.com/wiwiwi-inc-tm/activity-log/pull/6)
- **(deps)** Bump cookie from 0.18.2 to 0.18.3 *(c4ba10b)* by @dependabot[bot] in [#5](https://github.com/wiwiwi-inc-tm/activity-log/pull/5)
- **(deps)** Update dependencies to their latest compatible releases *(260c3fa)* by @Salkin1337 in [#16](https://github.com/wiwiwi-inc-tm/activity-log/pull/16)
- Merge pull request #84 from wiwiwi-inc-tm/feat/desktop-updater *(fc0342d)* by @Salkin1337 in [#84](https://github.com/wiwiwi-inc-tm/activity-log/pull/84)
- Merge pull request #85 from wiwiwi-inc-tm/chore/format-existing-plans *(b4b11cf)* by @Salkin1337 in [#85](https://github.com/wiwiwi-inc-tm/activity-log/pull/85)
- Merge pull request #86 from wiwiwi-inc-tm/ci/pin-rust-and-actions *(e389c2a)* by @Salkin1337 in [#86](https://github.com/wiwiwi-inc-tm/activity-log/pull/86)
- Merge pull request #87 from wiwiwi-inc-tm/ci/parallel-verification *(b9c2742)* by @Salkin1337 in [#87](https://github.com/wiwiwi-inc-tm/activity-log/pull/87)
- Merge pull request #88 from wiwiwi-inc-tm/fix/figma-refresh-window *(5c925d7)* by @Salkin1337 in [#88](https://github.com/wiwiwi-inc-tm/activity-log/pull/88)
- Merge pull request #98 from wiwiwi-inc-tm/fix/provider-retry-after *(e73361e)* by @Salkin1337 in [#98](https://github.com/wiwiwi-inc-tm/activity-log/pull/98)
- Merge pull request #104 from wiwiwi-inc-tm/feat/refresh-visible-range *(f00659d)* by @Salkin1337 in [#104](https://github.com/wiwiwi-inc-tm/activity-log/pull/104)
- Merge pull request #103 from wiwiwi-inc-tm/feat/incomplete-collections *(353387c)* by @Salkin1337 in [#103](https://github.com/wiwiwi-inc-tm/activity-log/pull/103)
- Merge pull request #90 from wiwiwi-inc-tm/refactor/unix-rustix *(8d0d559)* by @Salkin1337 in [#90](https://github.com/wiwiwi-inc-tm/activity-log/pull/90)
- Merge commit '8d0d5598' into perf/projection-baseline *(6b34511)* by @Salkin1337
- Merge pull request #91 from wiwiwi-inc-tm/perf/projection-baseline *(0ded712)* by @Salkin1337 in [#91](https://github.com/wiwiwi-inc-tm/activity-log/pull/91)
- Merge commit '6b345119' into refactor/git-collector *(7982fa0)* by @Salkin1337
- Merge pull request #106 from wiwiwi-inc-tm/refactor/git-collector *(9bbb5d8)* by @Salkin1337 in [#106](https://github.com/wiwiwi-inc-tm/activity-log/pull/106)
- Merge pull request #92 from wiwiwi-inc-tm/refactor/source-edit-recovery *(74d4dee)* by @Salkin1337 in [#92](https://github.com/wiwiwi-inc-tm/activity-log/pull/92)
- Merge pull request #108 from wiwiwi-inc-tm/feat/update-menu *(f7032f0)* by @Salkin1337 in [#108](https://github.com/wiwiwi-inc-tm/activity-log/pull/108)
- Merge pull request #94 from wiwiwi-inc-tm/fix/updater-recovery *(a8a66d1)* by @Salkin1337 in [#94](https://github.com/wiwiwi-inc-tm/activity-log/pull/94)
- Merge pull request #96 from wiwiwi-inc-tm/test/share-desktop-ipc-fixtures *(b02e7a4)* by @Salkin1337 in [#96](https://github.com/wiwiwi-inc-tm/activity-log/pull/96)
- Merge pull request #97 from wiwiwi-inc-tm/test/isolate-lock-and-updater-hooks *(59fd691)* by @Salkin1337 in [#97](https://github.com/wiwiwi-inc-tm/activity-log/pull/97)
- Merge commit '59fd6917' into docs/scope-agent-instructions *(82ef117)* by @Salkin1337
- Merge pull request #99 from wiwiwi-inc-tm/docs/scope-agent-instructions *(16d3991)* by @Salkin1337 in [#99](https://github.com/wiwiwi-inc-tm/activity-log/pull/99)
- Merge main into docs/component-guides-and-checks *(171c1b5)* by @Salkin1337
- Merge pull request #100 from wiwiwi-inc-tm/docs/component-guides-and-checks *(3ba51c6)* by @Salkin1337 in [#100](https://github.com/wiwiwi-inc-tm/activity-log/pull/100)
- Merge main into ci/isolate-release-signing *(24349be)* by @Salkin1337
- Merge pull request #89 from wiwiwi-inc-tm/ci/isolate-release-signing *(73e89c0)* by @Salkin1337 in [#89](https://github.com/wiwiwi-inc-tm/activity-log/pull/89)
- Merge pull request #101 from wiwiwi-inc-tm/fix/check-macos-archive-permissions *(a9fb769)* by @Salkin1337 in [#101](https://github.com/wiwiwi-inc-tm/activity-log/pull/101)
- Merge main into feat/desktop-content-policy *(f7d07cd)* by @Salkin1337
- Merge pull request #105 from wiwiwi-inc-tm/feat/desktop-content-policy *(6e5c22b)* by @Salkin1337 in [#105](https://github.com/wiwiwi-inc-tm/activity-log/pull/105)
- **(deps)** Bump css-what from 8.0.0 to 8.1.0 *(20b6660)* by @dependabot[bot]
- Merge pull request #102 from wiwiwi-inc-tm/dependabot/npm_and_yarn/css-what-8.1.0 *(81e3e7f)* by @Salkin1337 in [#102](https://github.com/wiwiwi-inc-tm/activity-log/pull/102)
- Merge pull request #93 from wiwiwi-inc-tm/ci/weekly-dependency-review *(5d10a6a)* by @Salkin1337 in [#93](https://github.com/wiwiwi-inc-tm/activity-log/pull/93)

[Full changelog](https://github.com/wiwiwi-inc-tm/activity-log/compare/v1.0.0...v1.1.0)

## [1.0.0] - 2026-11-26


### <!-- 0 -->⚠️ Breaking Changes
- Collect exact instant ranges and resolve days in the browser *(bff3632)* by @Salkin1337
  > **Breaking:** POST /api/collect and the Tauri collect command take
- **(dashboard)** Follow the host by push and remove polling *(3726e33)* by @Salkin1337
- **(cli)** Name the generated module in the barrel and check the contract for drift *(098a192)* by @Salkin1337
- **(core)** Read entries by their source, type their instants and GitLab rows, and type connection problems *(3284cb7)* by @Salkin1337
- **(settings)** Check setting values in core and protect desktop saves against other writers *(6d46507)* by @Salkin1337
- **(cli,api)** Never load a .env file *(6f96413)* by @Salkin1337
  > **Breaking:** ACTIVITY_LOG_CONFIG, PORT, CACHE_TTL_MINUTES and
- **(dashboard)** Read recheckable as the host always sends it *(c16c69f)* by @Salkin1337
- **(settings)** Every save and removal names its snapshot *(200e621)* by @Salkin1337


### <!-- 1 -->✨ Features
- V0.1.0 *(7340c6a)* by @teo-zaha
- Pretty pictures :) *(455ae3f)* by @teo-zaha
- My actual reason for why I did it *(97ef10b)* by @teo-zaha
- New pretty pictures :) *(6b9982b)* by @teo-zaha
- New asset *(5090a93)* by @teo-zaha
- Dashboard improvements *(81f1109)* by @teo-zaha
- Output format feature *(e10cda4)* by @teo-zaha
- Event across multiple days displayed across those days *(0656599)* by @teo-zaha
- Double tab on a filter to only view it *(483e8c4)* by @teo-zaha
- Event across multiple days displayed across those days for the day view *(1b2f6ad)* by @teo-zaha
- Updated to angular 21 *(3a695c2)* by @Salkin1337
- **(rust)** Rewrite backend as Rocket workspace *(a2c4ab0)* by @Salkin1337
- **(providers)** Add runtime and dashboard adapter layer *(2287f8c)* by @Salkin1337
- **(dashboard)** Show entry counts on source filter chips *(fa4d72d)* by @Salkin1337
- **(dashboard)** Add toggle to hide unavailable providers in chip list *(2ac80c0)* by @Salkin1337
- **(dashboard)** Extract reusable sticky search bar component *(a9ef4f2)* by @Salkin1337
- **(core)** Add macos support for outlook and system *(ac6c762)* by @Salkin1337
- **(desktop)** Add tauri app shell *(f37e4a9)* by @Salkin1337
- **(dashboard)** Add Catppuccin Mocha theme with full palette integration *(c8aeaa7)* by @Salkin1337
- **(dashboard)** Modularize settings UI and style primitives *(c08232e)* by @Salkin1337
- **(provider)** Add typed config bindings and CLI --set overrides *(5e930c3)* by @Salkin1337
- **(providers)** Improve desktop provider configuration *(a068aac)* by @Salkin1337
- **(core)** Modernize local provider integrations *(19408d4)* by @Salkin1337
- Diagnostics, per-day API cache, Windows build and Angular 22 dashboard *(7d0526d)* by @Salkin1337
- **(git)** Typed list settings and WSL repositories on Windows *(8e8aafb)* by @Salkin1337
- **(git)** WSL folders per distribution *(e97f67d)* by @Salkin1337
- Connections, progressive collection and new source UI *(b248481)* by @Salkin1337
- **(provider)** Kind descriptions, typed startup problems, created id *(50747ff)* by @Salkin1337
- **(core)** Entry ids, busy status and meeting descriptions *(8fa9085)* by @Salkin1337
- **(system)** Read sleep and wake on macOS from the power log *(00e2671)* by @Salkin1337
- **(runtime)** Carry shown entries in core and recheck a connection *(307c806)* by @Salkin1337
- **(export)** Render exports in core; add export and recheck routes *(c81779d)* by @Salkin1337
- **(desktop)** Deep links, frameless Windows window, new commands *(5c9b12e)* by @Salkin1337
- **(dashboard)** Shared button, page header and other UI parts *(571fc75)* by @Salkin1337
- **(dashboard)** Helpers for meeting time, zoom, clock, splash, links *(5c3cd69)* by @Salkin1337
- **(dashboard)** Routes and URL state, with the views built on them *(7b226f8)* by @Salkin1337
- **(dashboard)** Settings panes, phone settings page and device theme *(034f67f)* by @Salkin1337
- **(dashboard)** App shell, Windows window controls and splash *(13bbeb0)* by @Salkin1337
- **(settings)** Locked, private and conflict-checked config writes *(eec8c54)* by @Salkin1337
- **(desktop)** Native right-click handling and remembered window state *(175dadd)* by @Salkin1337
- **(provider)** Shared Jira and GitLab client with verified identity *(b775ee9)* by @Salkin1337
- **(cache)** Keep each account's days apart and write them safely *(22b622d)* by @Salkin1337
- **(platform)** Stop blocking OS work when its collection ends *(3da5a17)* by @Salkin1337
- **(outlook)** Read macOS Outlook in a process of its own, with body and status *(7a75be5)* by @Salkin1337
- **(runtime)** One host per process with per-connection results *(65bf766)* by @Salkin1337
- **(runtime)** Read the host's state as one stamped pair *(885b34d)* by @Salkin1337
- **(core)** Answer every backend error as a typed BackendError *(b4d3e7e)* by @Salkin1337
- **(core)** Forward the host's state to subscribers, and tell a written save from an installed one *(5952e4c)* by @Salkin1337
- **(api)** Stream the runtime state as GET /api/events *(15670d2)* by @Salkin1337
- **(desktop)** Forward the runtime state as Tauri events *(b51f015)* by @Salkin1337
- **(dashboard)** Route-based layouts, navigation-bound motion, modal details and a fallback for a view that does not load (B54) *(2eae6e6)* by @Salkin1337
- **(dashboard)** Touch basics: hover only for a hovering pointer, no page bounce, safe areas *(fd389fb)* by @Salkin1337
- **(dashboard)** Shortcut registry: one key listener, Collect, Filter, Back, Escape and help keys *(12678d6)* by @Salkin1337
- **(desktop)** Leave WebView2's browser keys to the dashboard on Windows *(7ac93cb)* by @Salkin1337
- **(desktop)** Set installer publisher and copyright *(28b384f)* by @Salkin1337
- **(desktop)** Style the macOS DMG window *(aa3139b)* by @Salkin1337
- **(desktop)** Brand the Windows NSIS installer *(3ee7c16)* by @Salkin1337
- **(desktop)** Build the macOS menu from a typed spec *(eabda3b)* by @Salkin1337
- **(dashboard)** Shortcut entries for settings, views, export and copy link *(4da0f84)* by @Salkin1337
- **(dashboard)** Generate the macOS menu from the shortcut registry *(6bbe0c9)* by @Salkin1337
- **(dashboard)** ActivitySelection with the range coverage fact *(0cf9cc7)* by @Salkin1337
- **(dashboard)** NoticeService, and export with its own state *(365930e)* by @Salkin1337
- **(dashboard)** One BreakpointState for every named width *(922831c)* by @Salkin1337
- **(dashboard)** Say when this tab's range is not collected, and read the summary once *(276a121)* by @Salkin1337
- **(dashboard)** Calendar geometry by the wall clock, in one sweep *(7e0fd7d)* by @Salkin1337
- **(dashboard)** The week views draw through one shared day column *(02ef217)* by @Salkin1337
- **(dashboard)** The Day view is a one-column calendar of the same parts *(1257352)* by @Salkin1337
- **(dashboard)** An empty calendar view offers to collect this tab's range *(8ea6476)* by @Salkin1337
- **(core)** Name a GitLab event's project *(3e11281)* by @Salkin1337
- **(core)** Add the change stack contract *(f6ab75f)* by @Salkin1337
- **(core)** Walk change stacks behind a host-neutral lookup *(6b8a1a2)* by @Salkin1337
- **(core)** Tell whether a GitLab list has a page after the ones read *(9e10a9f)* by @Salkin1337
- **(desktop)** Say when a long collection ends while the window is in the background *(c494bf9)* by @Salkin1337
- **(dashboard)** Empty views say why as a union of their reasons *(12b1830)* by @Salkin1337
- **(dashboard)** A pull on the Timeline is a union of states, stepped purely *(33210a4)* by @Salkin1337
- **(dashboard)** Pull the Timeline down to collect again on a touch screen *(cc63403)* by @Salkin1337
- **(dashboard)** A change's stack is laid out as a view model *(2889903)* by @Salkin1337
- **(dashboard)** The details show a change's stack *(e5ec1f8)* by @Salkin1337
- **(core)** Look up GitLab's open merge requests for change stacks *(525ae9f)* by @Salkin1337
- **(core)** Look up change stacks after each collection, never cached *(bb13176)* by @Salkin1337
- **(dashboard)** Single keys beside the desktop chords, in every build *(f5ebf60)* by @Salkin1337
- **(dashboard)** A Keyboard card in Settings turns single keys off *(2e13bce)* by @Salkin1337
- **(dashboard)** Draw only the Timeline's days near the screen *(6770cc1)* by @Salkin1337
- **(dashboard)** The router restores where each view was scrolled to *(3834eb9)* by @Salkin1337
- **(dashboard)** Page Down and Page Up step through the Timeline's days *(a461da6)* by @Salkin1337
- **(dashboard)** The sidebar opens the keyboard shortcuts' help, beside Settings *(ce76159)* by @Salkin1337
- **(dashboard)** The Keyboard card opens the help only on a phone, which has no sidebar *(a38ff75)* by @Salkin1337
- **(desktop)** The Windows installer and uninstaller carry the app icon *(8213ecf)* by @Salkin1337
- **(dashboard)** An empty calendar view offers to collect out to its days *(30a0399)* by @Salkin1337
- **(dashboard)** The calendar's hint is a card centred on a frosted layer over the grid *(f2ffbee)* by @Salkin1337
- **(dashboard)** The calendar hint's frosted layer covers only the day columns *(96f1545)* by @Salkin1337
- **(dashboard)** Holding Shift on its own reveals the key tags *(6743b92)* by @Salkin1337
- **(dashboard)** Key tags are small badges shown while Shift is held *(4e52ecc)* by @Salkin1337
- **(desktop)** A one-click Windows installer *(208b5f8)* by @Salkin1337
- **(desktop)** Uninstalling can delete Activity Log's settings and cache *(3e32940)* by @Salkin1337
- **(core)** The OS key store and the key file *(a2db376)* by @Salkin1337
- **(core)** Read a file only if only its user can reach it *(3136deb)* by @Salkin1337
- **(core)** Sealed values v1 *(98b8f63)* by @Salkin1337
- The dev profile *(518b573)* by @Salkin1337
- **(settings)** Read and open sealed secrets *(a951be4)* by @Salkin1337
- **(settings)** Write secrets sealed *(32c4a15)* by @Salkin1337
- Import Activity Log 0.0.7 settings once *(3863bea)* by @Salkin1337
- **(remote)** Report busy servers as throttled *(bbd35d3)* by @Salkin1337
- **(remote)** Share JSON POST, GraphQL errors and page guards *(cbaed7c)* by @Salkin1337
- **(cache)** Chunk stale day fetches and support provider TTLs *(10f667e)* by @Salkin1337
- **(timeline)** Animate keyed collection changes *(8ab1541)* by @Salkin1337
- **(github)** Collect pull requests, reviews and issues *(efee474)* by @Salkin1337
- **(dashboard)** Show GitHub source and item links *(fbc9154)* by @Salkin1337
- **(core)** Support string lists in provider configs *(e54b6ed)* by @Salkin1337
- **(core)** Give collectors the startup identity evidence *(3ee2df6)* by @Salkin1337
- **(figma)** Add REST response models and file link parsing *(ad6bc39)* by @Salkin1337
- **(figma)** Read version history through the shared page guard *(f060a7c)* by @Salkin1337
- **(figma)** Collect versions and comments from configured files *(3206033)* by @Salkin1337
- **(figma)** Present activity and settings in the dashboard *(0a3721a)* by @Salkin1337
- **(figma)** Link to files from entry details *(538a0fe)* by @Salkin1337
- **(dashboard)** Animate calendar collection changes *(7bbd1c5)* by @Salkin1337
- **(figma)** Discover and remember desktop tab files *(9c6651a)* by @Salkin1337
- **(remote)** Attribute GraphQL refusals to repository paths *(260c30d)* by @Salkin1337
- **(github)** Collect and fold default-branch commits *(0fa9b0a)* by @Salkin1337
- **(figma)** Discover files in configured team folders *(62d1fe0)* by @Salkin1337
- **(github)** Annotate pull request change stacks *(474a2a9)* by @Salkin1337
- **(dashboard)** Share code host action wording *(602ed1d)* by @Salkin1337
- **(gitlab)** Annotate entries with project details *(8d6730d)* by @Salkin1337
- **(providers)** Project typed recovery actions *(152cdce)* by @Salkin1337
- **(providers)** Guide token setup and recovery *(bb76895)* by @Salkin1337
- **(github)** Collect conversation and inline review comments *(39492cf)* by @Salkin1337
- **(calendar)** Guide feed setup and recovery *(fabb2c6)* by @Salkin1337
- **(github)** Collect merges and closes by the viewer *(9a0646b)* by @Salkin1337
- **(desktop)** Open typed macOS recovery actions *(0d9f795)* by @Salkin1337
- **(github)** Collect published releases *(f974609)* by @Salkin1337


### <!-- 2 -->🐛 Bug Fixes
- Url for git repo *(a53d417)* by @teo-zaha
- Date inputs *(06fdd98)* by @teo-zaha
- German characters displayed *(d632c5d)* by @teo-zaha
- Search bar in list *(4d4aa9d)* by @teo-zaha
- Search bar in list *(eff6cda)* by @teo-zaha
- **(style)** Sources filter *(d303d03)* by @teo-zaha
- **(dashboard)** Extract readable error messages for banner display *(b22cd55)* by @Salkin1337
- **(dashboard)** Show only working sources *(44aef8f)* by @Salkin1337
- **(desktop)** Route exports through runtime adapter *(a3c87ef)* by @Salkin1337
- **(dashboard)** Add missing sass ui namespace in settings pane *(83e77dd)* by @Salkin1337
- **(dashboard)** Simplify startup check card copy *(6b7b012)* by @Salkin1337
- **(core)** Bound IntoActivityEntries::into_activity_entries with Self: Sized *(94c25b9)* by @Salkin1337
- **(system)** Use platform-neutral system log unavailability message *(0b309b2)* by @Copilot
- **(core)** Sort activity timeline by parsed timestamp instants *(81afa0f)* by @Copilot
- **(dashboard)** Include merged gitlab text in search and tighten sidebar tooltip binding *(93c3b00)* by @Copilot
- **(desktop)** Avoid conflicting ashpd async features *(ce3f9fd)* by @Salkin1337
- **(dashboard)** Drop the event count under the header title *(bf0a3e0)* by @Salkin1337
- **(dashboard)** Keep theme names on one line in the theme picker *(b43fb68)* by @Salkin1337
- **(outlook)** Attach to a running Outlook that has not registered itself *(331c7bf)* by @Salkin1337
- **(git)** Match commits against every configured email instead of requiring user.email per repository *(2ace17e)* by @Salkin1337
- **(outlook)** Walk calendar items with GetFirst/GetNext *(d5fcd44)* by @Salkin1337
- **(git)** Stop the local walk once its collection is dropped *(02bf839)* by @Salkin1337
- **(settings)** Number repeated connection names instead of failing *(8a5c97f)* by @Salkin1337
- **(cache)** Fall back to five minutes for an oversized CACHE_TTL_MINUTES *(3b40bfd)* by @Salkin1337
- **(dashboard)** Keep the full date-index pill on the newest day *(8360592)* by @Salkin1337
- **(system)** Keep macOS boots in the hour a clock change repeats *(a2174a7)* by @Salkin1337
- **(calendar)** Build each series from its planned occurrences *(1503cf9)* by @Salkin1337
- **(jira)** Show an issue's latest edit beside its status changes *(2fd9541)* by @Salkin1337
- **(git)** Find work committed before it was authored *(5624767)* by @Salkin1337
- **(dashboard)** Follow the host's state and keep views in the URL *(c9ebdd6)* by @Salkin1337
- **(settings)** Keep drafts, operations and the snapshot apart *(d93263d)* by @Salkin1337
- **(system)** Read parsed subprocesses in the C locale *(32b90f4)* by @Salkin1337
- **(outlook)** Keep an unknown organizer unknown *(27fac22)* by @Salkin1337
- **(dashboard)** Reject only with a typed BackendFailure and narrow on kind *(8791eb8)* by @Salkin1337
- **(dashboard)** Slide the details in and out on a phone *(012025a)* by @Salkin1337
- **(dashboard)** Time each run from its start; only a restarted host moves the range *(3c17433)* by @Salkin1337
- **(dashboard)** Phone layout: fields iOS does not zoom into, whole dates, Settings in reach *(c346ba6)* by @Salkin1337
- **(core)** A WSL Git connection off Windows is unsupported *(6ea1e0e)* by @Salkin1337
- **(dashboard)** Say so when an outside link does not open *(e630aa9)* by @Salkin1337
- **(core)** Count and explain change stack lookup failures *(9bdc58b)* by @Salkin1337
- **(core)** Refuse a change twice on one path of a stack *(f2b3b11)* by @Salkin1337
- **(core)** Read a Bearer challenge after another in one header value *(26f19a4)* by @Salkin1337
- **(cli)** Weeks start on Monday, and a day at its first second *(a9df748)* by @Salkin1337
- **(core)** Run an $EDITOR that carries arguments *(3dfa271)* by @Salkin1337
- **(cli)** Say how each source did, fail the run when one failed, and write to stdout on `-` *(ccb4b8d)* by @Salkin1337
- **(desktop)** Export off the window's thread, one at a time *(afa55bf)* by @Salkin1337
- **(desktop)** No deep link lost to a reload, and the launch link opens first *(0ca0085)* by @Salkin1337
- **(core)** Find a Windows editor through PATH and PATHEXT *(d8147cb)* by @Salkin1337
- **(cli)** One exit-status text, quiet closed pipes, typed dates, kinds in any case *(403b192)* by @Salkin1337
- **(desktop)** Say what the notification plugin puts in the page, and let its question through *(68978ab)* by @Salkin1337
- **(dashboard)** Read the Timeline's summary out only for what the user sees *(f7c1d18)* by @Salkin1337
- **(dashboard)** A window read the desktop app refuses stops only its own state *(bda85dc)* by @Salkin1337
- **(dashboard)** A stack's lines say what was cut without a direction or jargon *(d6feb3a)* by @Salkin1337
- **(dashboard)** The Stack section stays a tree for VoiceOver and links the change itself *(9be417a)* by @Salkin1337
- **(core)** Leave out merge requests no longer open, and say where links led *(cb89dc9)* by @Salkin1337
- **(dashboard)** The help keeps one column when one section is left *(68f7bbf)* by @Salkin1337
- **(dashboard)** Keys typed on the way to the filter are the filter's *(1c3f1e4)* by @Salkin1337
- **(dashboard)** Settings keys wait under the details on a phone *(d998566)* by @Salkin1337
- **(dashboard)** A letter shortcut follows the printed letter *(e668822)* by @Salkin1337
- **(core)** A meeting's HTML description reads every named reference *(6ad5b84)* by @Salkin1337
- Window and job failures keep their cause or reach the Logs pane *(ac47bbe)* by @Salkin1337
- **(dashboard)** Every theme's secondary and tertiary text reaches 4.5:1 *(8ba311e)* by @Salkin1337
- **(dashboard)** Add source reads the snapshot of the host on screen *(a596f37)* by @Salkin1337
- **(dashboard)** Text and icons on the accent reach AA in every theme *(7b31325)* by @Salkin1337
- **(dashboard)** The accent reads as text on every surface and tint it is drawn on *(6262593)* by @Salkin1337
- **(dashboard)** A Timeline day keeps its elements as its rows change *(394ae02)* by @Salkin1337
- **(dashboard)** The Timeline keeps the reader's place as days above change *(824ed2c)* by @Salkin1337
- **(dashboard)** A deep link over the view on screen keeps it in place *(5fbf538)* by @Salkin1337
- **(dashboard)** The Timeline's list never eases its height or padding *(e5b7121)* by @Salkin1337
- **(dashboard)** The Timeline keeps the row read, and Back shows it again *(306007f)* by @Salkin1337
- **(dashboard)** The Timeline day holding focus stays drawn *(8a85574)* by @Salkin1337
- **(dashboard)** The Windows title bar gets the header's strip, as macOS does *(8146b25)* by @Salkin1337
- **(desktop)** The installer's images are drawn for each display scale *(a868375)* by @Salkin1337
- **(desktop)** The installer picks its images by the controls' measured size *(4c31cc3)* by @Salkin1337
- **(dashboard)** The calendar hint's layer leaves the line beside the hour labels sharp *(8f0f588)* by @Salkin1337
- **(desktop)** The installer's art holds up at its smallest size *(eeca6d6)* by @Salkin1337
- **(dashboard)** Settings switches are a settings switch's size *(549cb78)* by @Salkin1337
- **(dashboard)** Add source ends with room below Coming soon *(36d42d5)* by @Salkin1337
- **(dashboard)** Shift reveals the key tags later, never sticks, and says if it can *(58a8a66)* by @Salkin1337
- **(dashboard)** A key tag shows only a key that runs now, and Shift only where it shows one *(f0a53f7)* by @Salkin1337
- **(core)** Settings save on Windows: rename through NtSetInformationFile *(cf4c4ab)* by @Salkin1337
- **(core)** Windows names both APIs read alike; the plain rename is tested *(ef8825c)* by @Salkin1337
- **(desktop)** Settings that would show stock wizard pages fail the installer's build *(5c9ff4b)* by @Salkin1337
- **(desktop)** The installer's dark checkbox has a name and a focus frame *(fa8fa48)* by @Salkin1337
- **(desktop)** Uninstalling says when some of the user's data stays *(60bdf7b)* by @Salkin1337
- **(core)** Only a store that may create the key offers to *(ba31586)* by @Salkin1337
- **(core)** The OS stores answer only what they know *(3c4da55)* by @Salkin1337
- **(core)** Wipe the cipher's state and tie a binding to its kind *(6e900d7)* by @Salkin1337
- **(settings)** Never write a new secret unsealed, open only what an edit stored *(d96e633)* by @Salkin1337
- **(cli)** No token from empty standard input, and a new address takes it in one call *(790b370)* by @Salkin1337
- **(secrets)** Creating the key follows the writer's interaction; the start waits 5 s *(637fcff)* by @Salkin1337
- **(cli)** A blank line on standard input is no token *(2b69460)* by @Salkin1337
- **(settings)** A refused seal keeps its SealError in the chain *(2de4bdd)* by @Salkin1337
- **(import)** No value from the environment, and no import lost or burnt by accident *(120caf3)* by @Salkin1337
- **(remote)** Preserve throttled startup checks near the deadline *(d15bc65)* by @Salkin1337
- **(timeline)** Stabilize phone scrolling and preserve short days *(341d868)* by @Salkin1337
- **(timeline)** Isolate scroll anchoring from list motion *(8c1e7c5)* by @Salkin1337
- **(figma)** Preserve failures for unreadable pasted files *(a573e84)* by @Salkin1337
- **(jira)** Report anonymous responses as credential refusals *(8472096)* by @Salkin1337
- **(dashboard)** Use logo metadata for dark timeline badges *(d16783d)* by @Salkin1337
- **(calendar)** Refuse HTTPS redirect downgrades *(a7e3837)* by @Salkin1337
- **(providers)** Require a usable account ID for remote identity checks *(7e28606)* by @Salkin1337
- **(runtime)** Evict activity after a collection proves account denial *(1df20c2)* by @Salkin1337
- **(github)** Preserve stack links on trailing-dot hosts *(c5ddcf2)* by @Salkin1337
- **(cli)** Derive exit-status help from provider problems *(4d176d5)* by @Salkin1337
- **(figma)** Warn about duplicate team entries *(ce10acd)* by @Salkin1337
- **(linux)** Recognize a missing Secret Service bus *(12bced7)* by @Salkin1337
- **(windows)** Embed Common Controls v6 in desktop tests *(af6c0e3)* by @Salkin1337
- **(macos)** Bound the real Keychain test *(98556fc)* by @Salkin1337
- **(deps)** Update lint tooling to patched minimatch *(bfac7bf)* by @Salkin1337


### <!-- 3 -->⚡ Performance
- **(core)** Fold, count and number a projection without quadratic work *(4ffbba9)* by @Salkin1337
- **(core)** An export takes its request whole, entries without a copy *(451089f)* by @Salkin1337
- **(core)** The Git walk leaves out build output, caches and the home's media *(24c2a6c)* by @Salkin1337
- **(dashboard)** Dates formatted once, not from templates at each check *(f63872e)* by @Salkin1337
- **(timeline)** Virtualize individual activity rows *(d8113bb)* by @Salkin1337


### <!-- 4 -->♻️ Refactor
- **(dashboard)** Drive theme previews from real theme vars *(0b3ba7b)* by @Salkin1337
- Some stuff *(775fbbd)* by @Salkin1337
- **(dashboard)** Remediate frontend quality issues *(2f32457)* by @Salkin1337
- **(core)** Give helpers their homes, escape Markdown, redact Debug *(509bb6d)* by @Salkin1337
- Type the API's answers, generate the source list and the maximize payload *(d7e4ef0)* by @Salkin1337
- **(core)** Split the host into modules by responsibility *(a6ae3fd)* by @Salkin1337
- **(core)** Split the calendar collector into feed, expansion and entry modules *(33cb6fa)* by @Salkin1337
- **(core)** Choose the system and Outlook implementations at compile time *(90db50e)* by @Salkin1337
- **(core)** Choose the WSL Git implementation at compile time *(09b6992)* by @Salkin1337
- **(desktop)** Choose the browser keys and window chrome at compile time *(8d6ad83)* by @Salkin1337
- **(core)** Build Outlook normalization only where Outlook is read *(000e39b)* by @Salkin1337
- **(core)** Tidy the OS children's visibility and comments *(c019123)* by @Salkin1337
- **(desktop)** Choose the app menu's implementation at compile time *(ed57a09)* by @Salkin1337
- **(dashboard)** ConnectionSettings replaces ProviderConfigFacade *(767bd71)* by @Salkin1337
- **(dashboard)** One presentation for meetings of either source *(66481d1)* by @Salkin1337
- **(dashboard)** The timeline's rows and empty state as pure units *(31433e2)* by @Salkin1337
- **(dashboard)** The timeline's scroll restore and active day as composables *(c4472f8)* by @Salkin1337
- **(dashboard)** The timeline reads the narrow services *(12acefb)* by @Salkin1337
- **(dashboard)** The settings read their own services *(99a67ef)* by @Salkin1337
- **(dashboard)** The event details read their own services *(9edea77)* by @Salkin1337
- **(dashboard)** The shell, the header and the menu read their own services *(3565b33)* by @Salkin1337
- **(dashboard)** The window's fullscreen class follows from WindowChromeService *(e88fb77)* by @Salkin1337
- **(dashboard)** The calendar views read the selection and view state *(f260ba8)* by @Salkin1337
- **(dashboard)** Drop the transitional day and week selections *(cbc2c86)* by @Salkin1337
- **(core)** Share GitLab's pager and type busy and scope refusals *(0456de1)* by @Salkin1337
- **(core)** One provider declaration, one registry, checks get their settings *(c66688c)* by @Salkin1337
- **(desktop)** Name every command and event in one place, and check Tauri registers them *(8660a85)* by @Salkin1337
- **(core)** A host's check starter always starts a check *(d9576b0)* by @Salkin1337
- **(core)** Drop the OS argument nothing reads from provider checks and collections *(68a5001)* by @Salkin1337
- **(dashboard)** Delete the ActivityService facade *(fed7997)* by @Salkin1337
- **(dashboard)** The Timeline's active day and day index deal in DayKeys *(0f33f3c)* by @Salkin1337
- **(dashboard)** A meeting's role is a value, its label a lookup *(4a38553)* by @Salkin1337
- **(core)** Split the settings file into its reading, editing and instances *(33b8d24)* by @Salkin1337
- **(dashboard)** The pull indicator is gesture feedback only *(5075281)* by @Salkin1337
- **(dashboard)** The help shows Filter once, by a typed relation *(e3be735)* by @Salkin1337
- **(dashboard)** The menu plan finds accelerators by isMenuAccelerator *(dd9d388)* by @Salkin1337
- **(core)** One place reads a connection's WSL distribution *(c9b303d)* by @Salkin1337
- **(dashboard)** JsonEqual narrows objects instead of casting them *(d0fb2bb)* by @Salkin1337
- **(dashboard)** The tile being added is known by its request *(f76d2c2)* by @Salkin1337
- **(dashboard)** An export's range is the request's own fields *(57570b0)* by @Salkin1337
- **(dashboard)** Source rows read their label from the provider info *(a08b8f0)* by @Salkin1337
- **(core)** The Markdown export and the external edit in smaller parts *(db58b61)* by @Salkin1337
- **(dashboard)** The day index and anchoring follow the virtual list *(098f625)* by @Salkin1337
- **(dashboard)** Remove the Copy Link command *(9513ad1)* by @Salkin1337
- **(dashboard)** Remove the Share buttons *(39cd335)* by @Salkin1337
- **(desktop)** Ask the window whether it has focus for a collection notice *(c26178d)* by @Salkin1337
- **(dashboard)** Drag the window from the header with Tauri's drag region *(e832969)* by @Salkin1337
- **(core)** A private file's replace names the step that failed *(1841472)* by @Salkin1337
- **(core)** A replace fails with its own error, checking the folder first *(796e8dc)* by @Salkin1337
- **(core)** One is_secret rule and the binds mark *(6f3d6cd)* by @Salkin1337
- **(dashboard)** Drop the password input type no field reaches *(21ba04d)* by @Salkin1337
- **(model)** Define activity entry kinds in one list *(be72cfa)* by @Salkin1337
- **(cache)** Share locked state file operations *(523af68)* by @Salkin1337
- **(aggregator)** Fold code host events by source *(ee31820)* by @Salkin1337


### <!-- 5 -->📚 Documentation
- Add dashboard styling rules for breakpoints and width token *(a6fcb04)* by @Salkin1337
- Clarify web dashboard startup and static build serving *(7aa457e)* by @Copilot
- **(readme)** Feature showcase, per-source details and new screenshots *(791c55a)* by @Salkin1337
- Describe links, meetings, export and the new routes *(e9b3391)* by @Salkin1337
- **(plans)** Specify the shared contracts before the review fixes *(6eda11c)* by @Salkin1337
- Describe the runtime host *(6ce5366)* by @Salkin1337
- Describe the runtime-state read and the dashboard's coordinator *(63d5916)* by @Salkin1337
- Describe typed errors, sentinels and the C locale *(8d20019)* by @Salkin1337
- Describe the event stream, the desktop events and step 6a *(f6eb687)* by @Salkin1337
- Describe step 7 *(79f2b19)* by @Salkin1337
- Describe step 8 *(356e2d1)* by @Salkin1337
- Bring the plans in line with the native and naming decisions *(55b0fee)* by @Salkin1337
- Add the code quality rules to AGENTS.md *(4c79a2b)* by @Salkin1337
- Describe step 9b in AGENTS.md *(8839310)* by @Salkin1337
- Rewrite the README as a product page with current screenshots *(6755b7e)* by @Salkin1337
- Drop styled installers from Coming next *(1822bfb)* by @Salkin1337
- State the OS dispatch rule as the code follows it *(b734d0b)* by @Salkin1337
- Mark what the generic read step has built and plan the rest against today's code *(93b0fc9)* by @Salkin1337
- Record how provider connections were built and reworked *(d9ee99a)* by @Salkin1337
- Mark what of the provider actions plan is built and where the runtime changed *(0bdea9b)* by @Salkin1337
- Match the shortcut registry contract to its scopes and layers *(bd09807)* by @Salkin1337
- Apply the UI decisions of 2026-11-21 to the generic read step *(3794e36)* by @Salkin1337
- Apply the UI decisions of 2026-11-21 to the provider actions plan *(69c8e0a)* by @Salkin1337
- Place the detail panel in slice 9 and note the coming shortcut scopes *(d543f11)* by @Salkin1337
- Draw the decided direction mix beside the original UI mockups *(8b74606)* by @Salkin1337
- Open each UI mockup with what the direction mix took from it *(031869a)* by @Salkin1337
- **(desktop)** When the notification task ends, why links are held as they are *(53ffee3)* by @Salkin1337
- AGENTS.md names the dashboard's services by what each owns *(9e5b045)* by @Salkin1337
- **(core)** One doc for Host::shutdown *(dcd6b03)* by @Salkin1337
- The single keys, their scopes and the switch in AGENTS.md and README *(52ef614)* by @Salkin1337
- The README's help picture shows each command's keys by scope *(2680052)* by @Salkin1337
- AGENTS.md lists the typeahead roles and the hand-off to a field *(f0e0ad7)* by @Salkin1337
- The README's help picture shows Filter in one row *(41427cf)* by @Salkin1337
- Describe change stacks in AGENTS.md and the README *(b0cd9f9)* by @Salkin1337
- The menu bar, the long-collection notice and the pull indicator *(d6fdde0)* by @Salkin1337
- Comments that say what the code does now *(1d2d715)* by @Salkin1337
- **(plans)** Add the A2UI evaluation's approved additions to provider actions *(77bea83)* by @Salkin1337
- The Timeline's virtual list and the router's scroll restoration *(72d31c3)* by @Salkin1337
- The Timeline keeps its days' elements, the reader's place and feed keys *(5830d22)* by @Salkin1337
- The Timeline keeps the row read; Back shows it through places *(a087ac7)* by @Salkin1337
- The header's title bar strip is --title-bar-height *(9fc713a)* by @Salkin1337
- The keyboard shortcuts' help opens from the sidebar *(6355b3d)* by @Salkin1337
- The Windows installer's images, one pair per display scale *(6116a8e)* by @Salkin1337
- The installer's images fit each measured control *(58a1ed8)* by @Salkin1337
- The layout specs check the settings switch and a pane's end *(8c3f006)* by @Salkin1337
- Environment variables come from the shell, not a .env file *(1d580db)* by @Salkin1337
- Key tags show while Shift is held *(e673bd3)* by @Salkin1337
- When key tags show, and that a shown key runs once Shift is let go *(5cdb72b)* by @Salkin1337
- The one-click Windows installer and how to keep its template in step *(78c2999)* by @Salkin1337
- The installer's build check, guards and what pnpm verify leaves out *(18ef9bd)* by @Salkin1337
- **(adr)** 0006 secure secrets *(a21272c)* by @Salkin1337
- The stores' review fixes and their known limits *(5b90f39)* by @Salkin1337
- The review's fixes to writing sealed values *(f767614)* by @Salkin1337
- The import reads no variable and waits without being given up *(7b4097f)* by @Salkin1337
- **(adr)** The secure secrets contract in one place *(2fbfca7)* by @Salkin1337
- MIT license, security policy and contribution guide *(9afa909)* by @Salkin1337
- Align README, AGENTS.md and ADRs with today's sources *(f4979d7)* by @Salkin1337
- Point the public guides at the new repository *(69f661e)* by @Salkin1337


### <!-- 6 -->💎 Styling
- **(dashboard)** Name the native menu spec's helper return types *(b8cbfa5)* by @Salkin1337
- **(segmented-control)** The chosen segment is a card, not a border *(23b6855)* by @Salkin1337


### <!-- 7 -->🧪 Testing
- **(dashboard)** Run animate.enter and animate.leave callbacks in the specs *(1899330)* by @Salkin1337
- **(dashboard)** Check the phone layout in headless Chromium *(98c9761)* by @Salkin1337
- **(dashboard)** No live region in the app holds another *(8957c54)* by @Salkin1337
- **(dashboard)** The calendar hint's live region holds only its text *(837dbba)* by @Salkin1337
- **(core)** Keep the remote client's retry tests off the clock *(3feb9e1)* by @Salkin1337
- **(core)** Pin the projection's bytes and how repeated ids are numbered *(1f8f64e)* by @Salkin1337
- **(core)** Pin the order of two unfolded pushes at one instant *(4b9fe74)* by @Salkin1337
- **(desktop)** One lock for the tests that share the log, and test the reload and focus hooks *(c266eb2)* by @Salkin1337
- **(dashboard)** The out-of-order fullscreen read lands on fullscreen *(df4feed)* by @Salkin1337
- **(dashboard)** The event-detail spec's fake is typed as the services it stands for *(a914816)* by @Salkin1337
- **(dashboard)** The specs that render the app allow for a loaded machine *(6131447)* by @Salkin1337
- **(core)** An annotation test that fails, not hangs, without its timeout *(6767710)* by @Salkin1337
- **(core)** Series expansion measured by its growth, not a clock *(d3c5e09)* by @Salkin1337
- Drop tests that restate one-line forwards and constants *(8efd722)* by @Salkin1337
- **(dashboard)** The key tags' layout spec covers the details and the Day view *(f4d2701)* by @Salkin1337
- **(dashboard)** A token the store refused stays to be saved again *(eccf42f)* by @Salkin1337
- **(secrets)** Control the creation lock deadline *(7bc40cc)* by @Salkin1337
- **(dashboard)** Isolate Timeline collection motion *(ce58624)* by @Salkin1337
- **(dashboard)** Await router scroll restoration *(bef0aa6)* by @Salkin1337
- **(dashboard)** Wait for stable key-tag layout *(6e348d6)* by @Salkin1337
- **(dashboard)** Measure Add source after its layout settles *(68dc7fc)* by @Salkin1337
- **(git)** Run fixture git commands without the user's config *(73bf398)* by @Salkin1337
- **(desktop)** Send mock IPC calls from the webview's own origin *(ce2eec6)* by @Salkin1337 in [#2](https://github.com/wiwiwi-inc-tm/activity-log/pull/2)


### <!-- 8 -->🔧 Miscellaneous
- Added direnv to gitignore *(d4b798a)* by @Salkin1337
- **(dashboard)** Apply formatting and update generated DTOs *(ef4f362)* by @Salkin1337
- **(dashboard)** Replace Google Fonts CDN with local npm packages *(5dcc26a)* by @Salkin1337
- **(deps)** Remove unused root node packages *(1cf9c19)* by @Salkin1337
- **(wip)** Desktop dynamic settings and config UX *(75751b5)* by @Salkin1337
- Drop unintended Cargo.lock change *(7711696)* by @Copilot
- Add grill skills and seed project context plus first ADR *(d80fae5)* by @Salkin1337
- **(nix)** Update nixpkgs and rust-overlay inputs *(5305b90)* by @Salkin1337
- Ignore the local .npmrc *(67d0432)* by @Salkin1337
- **(desktop)** Draw the macOS app icon from an SVG source *(9cada94)* by @Salkin1337
- Drop the old research reports and notes *(03d2f95)* by @Salkin1337
- **(cache)** Drop the history of unreleased file versions *(b18edc6)* by @Salkin1337
- Read-only workflow tokens, and no company registry or names left *(ce073e0)* by @Salkin1337
- Remove project-local agent skills *(2d81b54)* by @Salkin1337


### <!-- 9 -->📦 Other
- Initial commit *(ec309b6)* by @teo-zaha
- Doc *(cc6d0d3)* by @teo-zaha
- Title *(1a177c9)* by @teo-zaha
- **(cli)** Declare dotenvy dependency *(747ca2c)* by @Salkin1337
- Add dependencies and serve the dashboard on port 3200 *(b97360e)* by @Salkin1337
- **(dashboard)** End proxied event streams when the API breaks off *(eb47cfb)* by @Salkin1337
- **(dashboard)** The Angular lint plugins are required, the legacy config gone *(73267f2)* by @Salkin1337
- **(dashboard)** Add TanStack Virtual for the Timeline *(91df876)* by @Salkin1337
- **(desktop)** Build the Windows installer from our copy of Tauri's NSIS template *(dc897c8)* by @Salkin1337
- **(desktop)** Check the installer's template copy against the Tauri CLI on every Windows build *(a0144e1)* by @Salkin1337

### New contributors

- @Salkin1337 made their first contribution in [#2](https://github.com/wiwiwi-inc-tm/activity-log/pull/2)
- @Copilot made their first contribution
- @teo-zaha made their first contribution

<!-- generated by git-cliff -->
