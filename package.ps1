<#
.SYNOPSIS
    打包 Markdown 编辑器（Rust + CPUI）。

.DESCRIPTION
    做四件事：
      1. 用优化过的 profile 构建：release = 跑得快，small = 体积最小（CPU 渲染会慢一点）
      2. 校验产物是 GUI 子系统 —— 双击 exe 不会弹黑底命令窗口
      3. 复制到 dist\，顺带 README
      4. 冒烟启动一次，确认窗口真能起来、且没有控制台窗口

.EXAMPLE
    .\package.ps1
    .\package.ps1 -Profile small -Zip
    .\package.ps1 -NoSmoke        # 不启动，只出包（做 CI 时用）
#>
[CmdletBinding()]
param(
    # release：opt-level=3 + fat LTO，速度优先
    # small  ：opt-level=s + fat LTO，体积优先
    # tiny   ：opt-level=z（连依赖一起按体积优化），最小，但 CPU 渲染明显变慢
    [ValidateSet('release', 'small', 'tiny')]
    [string]$Profile = 'release',

    # 产物目录
    [string]$OutDir = 'dist',

    # 额外打一个 zip
    [switch]$Zip,

    # 跳过冒烟启动
    [switch]$NoSmoke
)

$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
Set-Location $root

function Get-PeSubsystem([string]$Path) {
    $fs = [IO.File]::OpenRead($Path)
    try {
        $br = New-Object IO.BinaryReader($fs)
        $fs.Position = 0x3C
        $peOffset = $br.ReadInt32()
        $fs.Position = $peOffset + 24
        $magic = $br.ReadUInt16()
        # PE32 与 PE32+ 的 Subsystem 都在 Optional Header + 0x44：
        # PE32+ 少了 BaseOfData(4 字节)，但 ImageBase 从 4 变 8，正好抵消这个偏移差。
        $fs.Position = $peOffset + 24 + 0x44
        $subsystem = $br.ReadUInt16()
        [pscustomobject]@{
            Magic     = ('0x{0:x}' -f $magic)
            Subsystem = $subsystem
            Name      = switch ($subsystem) {
                2 { 'WINDOWS_GUI' }
                3 { 'WINDOWS_CUI' }
                default { "other($subsystem)" }
            }
        }
    } finally { $fs.Close() }
}

# 某个进程的可见控制台窗口有几个（GUI 程序应该恒为 0）。
function Get-ConsoleWindowCount([uint32]$ProcessId) {
    if (-not ('PeProbe' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class PeProbe {
    delegate bool EnumProc(IntPtr hWnd, IntPtr lParam);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc callback, IntPtr param);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr hWnd, StringBuilder buffer, int max);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hWnd);
    public static int CountConsoleWindows(uint target) {
        var found = new List<string>();
        EnumWindows((hWnd, param) => {
            uint pid;
            GetWindowThreadProcessId(hWnd, out pid);
            if (pid == target && IsWindowVisible(hWnd)) {
                var buffer = new StringBuilder(256);
                GetClassNameW(hWnd, buffer, 256);
                var cls = buffer.ToString();
                // Windows Terminal 是 CASCADIA_HOSTING_WINDOW_CLASS，老控制台是 ConsoleWindowClass。
                if (cls == "ConsoleWindowClass" || cls == "CASCADIA_HOSTING_WINDOW_CLASS") found.Add(cls);
            }
            return true;
        }, IntPtr.Zero);
        return found.Count;
    }
}
'@
    }
    return [PeProbe]::CountConsoleWindows($ProcessId)
}

$exeName = 'markdown-editor.exe'
$targetDir = if ($Profile -eq 'release') { 'target\release' } else { "target\$Profile" }
$built = Join-Path $root (Join-Path $targetDir $exeName)

# 上一次产物的体积，用来算减小了多少。
$previous = $null
$previousPath = Join-Path $root (Join-Path $OutDir $exeName)
if (Test-Path -LiteralPath $previousPath) {
    $previous = (Get-Item -LiteralPath $previousPath).Length
}

