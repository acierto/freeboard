# Install the built setup, start Freeboard and take a picture of the screen.
# For CI: it uses a data folder of its own and fails if the app does not stay
# up, writes no settings or shows no window.
#   scripts/windows/smoke.ps1 <setup.exe> <folder for the picture>
param([Parameter(Mandatory)][string]$Setup, [Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
$setupRun = Start-Process $Setup -ArgumentList '/S' -Wait -PassThru
if ($setupRun.ExitCode) { throw "setup ended with $($setupRun.ExitCode)" }
$exe = "$env:LOCALAPPDATA\Freeboard\freeboard.exe"
$env:FREEBOARD_DATA_DIR = Join-Path $env:TEMP 'freeboard-smoke'
$app = Start-Process $exe -PassThru
Start-Sleep 20
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$area = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$picture = New-Object System.Drawing.Bitmap $area.Width, $area.Height
[System.Drawing.Graphics]::FromImage($picture).CopyFromScreen($area.Location, [System.Drawing.Point]::Empty, $area.Size)
$picture.Save((Join-Path (Resolve-Path $Out) 'windows.png'))
$app.Refresh()
if ($app.HasExited) { throw "Freeboard ended with $($app.ExitCode)" }
Get-Content "$env:FREEBOARD_DATA_DIR\logs\*" -ErrorAction SilentlyContinue
if (-not (Test-Path "$env:FREEBOARD_DATA_DIR\settings.json")) { throw 'no settings were written' }
"window: '$($app.MainWindowTitle)', memory: $([int]($app.WorkingSet64 / 1MB)) MB"
if ($app.MainWindowTitle -ne 'Freeboard') { throw 'no window' }
Stop-Process $app
