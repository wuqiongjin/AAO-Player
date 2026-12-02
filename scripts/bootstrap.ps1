#Requires -Version 5.1
<#
.SYNOPSIS
    AAO Player Windows 开发环境引导（幂等）。

.DESCRIPTION
    版本唯一来源为仓库根 versions.env（Node/Rust targets 分别以 .nvmrc /
    rust-toolchain.toml 为准），与 scripts/bootstrap.sh 共用同一份读取逻辑。
    JDK 17 / Rust stable + 4 个 Android target / cargo-ndk 由 -Fix 补齐。

    默认只做检查；-Fix 才会安装缺失组件（winget / nvm / rustup / sdkmanager）。

.EXAMPLE
    .\scripts\bootstrap.ps1
    .\scripts\bootstrap.ps1 -Fix
    .\scripts\bootstrap.ps1 -Deps
    .\scripts\bootstrap.ps1 -NoAndroid
#>
[CmdletBinding()]
param(
    [switch]$Fix,
    [switch]$Deps,
    [switch]$NoAndroid,
    [switch]$NoRust,
    [switch]$NoNode
)

$ErrorActionPreference = 'Stop'
$RepoRoot = Split-Path -Parent $PSScriptRoot

# Windows PowerShell 5.1 默认按控制台代码页输出，统一成 UTF-8 避免中文乱码
try { [Console]::OutputEncoding = [System.Text.Encoding]::UTF8 } catch { }
$OutputEncoding = [System.Text.Encoding]::UTF8

# 从仓库根 versions.env 读取版本，禁止在此写死字面量
$VersionsFile = Join-Path $RepoRoot 'versions.env'
if (-not (Test-Path $VersionsFile)) { throw "缺少版本基线文件：$VersionsFile" }
$Versions = @{}
foreach ($Line in (Get-Content $VersionsFile)) {
    if ($Line -match '^\s*([A-Za-z_][A-Za-z0-9_]*)=(.*?)\s*$') {
        $Versions[$Matches[1]] = $Matches[2]
    }
}
function Get-Version([string]$Key) {
    if (-not $Versions.ContainsKey($Key)) { throw "versions.env 缺少 $Key" }
    return $Versions[$Key]
}
$NodeMajor = Get-Version 'AAO_NODE_MAJOR'
$AndroidPlatform = Get-Version 'AAO_ANDROID_PLATFORM'
$AndroidBuildTools = Get-Version 'AAO_ANDROID_BUILD_TOOLS'
$AndroidNdk = Get-Version 'AAO_ANDROID_NDK_VERSION'
$AndroidCmake = Get-Version 'AAO_ANDROID_CMAKE_VERSION'
$AndroidCmdlineTools = Get-Version 'AAO_ANDROID_CMDLINE_TOOLS'
# Rust targets 唯一来源：仓库根 rust-toolchain.toml
$ToolchainFile = Join-Path $RepoRoot 'rust-toolchain.toml'
if (-not (Test-Path $ToolchainFile)) { throw "缺少 Rust 工具链文件：$ToolchainFile" }
$ToolchainText = Get-Content $ToolchainFile -Raw
$TargetsMatch = [regex]::Match($ToolchainText, '(?ms)^\s*targets\s*=\s*\[(?<items>.*?)\]')
if (-not $TargetsMatch.Success) { throw "rust-toolchain.toml 缺少 targets 数组" }
$RustTargets = @(
    [regex]::Matches($TargetsMatch.Groups['items'].Value, '"([^"]+)"') |
        ForEach-Object { $_.Groups[1].Value }
)
if ($RustTargets.Count -eq 0) { throw "rust-toolchain.toml 的 targets 为空" }

$script:Failures = New-Object System.Collections.ArrayList

function Write-Ok([string]$Message) { Write-Host "  [ok]   $Message" -ForegroundColor Green }
function Write-Warn([string]$Message) { Write-Host "  [warn] $Message" -ForegroundColor Yellow }
function Write-Fail([string]$Message) {
    Write-Host "  [fail] $Message" -ForegroundColor Red
    [void]$script:Failures.Add($Message)
}
function Write-Info([string]$Message) { Write-Host "  - $Message" -ForegroundColor Gray }