Write-Host "==> 构建 profile=$Profile" -ForegroundColor Cyan
$cargoArgs = if ($Profile -eq 'release') { @('build', '--release') } else { @('build', '--profile', $Profile) }
$sw = [Diagnostics.Stopwatch]::StartNew()
& cargo @cargoArgs
if ($LASTEXITCODE -ne 0) { throw "构建失败（cargo exit $LASTEXITCODE）" }
$sw.Stop()

if (-not (Test-Path -LiteralPath $built)) { throw "没找到产物：$built" }
$size = (Get-Item -LiteralPath $built).Length

Write-Host "==> 校验子系统" -ForegroundColor Cyan
$pe = Get-PeSubsystem $built
if ($pe.Subsystem -ne 2) {
    throw "产物子系统是 $($pe.Name)，双击会弹命令窗口；检查 src\main.rs 顶部的 windows_subsystem 属性"
}

Write-Host "==> 复制到 $OutDir" -ForegroundColor Cyan
New-Item -ItemType Directory -Force -Path (Join-Path $root $OutDir) | Out-Null
Copy-Item -LiteralPath $built -Destination $previousPath -Force
$copied = Join-Path $root $OutDir 'README.md'
Copy-Item -LiteralPath (Join-Path $root 'README.md') -Destination $copied -Force

$smoke = '跳过'
if (-not $NoSmoke) {
    Write-Host "==> 冒烟启动" -ForegroundColor Cyan
    # 用一个临时 md 当参数，验证「带路径启动」这条最常用的路径。
    $sample = Join-Path $env:TEMP 'package-smoke.md'
    Set-Content -LiteralPath $sample -Value "# 冒烟测试`n`n- 打包脚本启动检查`n" -Encoding utf8
    $proc = Start-Process -FilePath $previousPath -ArgumentList ('"' + $sample + '"') -PassThru
    $deadline = (Get-Date).AddSeconds(12)
    $title = ''
    while ((Get-Date) -lt $deadline) {
        Start-Sleep -Milliseconds 400
        if ($proc.HasExited) { throw "启动后立刻退出，exit code $($proc.ExitCode)" }
        $proc.Refresh()
        if ($proc.MainWindowHandle -ne 0 -and $proc.MainWindowTitle) { $title = $proc.MainWindowTitle; break }
    }
    if (-not $title) {
        Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
        throw '12 秒内没出现窗口'
    }
    $consoles = Get-ConsoleWindowCount ([uint32]$proc.Id)
    Start-Sleep -Milliseconds 300
    Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
    if ($consoles -ne 0) { throw "冒烟发现 $consoles 个控制台窗口，双击时也会弹" }
    $smoke = "窗口「$title」起来了，控制台窗口 0 个"
}

$mb = { param($bytes) '{0:N2} MB' -f ($bytes / 1MB) }
$delta = ''
if ($previous) {
    $percent = [math]::Round(($previous - $size) / $previous * 100, 1)
    $sign = if ($percent -ge 0) { '缩小' } else { '增大' }
    $delta = "（旧产物 $(& $mb $previous)，$sign $([math]::Abs($percent))%）"
}

Write-Host ''
Write-Host '==> 完成' -ForegroundColor Green
[pscustomobject]@{
    'profile'  = $Profile
    '产物'     = (Join-Path $OutDir $exeName)
    '体积'     = "$(& $mb $size)$delta"
    '子系统'   = "$($pe.Name) ($($pe.Subsystem)) — 双击不弹命令窗口"
    '冒烟'     = $smoke
    '耗时'     = '{0:N0}s' -f $sw.Elapsed.TotalSeconds
} | Format-List

if ($Zip) {
    $zipPath = Join-Path $root "$OutDir\markdown-editor-$Profile.zip"
    if (Test-Path -LiteralPath $zipPath) { Remove-Item -LiteralPath $zipPath -Force }
    Compress-Archive -Path $previousPath, $copied -DestinationPath $zipPath -CompressionLevel Optimal
    Write-Host ("zip: {0}  {1}" -f $zipPath, (& $mb (Get-Item -LiteralPath $zipPath).Length)) -ForegroundColor Green
}
