# Native desktop APIs for local providers

Keep Outlook and System in `core` so the CLI, API and desktop app share the same behavior. On Windows and macOS, call platform APIs directly instead of starting shells and script runners.

Keep both providers' existing purpose. For Outlook, collect only meetings on the default calendar that overlap the requested range.