function Test-Node {
    $node = Get-Command node.exe -ErrorAction SilentlyContinue
    if (-not $node) {
        Write-Fail "Node.js 未安装（需要 $NodeMajor LTS）"
        return $false
    }
    $raw = (& node --version 2>$null)
    if (-not $raw) {
        Write-Fail "无法读取 Node.js 版本"
        return $false
    }
    $version = $raw.Trim().TrimStart('v')
    $major = [int]($version.Split('.')[0])
    $ok = $false
    if ($major -eq 22 -and [version]$version -ge [version](Get-Version 'AAO_NODE_MIN_22')) { $ok = $true }
    if ($major -eq 24 -and [version]$version -ge [version](Get-Version 'AAO_NODE_MIN_24')) { $ok = $true }
    if ($major -ge 26 -and [version]$version -ge [version](Get-Version 'AAO_NODE_MIN_26')) { $ok = $true }
    if ($ok) {
        Write-Ok "Node.js v$version"
        return $true
    }
    if ($major -eq 25) {
        Write-Fail "Node.js v$version 是奇数版本，Expo SDK 58 不支持；请切到 24 LTS"
    }
    else {
        Write-Fail "Node.js v$version 不满足 Expo SDK 58（^$(Get-Version 'AAO_NODE_MIN_22') || ^$(Get-Version 'AAO_NODE_MIN_24') || >=$([int](Get-Version 'AAO_NODE_MIN_26'))）"
    }
    return $false
}

function Install-Node {
    $nvm = Get-Command nvm.exe -ErrorAction SilentlyContinue
    if ($nvm) {
        Write-Info "nvm install $NodeMajor"
        & nvm install $NodeMajor
        if ($LASTEXITCODE -ne 0) { Write-Warn "nvm install 失败"; return }
        & nvm use $NodeMajor
        return
    }
    $winget = Get-Command winget.exe -ErrorAction SilentlyContinue
    if ($winget) {
        Write-Info "winget install OpenJS.NodeJS.LTS"
        & winget install --id OpenJS.NodeJS.LTS --silent --accept-package-agreements --accept-source-agreements
        Write-Warn "安装完成后需要重开终端，让 PATH 生效"
        return
    }
    Write-Warn "未找到 nvm 或 winget：请手动安装 Node $NodeMajor LTS"
}

function Find-Java {
    if ($env:JAVA_HOME) {
        $candidate = Join-Path $env:JAVA_HOME 'bin\java.exe'
        if (Test-Path $candidate) { return $candidate }
    }
    $java = Get-Command java.exe -ErrorAction SilentlyContinue
    if ($java) { return $java.Source }
    return $null
}

function Test-Jdk {
    $jdkMajor = [int](Get-Version 'AAO_JDK_MAJOR')
    $java = Find-Java
    if (-not $java) {
        Write-Fail "未找到 JDK（需要 $jdkMajor+）"
        return $false
    }
    $line = (& $java -version 2>&1 | Select-Object -First 1).ToString()
    if ($line -match 'version "(\d+)') {
        $major = [int]$Matches[1]
        if ($major -ge $jdkMajor) {
            Write-Ok "JDK $major（$java）"
            return $true
        }
        Write-Fail "JDK $major 过低，需要 $jdkMajor+"
        return $false
    }
    Write-Fail "无法识别 JDK 版本：$line"
    return $false
}

function Install-Jdk {
    $jdkMajor = Get-Version 'AAO_JDK_MAJOR'
    $wingetId = "EclipseAdoptium.Temurin.$jdkMajor.JDK"
    $winget = Get-Command winget.exe -ErrorAction SilentlyContinue
    if (-not $winget) {
        Write-Warn "未找到 winget：请安装 JDK $jdkMajor 并设置 JAVA_HOME"
        return
    }
    Write-Info "winget install $wingetId"
    & winget install --id $wingetId --silent --accept-package-agreements --accept-source-agreements
    if ($LASTEXITCODE -ne 0) { Write-Warn "JDK 安装失败"; return }

    $base = 'C:\Program Files\Eclipse Adoptium'
    $jdk = Get-ChildItem -Path $base -Directory -Filter "jdk-$jdkMajor*" -ErrorAction SilentlyContinue |
        Sort-Object Name -Descending | Select-Object -First 1
    if ($jdk) {
        [Environment]::SetEnvironmentVariable('JAVA_HOME', $jdk.FullName, 'User')
        $env:JAVA_HOME = $jdk.FullName
        Write-Info "JAVA_HOME=$($jdk.FullName)"
    }
}

