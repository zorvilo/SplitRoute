# 构建带签名的 Windows 更新包和 GitHub Releases 更新清单。
# 作者 lhy

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$configPath = Join-Path $repo 'src-tauri/tauri.conf.json'
$config = Get-Content -Raw -LiteralPath $configPath | ConvertFrom-Json
$version = $config.version
$previousKey = $env:TAURI_SIGNING_PRIVATE_KEY

Push-Location -LiteralPath $repo
try {
    if (-not $previousKey) {
        $keyPath = Join-Path $env:USERPROFILE '.tauri/splitroute.key'
        if (-not (Test-Path -LiteralPath $keyPath -PathType Leaf)) {
            throw '请设置 TAURI_SIGNING_PRIVATE_KEY 或恢复本机 SplitRoute 签名私钥。'
        }
        $publicKey = (Get-Content -Raw -LiteralPath "$keyPath.pub").Trim()
        if ($publicKey -ne $config.plugins.updater.pubkey) {
            throw '本机签名密钥与应用更新公钥不匹配。'
        }
        $env:TAURI_SIGNING_PRIVATE_KEY = $keyPath
    }

    $releaseConfig = Join-Path $repo 'src-tauri/tauri.release.conf.json'
    npm.cmd run tauri -- build --bundles nsis --config "$releaseConfig"
    if ($LASTEXITCODE -ne 0) { throw '带签名的安装包构建失败。' }

    $target = Join-Path $repo 'src-tauri/target/release'
    $installer = Join-Path $target "bundle/nsis/SplitRoute_${version}_x64-setup.exe"
    $signature = (Get-Content -Raw -LiteralPath "$installer.sig").Trim()
    if (-not $signature) { throw '未生成更新签名。' }

    $output = Join-Path $repo "build/release/v$version"
    New-Item -ItemType Directory -Path $output -Force | Out-Null
    $name = "SplitRoute-$version-x64-setup.exe"
    Copy-Item -LiteralPath $installer -Destination (Join-Path $output $name)
    Copy-Item -LiteralPath "$installer.sig" -Destination (Join-Path $output "$name.sig")
    Copy-Item -LiteralPath (Join-Path $target 'splitroute.exe') -Destination (Join-Path $output "SplitRoute-$version.exe")
    Copy-Item -LiteralPath (Join-Path $repo 'LICENSE') -Destination $output

    $manifest = @{
        version = $version
        platforms = @{
            'windows-x86_64' = @{
                url = "https://github.com/zorvilo/SplitRoute/releases/download/v$version/$name"
                signature = $signature
            }
        }
    } | ConvertTo-Json -Depth 5
    [IO.File]::WriteAllText((Join-Path $output 'latest.json'), $manifest)

    # Gitee 清单提交到 main 根目录；安装包必须先上传对应发行版。
    $gitee = Join-Path $output 'gitee'
    New-Item -ItemType Directory -Path $gitee -Force | Out-Null
    $giteeManifest = $manifest.Replace(
        "https://github.com/zorvilo/SplitRoute/releases/download/",
        "https://gitee.com/liuliang6666/split-route/releases/download/"
    )
    [IO.File]::WriteAllText((Join-Path $gitee 'latest.json'), $giteeManifest)

    $names = @($name, "$name.sig", "SplitRoute-$version.exe", 'LICENSE', 'latest.json')
    $checksums = foreach ($file in $names) {
        $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $output $file)).Hash.ToLowerInvariant()
        "$hash  $file"
    }
    $checksums | Set-Content -LiteralPath (Join-Path $output 'SHA256SUMS.txt') -Encoding ascii
    Write-Output $output
} finally {
    $env:TAURI_SIGNING_PRIVATE_KEY = $previousKey
    Pop-Location
}
