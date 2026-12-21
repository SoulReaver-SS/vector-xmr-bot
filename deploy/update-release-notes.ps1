# One-time: copy each release's section from CHANGELOG.md onto its GitHub release
# (title + notes). Needs the GitHub CLI logged in: winget install GitHub.cli; gh auth login
# Run from the repo folder: powershell -ExecutionPolicy Bypass -File deploy\update-release-notes.ps1

$repo = "SoulReaver-SS/vector-xmr-bot"
$text = Get-Content -Raw CHANGELOG.md
$sections = [regex]::Matches($text, '(?ms)^## (v[\d.]+)(?::\s*(.*?))?\r?\n(.*?)(?=^## |\z)')
$tags = @(gh release list -R $repo -L 100 --json tagName -q '.[].tagName')
$prevOf = @{}
$order = $sections | ForEach-Object { $_.Groups[1].Value }
for ($i = 0; $i -lt $order.Count - 1; $i++) { $prevOf[$order[$i]] = $order[$i + 1] }

foreach ($m in $sections) {
    $tag = $m.Groups[1].Value
    if ($tags -notcontains $tag) { Write-Host "skip $tag (no release)"; continue }
    $title = if ($m.Groups[2].Value) { "${tag}: $($m.Groups[2].Value.Trim())" } else { $tag }
    $notes = $m.Groups[3].Value.Trim()
    if ($prevOf[$tag]) {
        $notes += "`n`n**Full Changelog**: https://github.com/$repo/compare/$($prevOf[$tag])...$tag"
    }
    $file = New-TemporaryFile
    Set-Content -Path $file -Value $notes -Encoding utf8
    gh release edit $tag -R $repo --title $title --notes-file $file
    Remove-Item $file
    Write-Host "updated $tag"
}
