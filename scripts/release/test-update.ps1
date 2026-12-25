# Updates a real program on Windows by pressing its buttons, once unpacked and once installed. For
# CI: it changes the sources, and uses the real folders and registry of whoever runs it.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if (-not $env:CI) { throw 'This changes the sources and installs the app, so it only runs in CI.' }
Set-Location "$PSScriptRoot/../.."
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms, System.Drawing

$old = '90.0.0'
$new = '90.0.1'
$work = "$env:RUNNER_TEMP\update"
$data = "$env:APPDATA\com.jamezrin.stretchedx"
New-Item -ItemType Directory "$work\portable" | Out-Null

function Check($what, $holds) {
    if (-not $holds) { throw "Not so: $what" }
    Write-Host "ok: $what"
}
function Wait-For($what, [scriptblock]$answer, $seconds = 40) {
    $end = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $end) {
        $found = try { & $answer } catch { $null }
        if ($found) { return $found }
        Start-Sleep -Milliseconds 250
    }
    throw "Waited in vain for $what"
}
function Find-Element($program, $name) {
    $process = Get-Process stretchedx | Where-Object Path -EQ $program | Select-Object -First 1
    $automation = [Windows.Automation.AutomationElement]
    $of = [Windows.Automation.PropertyCondition]::new($automation::ProcessIdProperty, $process.Id)
    foreach ($window in $automation::RootElement.FindAll('Children', $of)) {
        $named = [Windows.Automation.PropertyCondition]::new($automation::NameProperty, $name)
        foreach ($element in $window.FindAll('Descendants', $named)) {
            $pattern = $null
            if ($element.Current.IsEnabled -and
                $element.TryGetCurrentPattern([Windows.Automation.InvokePattern]::Pattern, [ref]$pattern)) {
                return $pattern
            }
        }
    }
}
function Push-Button($program, $name) {
    (Wait-For "the button $name" { Find-Element $program $name }).Invoke()
    Write-Host "pressed: $name"
}
function Test-Update($program) {
    Check 'it is the old version' ((Get-Item $program).VersionInfo.ProductVersion -eq $old)
    Start-Process $program
    $before = (Wait-For 'the app' { Get-Process stretchedx | Where-Object Path -EQ $program }).Id
    Push-Button $program 'Settings'
    Push-Button $program 'Check for updates'
    Push-Button $program 'Download update'
    Push-Button $program 'Restart now'
    $after = Wait-For 'the new version to start' {
        Get-Process stretchedx | Where-Object { $_.Path -eq $program -and $_.Id -ne $before }
    }
    Check 'the program is the new one' ((Get-FileHash $program).Hash -eq (Get-FileHash "$work\new.exe").Hash)
    # Its window answers, and it knows that nothing newer is there.
    Push-Button $program 'Settings'
    Push-Button $program 'Check for updates'
    Wait-For 'no newer version' {
        (Get-Content "$work\requests.txt" | Where-Object { $_ -eq '/latest.json' }).Count -ge 2
    } | Out-Null
    Check 'the old one has ended' (-not (Get-Process -Id $before -ErrorAction SilentlyContinue))
    # Not with -Filter, for which Windows also counts the program itself.
    $left = @((Get-ChildItem (Split-Path $program)).Name) -like 'stretchedx.exe.*'
    Check "nothing is left next to it: $left" (-not $left)
    Stop-Process -Id $after.Id
    Wait-Process -Id $after.Id -ErrorAction SilentlyContinue
}
function Start-Server {
    Start-Process node 'scripts/release/update-server.mjs', 'serve', $work, $new, "$work\new.exe" `
        -PassThru -NoNewWindow -RedirectStandardOutput "$work\requests.txt"
}

# Only the address, the key and the version differ from a release.
$key = node scripts/release/update-server.mjs key $work
Set-Content src/update/public-key.txt $key
$source = Get-Content -Raw src/update/mod.rs
$changed = $source -replace 'const FEED: &str = "[^"]+"', 'const FEED: &str = "http://127.0.0.1:8123/latest.json"'
Check 'the address could be changed' ($changed -ne $source)
[IO.File]::WriteAllText("$PWD/src/update/mod.rs", $changed)

node scripts/release/cli.mjs prepare --version $new
cargo build --locked --release
Copy-Item target/release/stretchedx.exe "$work\new.exe"
node scripts/release/cli.mjs prepare --version $old
cargo build --locked --release
bash scripts/release/package.sh windows-x64
Copy-Item target/release/stretchedx.exe "$work\portable\stretchedx.exe"

try {
    Write-Host '--- unpacked'
    $server = Start-Server
    Test-Update "$work\portable\stretchedx.exe"
    Stop-Process $server

    Write-Host '--- installed'
    $setup = (Get-Item dist/stretchedx-*-setup.exe).FullName
    $quiet = '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART'
    Check 'it installs' ((Start-Process $setup $quiet -Wait -PassThru).ExitCode -eq 0)
    $folder = "$env:LOCALAPPDATA\Programs\Stretched X"
    $server = Start-Server
    Test-Update "$folder\stretchedx.exe"
    $entry = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\com.jamezrin.stretchedx_is1'
    Check 'Windows lists the new version' ((Get-ItemProperty $entry).DisplayVersion -eq $new)
    Check 'it uninstalls' ((Start-Process "$folder\unins000.exe" $quiet -Wait -PassThru).ExitCode -eq 0)
    Wait-For 'the folder to go' { -not (Test-Path $folder) } | Out-Null
    Check 'nothing is left of it' $true
}
catch {
    # What was on the screen and in the log tells most.
    $screen = [Windows.Forms.SystemInformation]::VirtualScreen
    $picture = [Drawing.Bitmap]::new($screen.Width, $screen.Height)
    [Drawing.Graphics]::FromImage($picture).CopyFromScreen($screen.Location, [Drawing.Point]::Empty, $screen.Size)
    $picture.Save("$work\screen.png")
    Get-ChildItem $data -Recurse -Filter '*.log*' -ErrorAction SilentlyContinue | Get-Content | Write-Host
    throw
}
finally {
    if ($server) { Stop-Process $server -ErrorAction SilentlyContinue }
}
