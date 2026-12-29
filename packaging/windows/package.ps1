#requires -Version 7.0
[CmdletBinding()]
param(
    [switch] $SkipBuild,
    [switch] $Installer,
    [switch] $LegacyJs,
    [switch] $NativeOnly,
    [ValidateSet('x64', 'arm64')]
    [string] $Architecture,
    [string] $MakeNsis = 'makensis.exe',
    [string] $OutputDirectory
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ($LegacyJs -and $NativeOnly) { throw '不能同时指定 -LegacyJs 和 -NativeOnly。' }
if (-not $IsWindows) { throw '请在 Windows 系统中打包。' }

$root = (Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
$target = Join-Path $root 'target\packed'
# 不传架构时保留原有本机打包路径。显式指定时按 Rust target 隔离产物。
$buildDir = $target
$targetArgs = @()
if ($Architecture) {
    $triple = if ($Architecture -eq 'arm64') { 'aarch64-pc-windows-msvc' } else { 'x86_64-pc-windows-msvc' }
    $targetArgs = @('--target', $triple)
    $buildDir = Join-Path $target $triple
}
$binary = Join-Path $buildDir 'release\rtools.exe'
$example = Join-Path $root 'crates\wasm\examples\ascii-uppercase'
if (-not $OutputDirectory) { $OutputDirectory = Join-Path $target 'dist' }
$out = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
$manifest = Get-Content -LiteralPath "$root\Cargo.toml" -Raw
if ($manifest -notmatch '(?m)^version\s*=\s*"(\d+\.\d+\.\d+)"\s*$') {
    throw '根 Cargo.toml 需要 x.y.z 格式的发行版号。'
}
$version = $Matches[1]

if (-not $SkipBuild) {
    Push-Location -LiteralPath $root
    try {
        [string[]] $features = if ($NativeOnly) { @('--no-default-features') } else { @('--features','legacy-js') }
        cargo build --locked --release --package rtools --target-dir $target @targetArgs @features
        if ($LASTEXITCODE -ne 0) { throw "Cargo 构建失败，退出码 $LASTEXITCODE" }
    } finally { Pop-Location }
}

# 根据发布程序自身的 PE 头命名，避免把交叉编译的产物标记为本机架构。
function Get-WindowsArchitecture([string] $Path) {
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($Path))
    try {
        if ($reader.ReadUInt16() -ne 0x5a4d) { throw "缺少 MZ 文件头，$Path" }
        $reader.BaseStream.Position = 0x3c
        $reader.BaseStream.Position = $reader.ReadUInt32()
        if ($reader.ReadUInt32() -ne 0x4550) { throw "缺少 PE 文件头，$Path" }
        switch ($reader.ReadUInt16()) {
            0x8664 { return 'x64' }
            0xaa64 { return 'arm64' }
            0x014c { return 'x86' }
            default { throw "未知的 Windows 架构，$Path" }
        }
    } finally { $reader.Dispose() }
}

# 只从固定清单取文件。不要扫描 release 目录或用户插件目录。
$files = [ordered]@{
    'rtools.exe' = $binary
    'LICENSE' = "$root\LICENSE"
    'PHOSPHOR-LICENSE.txt' = "$root\assets\tools\PHOSPHOR-LICENSE.txt"
    'README.md' = "$root\README.md"
    'examples/ascii-uppercase/plugin.json' = "$example\plugin.json"
    'examples/ascii-uppercase/plugin.wasm' = "$example\plugin.wasm"
}
foreach ($path in $files.Values) {
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "缺少发布文件 $path" }
}
$arch = Get-WindowsArchitecture $binary
if ($Architecture -and $arch -ne $Architecture) {
    throw "程序架构不符，期望 $Architecture，实际 $arch。"
}
$name = "RTools-$version-windows-$arch"
if ($LegacyJs) { $name += '-legacy-js' }
if ($NativeOnly) { $name += '-native' }
$zip = Join-Path $out "$name.zip"
$setup = Join-Path $out "$name-setup.exe"
[void][IO.Directory]::CreateDirectory($out)

function Write-ReleaseHash([string] $Path) {
    $hash = (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
    $leaf = [IO.Path]::GetFileName($Path)
    Set-Content -LiteralPath "$Path.sha256" -Value "$hash  $leaf" -Encoding ascii
    Write-Output "$Path  SHA256 $hash"
}

# 逐项解压校验，全部匹配后才替换同版本的上一次发布包。
$candidate = Join-Path $out "$name-$([guid]::NewGuid().ToString('N')).tmp"
try {
    $archive = [IO.Compression.ZipFile]::Open($candidate, 'Create')
    try {
        foreach ($file in $files.GetEnumerator()) {
            [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                $archive, $file.Value, $file.Key, [IO.Compression.CompressionLevel]::Optimal)
        }
    } finally { $archive.Dispose() }
    $archive = [IO.Compression.ZipFile]::OpenRead($candidate)
    try {
        if ($archive.Entries.Count -ne $files.Count) { throw 'ZIP 文件数量不匹配。' }
        foreach ($file in $files.GetEnumerator()) {
            $entry = $archive.GetEntry($file.Key)
            if ($null -eq $entry) { throw "ZIP 缺少 $($file.Key)" }
            $stream = $entry.Open()
            try { $actual = Get-FileHash -InputStream $stream -Algorithm SHA256 }
            finally { $stream.Dispose() }
            $expected = Get-FileHash -LiteralPath $file.Value -Algorithm SHA256
            if ($actual.Hash -ne $expected.Hash) { throw "ZIP 内容不匹配，$($file.Key)" }
        }
    } finally { $archive.Dispose() }
    [IO.File]::Move($candidate, $zip, $true)
} finally {
    if (Test-Path -LiteralPath $candidate -PathType Leaf) { Remove-Item -LiteralPath $candidate }
}
Write-ReleaseHash $zip

if ($Installer) {
    $compiler = (Get-Command -Name $MakeNsis -CommandType Application -ErrorAction Stop).Source
    $candidate = Join-Path $out "$name-$([guid]::NewGuid().ToString('N')).tmp.exe"
    try {
        # 安装向导与 ZIP 必须使用同一个已核对架构的程序。
        $displayArch = if ($arch -eq 'arm64') { 'ARM64' } else { $arch }
        & $compiler /V2 /INPUTCHARSET UTF8 "/DROOT=$root" "/DBINARY=$binary" "/DVERSION=$version" "/DARCH=$displayArch" "/DSETUP=$candidate" "$PSScriptRoot\installer.nsi"
        if ($LASTEXITCODE -ne 0) { throw "NSIS 编译失败，退出码 $LASTEXITCODE" }
        [void](Get-WindowsArchitecture $candidate)
        $info = [Diagnostics.FileVersionInfo]::GetVersionInfo($candidate)
        if ($info.ProductName -ne 'RTools' -or $info.FileVersion -ne $version) {
            throw '安装包产品名称或版本与发布配置不符。'
        }
        [IO.File]::Move($candidate, $setup, $true)
    } finally {
        if (Test-Path -LiteralPath $candidate -PathType Leaf) { Remove-Item -LiteralPath $candidate }
    }
    Write-ReleaseHash $setup
}
