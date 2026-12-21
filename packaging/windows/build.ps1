# Baut das MSI für Windows 10/11 x64.
# Voraussetzungen: Rust (MSVC), LLVM (LIBCLANG_PATH), FFmpeg shared-Build mit include/lib/bin in $env:FFMPEG_DIR,
# WiX 5 (dotnet tool install --global wix --version 5.0.2), pandoc optional (Anleitung als HTML).
param([string]$Out = "dist")
$ErrorActionPreference = "Stop"
$root = Resolve-Path "$PSScriptRoot\..\.."
Set-Location $root
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.*)"').Matches[0].Groups[1].Value

cargo build --release --locked
if ($LASTEXITCODE -ne 0) { throw "cargo build fehlgeschlagen" }

$stage = Join-Path $root "target\msi-stage"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force "$stage\native-messaging", "$stage\extension" | Out-Null
Copy-Item target\release\stream-analyzer.exe $stage
Copy-Item "$env:FFMPEG_DIR\bin\*.dll" $stage
Copy-Item packaging\windows\stream-analyzer.ico $stage
Copy-Item LICENSE "$stage\LICENSE.txt"
Copy-Item -Recurse extension\* "$stage\extension"

# Manifeste: der Browser startet stream-analyzer.exe direkt (keine .bat, kein Konsolenfenster)
# relativ zum Manifest (Chrome, Edge und Firefox erlauben das unter Windows)
$exe = "..\stream-analyzer.exe"
& "$stage\stream-analyzer.exe" native-manifest --path $exe | Out-File -Encoding ascii "$stage\native-messaging\de.traxpoint.streamanalyzer.json"
& "$stage\stream-analyzer.exe" native-manifest --path $exe --firefox | Out-File -Encoding ascii "$stage\native-messaging\de.traxpoint.streamanalyzer.firefox.json"

# Anleitungen (HTML, wenn pandoc da ist; sonst Markdown)
foreach ($doc in "ANLEITUNG", "SCHNELLANLEITUNG") {
  if (Get-Command pandoc -ErrorAction SilentlyContinue) {
    pandoc -s --metadata title="StreamAnalyzer – $doc" "docs\$doc.md" -o "$stage\$doc.html"
  } else {
    Copy-Item "docs\$doc.md" "$stage\$doc.html"
  }
}

New-Item -ItemType Directory -Force $Out | Out-Null
$msi = Join-Path $Out "stream-analyzer-$version-windows-x64.msi"
wix build packaging\windows\stream-analyzer.wxs -arch x64 -d Version=$version -d Stage=$stage -o $msi
if ($LASTEXITCODE -ne 0) { throw "wix build fehlgeschlagen" }
(Get-FileHash $msi -Algorithm SHA256).Hash.ToLower() + "  " + (Split-Path $msi -Leaf) | Out-File -Encoding ascii "$msi.sha256"
Write-Host "Fertig: $msi"
