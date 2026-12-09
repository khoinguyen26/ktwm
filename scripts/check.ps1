# The one check: formatting, file size, clippy, tests. Run it before calling a change done.
#   .\scripts\check.ps1
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')

function Step($name) { Write-Host "`n== $name" -ForegroundColor Cyan }
function Run([string]$exe, [string[]]$argv) {
    & $exe @argv
    if ($LASTEXITCODE -ne 0) { throw "$exe $($argv -join ' ') failed ($LASTEXITCODE)" }
}

Step 'fmt'
Run cargo @('fmt', '--all', '--', '--check')

Step 'file size'
# Non-test lines = lines before the first #[cfg(test)]. Warn above 800, fail above 1500.
# Test files (tests.rs, *_tests.rs, anything under a tests\ folder) warn above 1000.
$soft = 800; $hard = 1500; $testCap = 1000; $errors = 0
Get-ChildItem -Path src, tests -Recurse -Filter *.rs -ErrorAction SilentlyContinue | ForEach-Object {
    $rel = Resolve-Path -Relative $_.FullName
    $lines = @(Get-Content $_.FullName)
    if ($_.Name -match '^(tests?|.*_tests)\.rs$' -or $rel -match '[\\/]tests[\\/]') {
        if ($lines.Count -gt $testCap) { Write-Host "warn   $($lines.Count) test lines  $rel" -ForegroundColor Yellow }
        return
    }
    $cut = 0
    while ($cut -lt $lines.Count -and $lines[$cut] -notmatch '^\s*#\[cfg\(test\)\]') { $cut++ }
    if ($cut -gt $hard) { Write-Host "ERROR  $cut lines  $rel (limit $hard; split a module out)" -ForegroundColor Red; $errors++ }
    elseif ($cut -gt $soft) { Write-Host "warn   $cut lines  $rel (soft limit $soft)" -ForegroundColor Yellow }
}
if ($errors -gt 0) { throw "$errors file(s) over $hard non-test lines" }

Step 'clippy'
Run cargo @('clippy', '--locked', '--all-targets', '--', '-D', 'warnings')

Step 'test'
Run cargo @('test', '--locked', '--all-targets')

if (Test-Path .git) {
    Step 'diff'
    Run git @('diff', '--check')
}

Write-Host "`nAll checks passed." -ForegroundColor Green
