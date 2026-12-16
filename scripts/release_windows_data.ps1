# Exercise the installer against an actual prior published build on a fresh runner.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

$releases = gh api --paginate "repos/$env:GITHUB_REPOSITORY/releases?per_page=100" --jq '.[] | select(.draft == false)'
$latest = $releases | ForEach-Object { ConvertFrom-Json -InputObject $_ } |
    Sort-Object published_at -Descending | Select-Object -First 1
$previous = @($latest.assets | Where-Object { $_.name -like '*-setup.exe' })
if ($previous.Count -eq 0) {
    Write-Output '::notice::The newest published release has no Windows setup. Skipping the upgrade data test.'
    return
}
if ($previous.Count -ne 1) { throw 'Expected exactly one previous Windows setup' }

$current = @(Get-ChildItem 'target/release/bundle/nsis/*-setup.exe')
if ($current.Count -ne 1 -or $current[0].Name -cnotmatch '_(\d+\.\d+\.\d+)_x64-setup\.exe$') {
    throw 'Expected one versioned x64 Windows setup'
}
$version = $Matches[1]
$download = Join-Path $env:RUNNER_TEMP 'previous-activity-log-setup.exe'
gh release download --repo $env:GITHUB_REPOSITORY $latest.tag_name --pattern $previous[0].name --output $download
Remove-Item Env:GH_TOKEN

$uninstall = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Activity Log'
$settings = Join-Path $env:APPDATA 'activity-log'
$cache = Join-Path $env:LOCALAPPDATA 'activity-log\cache'
$credential = 'activity-log/config-key'
$marker = [guid]::NewGuid().ToString()
$markers = @()
$credentialCreated = $false
try {
    $install = Start-Process -FilePath $download -ArgumentList '/S' -Wait -PassThru
    if ($install.ExitCode -ne 0) { throw "Previous setup exited $($install.ExitCode)" }
    $installed = Get-ItemProperty $uninstall
    if ([version]$installed.DisplayVersion -ge [version]$version) {
        throw "Expected previous setup version $($installed.DisplayVersion) to precede $version"
    }

    foreach ($directory in @($settings, $cache)) {
        New-Item -ItemType Directory -Force $directory | Out-Null
        $file = Join-Path $directory "upgrade-test-$marker.txt"
        Set-Content -LiteralPath $file -Value $marker -NoNewline
        $markers += $file
    }
    cmdkey "/generic:$credential" "/user:$marker" "/pass:$marker"
    $credentialCreated = $true

    $update = Start-Process -FilePath $current[0].FullName -ArgumentList '/P', '/UPDATE' -Wait -PassThru
    if ($update.ExitCode -ne 0) { throw "Update setup exited $($update.ExitCode)" }
    foreach ($file in $markers) {
        if ((Get-Content -LiteralPath $file -Raw) -cne $marker) { throw "Marker changed: $file" }
    }
    if (-not ((cmdkey "/list:$credential" | Out-String).Contains($marker))) {
        throw 'Upgrade lost the Credential Manager entry'
    }
    $updated = Get-ItemProperty $uninstall
    if ($updated.DisplayVersion -cne $version -or $updated.InstallLocation -ne $installed.InstallLocation) {
        throw "Expected version $version at the previous install location"
    }
    Write-Output "Verified Windows data through $($installed.DisplayVersion) → $version."
} finally {
    foreach ($file in $markers) {
        if (Test-Path -LiteralPath $file) { Remove-Item -LiteralPath $file }
    }
    if ($credentialCreated) { cmdkey "/delete:$credential" }
    Remove-Item -LiteralPath $download
}
