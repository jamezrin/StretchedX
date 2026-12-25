# Installs what package.sh made, looks at the result and uninstalls it again. For CI: it uses the
# real folders and registry of whoever runs it.
$ErrorActionPreference = 'Stop'
if (-not $env:CI) { throw 'This installs and removes the real app, so it only runs in CI.' }

$setup = (Get-Item "$PSScriptRoot/../../dist/stretchedx-*-setup.exe").FullName
$version = (Split-Path $setup -Leaf) -replace '^stretchedx-(.+)-windows-x64-setup\.exe$', '$1'
$folder = "$env:LOCALAPPDATA\Programs\Stretched X"
$program = "$folder\stretchedx.exe"
$shortcut = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Stretched X.lnk"
$entry = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\com.jamezrin.stretchedx_is1'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$quiet = '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART'

function Check($what, $holds) {
    if (-not $holds) { throw "Not so: $what" }
    Write-Host "ok: $what"
}
function Start-Quietly($file, $arguments) {
    (Start-Process $file $arguments -Wait -PassThru).ExitCode
}
function Get-StartAtSignIn { (Get-ItemProperty $run).'Stretched X' }

$running = [Threading.Mutex]::new($false, 'com.jamezrin.stretchedx.running')
Check 'it does not install while the app runs' ((Start-Quietly $setup $quiet) -ne 0)
Check 'and changes nothing then' (-not (Test-Path $folder))
$running.Dispose()

Check 'it installs' ((Start-Quietly $setup $quiet) -eq 0)
Check 'the program is the one that was built' ((Get-FileHash $program).Hash -eq
    (Get-FileHash "$PSScriptRoot/../../target/release/stretchedx.exe").Hash)
Check 'it is in the Start menu' (Test-Path $shortcut)
Check 'Windows lists its version' ((Get-ItemProperty $entry).DisplayVersion -eq $version)
Check 'it installs again over itself' ((Start-Quietly $setup $quiet) -eq 0)

$uninstall = "$folder\unins000.exe"
$running = [Threading.Mutex]::new($false, 'com.jamezrin.stretchedx.running')
Check 'it does not uninstall while the app runs' ((Start-Quietly $uninstall $quiet) -ne 0)
Check 'and keeps the program then' (Test-Path $program)
$running.Dispose()

if (-not (Test-Path $run)) { New-Item $run | Out-Null }
Set-ItemProperty $run 'Stretched X' '"C:\Elsewhere\stretchedx.exe" --minimized'
Set-Content "$program.old" 'left by an update'
Check 'it uninstalls' ((Start-Quietly $uninstall $quiet) -eq 0)
# The uninstaller ends before its last helper has removed the folder.
for ($tries = 0; (Test-Path $folder) -and $tries -lt 50; $tries++) { Start-Sleep -Milliseconds 200 }
Check 'nothing is left of it' (-not ((Test-Path $folder) -or (Test-Path $shortcut) -or (Test-Path $entry)))
Check 'another copy still starts at sign-in' ((Get-StartAtSignIn) -like '"C:\Elsewhere\*')

Check 'it installs once more' ((Start-Quietly $setup $quiet) -eq 0)
Set-ItemProperty $run 'Stretched X' "`"$program`" --minimized"
Check 'it uninstalls once more' ((Start-Quietly $uninstall $quiet) -eq 0)
Check 'it no longer starts at sign-in' (-not (Get-StartAtSignIn))
