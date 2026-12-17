# Windows provider migration

First hide the PowerShell windows that Outlook and System open. Then replace both providers' PowerShell calls with native Windows APIs.

Only Outlook and System may use PowerShell temporarily. New Windows providers must use native APIs from the start. Prioritize Windows 11 stability over immediate feature parity. On Windows 10, report why a native provider is unavailable instead of maintaining a fallback.
