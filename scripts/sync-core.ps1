# Synchronizes crates/core with a sibling ../boxpilot checkout using 3-way
# git merge-file so boxpilot-tui's BSD & detached-host extensions stay intact.
$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent $PSScriptRoot
$Upstream = if ($env:BOXPILOT_UPSTREAM) { $env:BOXPILOT_UPSTREAM } else { Join-Path (Split-Path -Parent $Root) "boxpilot" }
$CoreDir = Join-Path $Root "crates\core"
$RevFile = Join-Path $CoreDir ".upstream-rev"
$TreeFile = Join-Path $CoreDir ".upstream-tree"

if (-not (Test-Path (Join-Path $Upstream "crates\core"))) {
    Write-Error "Sibling boxpilot repository not found at $Upstream"
    exit 1
}

$NewRev = (git -C $Upstream rev-parse HEAD).Trim()
$NewTree = (git -C $Upstream rev-parse "HEAD:crates/core").Trim()
$OldRev = if (Test-Path $RevFile) { (Get-Content $RevFile -Raw).Trim() } else { "" }
$OldTree = if (Test-Path $TreeFile) { (Get-Content $TreeFile -Raw).Trim() } else { "" }
$Dirty = git -C $Upstream status --porcelain crates/core

if (($NewTree -eq $OldTree) -and (-not $Dirty)) {
    Write-Host "crates/core is already in sync with $Upstream ($NewRev)."
    exit 0
}

$TmpBase = Join-Path ([System.IO.Path]::GetTempPath()) ("boxpilot-core-sync-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $TmpBase | Out-Null
try {
    $UpstreamCore = Join-Path $Upstream "crates\core"
    $Files = Get-ChildItem -Path $UpstreamCore -Recurse -File
    $HadConflict = $false
    foreach ($File in $Files) {
        $Rel = $File.FullName.Substring($UpstreamCore.Length + 1).Replace('\', '/')
        $Dst = Join-Path $CoreDir $Rel
        $DstDir = Split-Path -Parent $Dst
        if (-not (Test-Path $DstDir)) {
            New-Item -ItemType Directory -Force -Path $DstDir | Out-Null
        }
        if (-not (Test-Path $Dst)) {
            Copy-Item -Path $File.FullName -Destination $Dst -Force
            continue
        }
        $BaseFile = Join-Path $TmpBase ($Rel.Replace('/', '_'))
        if ($OldRev) {
            $ErrorActionPreference = "SilentlyContinue"
            git -C $Upstream show "${OldRev}:crates/core/$Rel" > $BaseFile 2>$null
            $HasBase = ($LASTEXITCODE -eq 0)
            $ErrorActionPreference = "Stop"
            if ($HasBase) {
                git merge-file $Dst $BaseFile $File.FullName
                if ($LASTEXITCODE -ne 0) {
                    Write-Warning "Conflict in crates/core/$Rel — resolve markers before committing."
                    $HadConflict = $true
                }
                continue
            }
        }
        Copy-Item -Path $File.FullName -Destination $Dst -Force
    }
    Set-Content -NoNewline -Path $RevFile -Value $NewRev
    Set-Content -NoNewline -Path $TreeFile -Value $NewTree
    if ($HadConflict) { exit 2 }
    Write-Host "Synced crates/core from $Upstream ($NewRev)."
} finally {
    Remove-Item -Recurse -Force $TmpBase -ErrorAction SilentlyContinue
}