function Test-Rust {
    $cargo = Get-Command cargo.exe -ErrorAction SilentlyContinue
    if (-not $cargo) {
        Write-Fail "Rust 未安装（需要 stable + Android targets）"
        return $false
    }
    Write-Ok (& cargo --version)

    $rustup = Get-Command rustup.exe -ErrorAction SilentlyContinue
    $status = $true
    if ($rustup) {
        $installed = & rustup target list --installed
        foreach ($target in $RustTargets) {
            if (-not ($installed -contains $target)) {
                Write-Fail "缺少 Rust target: $target"
                $status = $false
            }
        }
    }
    else {
        Write-Warn "rustup 未找到，跳过 Android target 校验"
    }

    $cargoNdk = Get-Command cargo-ndk.exe -ErrorAction SilentlyContinue
    if (-not $cargoNdk) {
        Write-Fail "cargo-ndk 未安装"
        $status = $false
    }
    else {
        Write-Ok 'cargo-ndk 已安装'
    }
    return $status
}

function Install-Rust {
    if (-not (Get-Command cargo.exe -ErrorAction SilentlyContinue)) {
        $winget = Get-Command winget.exe -ErrorAction SilentlyContinue
        if ($winget) {
            Write-Info 'winget install Rustlang.Rustup'
            & winget install --id Rustlang.Rustup --silent --accept-package-agreements --accept-source-agreements
        }
        else {
            $arch = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'aarch64-pc-windows-msvc' } else { 'x86_64-pc-windows-msvc' }
            $init = Join-Path $env:TEMP 'rustup-init.exe'
            Write-Info '下载 rustup-init.exe'
            Invoke-WebRequest -Uri "https://static.rust-lang.org/rustup/dist/$arch/rustup-init.exe" -OutFile $init -UseBasicParsing
            & $init -y --profile minimal --default-toolchain stable
        }

        $env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"
        if (-not (Get-Command rustup.exe -ErrorAction SilentlyContinue)) {
            Write-Warn 'Rust 安装后当前会话仍找不到 rustup，请重开终端后重跑 -Fix'
            return
        }
        & rustup default stable
    }

    if (Get-Command rustup.exe -ErrorAction SilentlyContinue) {
        Write-Info 'rustup target add'
        & rustup target add @RustTargets
    }

    $cargoNdk = Get-Command cargo-ndk.exe -ErrorAction SilentlyContinue
    if (-not $cargoNdk) {
        Write-Info 'cargo install cargo-ndk --locked'
        & cargo install cargo-ndk --locked
    }
}

function Find-AndroidSdk {
    if ($env:ANDROID_HOME -and (Test-Path $env:ANDROID_HOME)) { return $env:ANDROID_HOME }
    if ($env:ANDROID_SDK_ROOT -and (Test-Path $env:ANDROID_SDK_ROOT)) { return $env:ANDROID_SDK_ROOT }
    $default = Join-Path $env:LOCALAPPDATA 'Android\Sdk'
    if (Test-Path $default) { return $default }
    return $null
}

function Find-SdkManager([string]$Sdk) {
    $candidate = Join-Path $Sdk 'cmdline-tools\latest\bin\sdkmanager.bat'
    if (Test-Path $candidate) { return $candidate }
    $legacy = Join-Path $Sdk 'tools\bin\sdkmanager.bat'
    if (Test-Path $legacy) { return $legacy }
    return $null
}

function Test-Android {
    $sdk = Find-AndroidSdk
    if (-not $sdk) {
        Write-Fail '未找到 Android SDK（设置 ANDROID_HOME 或 ANDROID_SDK_ROOT）'
        return $false
    }
    Write-Ok "Android SDK $sdk"

    $status = $true
    if (-not (Find-SdkManager $sdk)) {
        Write-Fail '未找到 sdkmanager（需要 Android cmdline-tools）'
        $status = $false
    }

    $adb = Join-Path $sdk 'platform-tools\adb.exe'
    if (Test-Path $adb) {
        Write-Ok "adb $(& $adb version 2>$null | Select-Object -First 1)"
    }
    else {
        Write-Fail '缺少 platform-tools（adb）'
        $status = $false
    }

    $platformAlt = $AndroidPlatform.Split('.')[0]
    $platformOk = (Test-Path (Join-Path $sdk "platforms\$AndroidPlatform")) -or (Test-Path (Join-Path $sdk "platforms\$platformAlt"))
    if ($platformOk) {
        Write-Ok "SDK platforms\$AndroidPlatform"
    }
    else {
        Write-Fail "缺少 SDK platforms\$AndroidPlatform"
        $status = $false
    }

    foreach ($pkg in @("build-tools\$AndroidBuildTools", "ndk\$AndroidNdk", "cmake\$AndroidCmake")) {
        if (Test-Path (Join-Path $sdk $pkg)) {
            Write-Ok "SDK $pkg"
        }
        else {
            Write-Fail "缺少 SDK $pkg"
            $status = $false
        }
    }
    return $status
}

function Install-CmdlineTools([string]$Sdk) {
    $zip = Join-Path $env:TEMP 'aao-cmdline-tools.zip'
    $url = "https://dl.google.com/android/repository/commandlinetools-win-${AndroidCmdlineTools}_latest.zip"
    $fallback = "https://mirrors.cloud.tencent.com/AndroidSDK/commandlinetools-win-${AndroidCmdlineTools}_latest.zip"
    Write-Info '下载 Android cmdline-tools'
    try {
        Invoke-WebRequest -Uri $url -OutFile $zip -UseBasicParsing
    }
    catch {
        Write-Warn 'dl.google.com 不可达，改用腾讯云镜像'
        try {
            Invoke-WebRequest -Uri $fallback -OutFile $zip -UseBasicParsing
        }
        catch {
            Write-Warn "cmdline-tools 下载失败：$($_.Exception.Message)"
            return
        }
    }

    $tmp = Join-Path $env:TEMP 'aao-cmdline-tools'
    if (Test-Path $tmp) { Remove-Item $tmp -Recurse -Force }
    Expand-Archive -Path $zip -DestinationPath $tmp -Force
    $target = Join-Path $Sdk 'cmdline-tools'
    New-Item -ItemType Directory -Path $target -Force | Out-Null
    Move-Item -Path (Join-Path $tmp 'cmdline-tools') -Destination (Join-Path $target 'latest') -Force
    Remove-Item $zip -Force -ErrorAction SilentlyContinue
    Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
}

function Install-Android([string]$Sdk) {
    $sdkManager = Find-SdkManager $Sdk
    if (-not $sdkManager) {
        Install-CmdlineTools $Sdk
        $sdkManager = Find-SdkManager $Sdk
    }
    if (-not $sdkManager) {
        Write-Warn 'cmdline-tools 安装失败，请手动安装 Android SDK Command-line Tools'
        return
    }

    Write-Info '接受 Android SDK licenses'
    $answers = "y`n" * 30
    $answers | & $sdkManager --licenses | Out-Null

    Write-Info '安装 Android SDK 组件'
    & $sdkManager --install "platform-tools" "platforms;$AndroidPlatform" "build-tools;$AndroidBuildTools" "ndk;$AndroidNdk" "cmake;$AndroidCmake"

    [Environment]::SetEnvironmentVariable('ANDROID_HOME', $Sdk, 'User')
    [Environment]::SetEnvironmentVariable('ANDROID_SDK_ROOT', $Sdk, 'User')
    $env:ANDROID_HOME = $Sdk
    $env:ANDROID_SDK_ROOT = $Sdk
}

Write-Host 'AAO Player Windows 开发环境引导'
Write-Host '----------------------------------------'

$nodeOk = $true
$rustOk = $true
$androidOk = $true
$jdkOk = $true

if (-not $NoNode) { $nodeOk = Test-Node }
if (-not $NoRust) { $rustOk = Test-Rust }
if (-not $NoAndroid) {
    $jdkOk = Test-Jdk
    $androidOk = Test-Android
}

if ($Fix) {
    if (-not $NoNode -and -not $nodeOk) { Install-Node; $nodeOk = Test-Node }
    if (-not $NoRust -and -not $rustOk) { Install-Rust; $rustOk = Test-Rust }
    if (-not $NoAndroid -and -not $jdkOk) { Install-Jdk; $jdkOk = Test-Jdk }
    if (-not $NoAndroid -and -not $androidOk) {
        $sdk = Find-AndroidSdk
        if ($sdk) { Install-Android $sdk; $androidOk = Test-Android }
    }
}

if ($Deps) {
    $packageJson = Join-Path $RepoRoot 'package.json'
    if (Test-Path $packageJson) {
        Push-Location $RepoRoot
        try {
            if (Test-Path (Join-Path $RepoRoot 'package-lock.json')) {
                Write-Info 'npm ci'
                & npm ci
            }
            else {
                Write-Info 'npm install'
                & npm install
            }
        }
        finally {
            Pop-Location
        }
    }
    else {
        Write-Info 'package.json 尚未创建，跳过 JS 依赖安装'
    }
}

Write-Host '----------------------------------------'
$failed = (-not $nodeOk) -or (-not $rustOk) -or (-not $androidOk) -or (-not $jdkOk)
if ($failed) {
    Write-Host '环境不完整。修复：.\scripts\bootstrap.ps1 -Fix' -ForegroundColor Yellow
    Write-Host '提示：日常构建在 CNB 云端完成时，Windows 只需 adb 做真机验收，可不装 JDK/NDK。'
    exit 1
}

Write-Host '环境就绪。' -ForegroundColor Green
exit 0
