# Builds the Tesseract program AlmostTakeoff ships beside itself on Windows, from tagged release sources checked by
# SHA-256: zlib and Leptonica built as static libraries, Tesseract's own program linked against them and the static
# C runtime (MSVC, /MT), with no training tools, no curl, no libarchive, no TIFF and no other image libraries. What it
# leaves in dist\tesseract: tesseract.exe, tessdata\eng.traineddata (tessdata_fast) with tessdata\configs, and the
# licence texts in licences\. Every source is Apache-2.0, BSD or zlib licensed.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools\tesseract-win\build.ps1
#
# Needs the Visual Studio C++ build tools (found with vswhere). CMake and Ninja are taken from the PATH (or the Visual
# Studio install) when there, else fetched from their own GitHub releases, checked by SHA-256 like the sources.
# Downloads and the build stay in target\tw (ALMOSTTAKEOFF_TESS_WORK names another folder); a second run reuses them.

$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

# ---- the pinned sources (see README.md) -----------------------------------------------------------------------------
$TesseractTag = '5.5.4'
$TesseractCommit = '7e548e6eff172f38f97664afe7f7ce40db36c8d6'
# SHA-256 of the tree: of the lines "<path>\t<sha256 of the file>\n" for every file, sorted by path (ordinal)
$TesseractTree = '6107e8fa272e13962927fbbe0cba3e36f57016d8a97a5c7df71000395d7abcee'
$Pins = @{
  'leptonica-1.87.0.tar.gz' = @('https://github.com/DanBloomberg/leptonica/releases/download/1.87.0/leptonica-1.87.0.tar.gz', 'c73363397f96eb1295602bf44d708a994ad42046c791bf03ea0505d829bdb6a7')
  'zlib-1.3.2.tar.gz' = @('https://github.com/madler/zlib/releases/download/v1.3.2/zlib-1.3.2.tar.gz', 'bb329a0a2cd0274d05519d61c667c062e06990d72e125ee2dfa8de64f0119d16')
  'eng.traineddata' = @('https://raw.githubusercontent.com/tesseract-ocr/tessdata_fast/4.1.0/eng.traineddata', '7d4322bd2a7749724879683fc3912cb542f19906c83bcc1a52132556427170b2')
  'tessdata_fast-LICENSE' = @('https://raw.githubusercontent.com/tesseract-ocr/tessdata_fast/4.1.0/LICENSE', 'cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30')
  'cmake-4.1.1-windows-x86_64.zip' = @('https://github.com/Kitware/CMake/releases/download/v4.1.1/cmake-4.1.1-windows-x86_64.zip', '6f531bd4ba31a7aa0c3511082b544d306df50e7aecfbeef8bdbc1dd770736993')
  'ninja-win-1.13.1.zip' = @('https://github.com/ninja-build/ninja/releases/download/v1.13.1/ninja-win.zip', '26a40fa8595694dec2fad4911e62d29e10525d2133c9a4230b66397774ae25bf')
}
$TesseractZip = "https://github.com/tesseract-ocr/tesseract/archive/refs/tags/$TesseractTag.zip"

# ---- folders ----------------------------------------------------------------------------------------------------------
$Root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$Work = if ($env:ALMOSTTAKEOFF_TESS_WORK) { $env:ALMOSTTAKEOFF_TESS_WORK } else { Join-Path $Root 'target\tw' }
$Dl = Join-Path $Work 'dl'
$Src = Join-Path $Work 'src'
$Bld = Join-Path $Work 'b'
$Prefix = Join-Path $Work 'p'
$Dist = Join-Path $Root 'dist\tesseract'
foreach ($d in @($Work, $Dl, $Src, $Bld)) { New-Item -ItemType Directory -Force -Path $d | Out-Null }

function Say($m) { Write-Host "== $m" }
function Fail($m) { Write-Host "FAILED: $m"; exit 1 }
function Run($exe, [string[]]$argv) {
  Write-Host "> $exe $($argv -join ' ')"
  & $exe @argv
  if ($LASTEXITCODE -ne 0) { Fail "$exe exited with $LASTEXITCODE" }
}
function Sha256($path) { (Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash.ToLowerInvariant() }

# A pinned file in dl\, downloaded when missing or not matching, then checked.
function Fetch($name) {
  $url = $Pins[$name][0]; $want = $Pins[$name][1]
  $f = Join-Path $Dl $name
  if ((Test-Path $f) -and ((Sha256 $f) -eq $want)) { return $f }
  Say "downloading $url"
  Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $f
  $got = Sha256 $f
  if ($got -ne $want) { Remove-Item -Force $f; Fail "${name}: SHA-256 $got, expected $want" }
  return $f
}

# The digest of a source tree: SHA-256 of "<path>\t<sha256>\n" for each file, sorted by path (ordinal, '/' separated).
function TreeDigest($dir) {
  $base = (Resolve-Path $dir).Path.TrimEnd('\') + '\'
  $lines = New-Object System.Collections.Generic.List[string]
  foreach ($f in Get-ChildItem -LiteralPath $dir -Recurse -File -Force) {
    $rel = $f.FullName.Substring($base.Length).Replace('\', '/')
    $lines.Add("$rel`t$(Sha256 $f.FullName)`n")
  }
  $arr = $lines.ToArray()
  [Array]::Sort($arr, [StringComparer]::Ordinal)
  $bytes = [Text.Encoding]::UTF8.GetBytes([string]::Join('', $arr))
  $sha = [Security.Cryptography.SHA256]::Create()
  ([BitConverter]::ToString($sha.ComputeHash($bytes)) -replace '-', '').ToLowerInvariant()
}

function Untar($archive, $into) {
  Run "$env:SystemRoot\System32\tar.exe" @('-xf', $archive, '-C', $into)
}

# ---- the C++ build tools ----------------------------------------------------------------------------------------------
Say "what this machine has"
foreach ($t in @('git', 'cmake', 'ninja', 'cl')) {
  $c = Get-Command $t -ErrorAction SilentlyContinue
  if ($c) { Write-Host "  $t on the PATH: $($c.Source)" } else { Write-Host "  $t not on the PATH" }
}
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
if (-not (Test-Path $vswhere)) { Fail "no vswhere.exe: the Visual Studio C++ build tools are needed" }
$vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (-not $vs) { Fail "no Visual Studio install with the C++ x64 tools" }
Write-Host "  Visual Studio: $vs"
$vcvars = Join-Path $vs 'VC\Auxiliary\Build\vcvars64.bat'
if (-not (Test-Path $vcvars)) { Fail "no vcvars64.bat in $vs" }
# the build tools' environment, taken into this PowerShell
$envDump = & cmd.exe /c "call `"$vcvars`" >nul 2>&1 && set"
if ($LASTEXITCODE -ne 0) { Fail "vcvars64.bat failed" }
foreach ($line in $envDump) {
  $i = $line.IndexOf('=')
  if ($i -gt 0) { [Environment]::SetEnvironmentVariable($line.Substring(0, $i), $line.Substring($i + 1), 'Process') }
}
if (-not (Get-Command cl -ErrorAction SilentlyContinue)) { Fail "cl.exe not found after vcvars64.bat" }
Write-Host "  cl: $((Get-Command cl).Source)"

$cmake = (Get-Command cmake -ErrorAction SilentlyContinue)
$cmakeOk = $false
if ($cmake) {
  $line = & $cmake.Source --version | Select-Object -First 1
  Write-Host "  $line at $($cmake.Source)"
  if ($line -match '(\d+\.\d+)') { $cmakeOk = ([version]$Matches[1]) -ge [version]'3.22' }
}
if ($cmakeOk) { $CMake = $cmake.Source } else {
  $z = Fetch 'cmake-4.1.1-windows-x86_64.zip'
  $cdir = Join-Path $Work 'cmake-4.1.1-windows-x86_64'
  if (-not (Test-Path "$cdir\bin\cmake.exe")) { Expand-Archive -Force -LiteralPath $z -DestinationPath $Work }
  $CMake = "$cdir\bin\cmake.exe"
  Write-Host "  cmake fetched: $CMake"
}
$ninja = Get-Command ninja -ErrorAction SilentlyContinue
if ($ninja) { $Ninja = $ninja.Source } else {
  $z = Fetch 'ninja-win-1.13.1.zip'
  $ndir = Join-Path $Work 'ninja'
  if (-not (Test-Path "$ndir\ninja.exe")) { Expand-Archive -Force -LiteralPath $z -DestinationPath $ndir }
  $Ninja = "$ndir\ninja.exe"
  Write-Host "  ninja fetched: $Ninja"
}

$common = @('-G', 'Ninja', "-DCMAKE_MAKE_PROGRAM=$Ninja", '-DCMAKE_BUILD_TYPE=Release', "-DCMAKE_INSTALL_PREFIX=$Prefix",
  "-DCMAKE_PREFIX_PATH=$Prefix", '-DBUILD_SHARED_LIBS=OFF', '-DCMAKE_POLICY_DEFAULT_CMP0091=NEW',
  '-DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded', '-DCMAKE_POLICY_VERSION_MINIMUM=3.5', '-DCMAKE_C_COMPILER=cl', '-DCMAKE_CXX_COMPILER=cl')

# ---- the sources ------------------------------------------------------------------------------------------------------
Say "sources"
$zlibDir = Join-Path $Src 'zlib-1.3.2'
if (-not (Test-Path "$zlibDir\CMakeLists.txt")) { Untar (Fetch 'zlib-1.3.2.tar.gz') $Src }
$leptDir = Join-Path $Src 'leptonica-1.87.0'
if (-not (Test-Path "$leptDir\CMakeLists.txt")) { Untar (Fetch 'leptonica-1.87.0.tar.gz') $Src }
$tessDir = Join-Path $Src "tesseract-$TesseractTag"
$tessOk = Join-Path $Src "tesseract-$TesseractTag.checked"
if (-not (Test-Path $tessOk)) {
  $z = Join-Path $Dl "tesseract-$TesseractTag.zip"
  if (-not (Test-Path $z)) { Say "downloading $TesseractZip"; Invoke-WebRequest -UseBasicParsing -Uri $TesseractZip -OutFile $z }
  Write-Host "  tesseract-$TesseractTag.zip SHA-256 $(Sha256 $z) (the tree is what is checked)"
  if (Test-Path $tessDir) { Remove-Item -Recurse -Force $tessDir }
  Expand-Archive -Force -LiteralPath $z -DestinationPath $Src
  $got = TreeDigest $tessDir
  if ($got -ne $TesseractTree) { Remove-Item -Force $z; Fail "tesseract-${TesseractTag}: tree digest $got, expected $TesseractTree" }
  Set-Content -LiteralPath $tessOk -Value $got
}
Write-Host "  sources checked"

# ---- zlib, Leptonica, Tesseract ---------------------------------------------------------------------------------------
Say "zlib 1.3.2 (static)"
$b = Join-Path $Bld 'zlib'
Run $CMake (@('-S', $zlibDir, '-B', $b) + $common + @('-DZLIB_BUILD_SHARED=OFF', '-DZLIB_BUILD_TESTING=OFF'))
Run $CMake @('--build', $b, '--parallel')
Run $CMake @('--install', $b)
$zlib = Get-ChildItem -LiteralPath "$Prefix\lib" -Filter '*.lib' | Where-Object { $_.Name -match '^z' } | Select-Object -First 1
if (-not $zlib) { Fail "no static zlib in $Prefix\lib" }
Write-Host "  zlib: $($zlib.FullName)"

Say "Leptonica 1.87.0 (static, zlib only)"
$b = Join-Path $Bld 'leptonica'
Run $CMake (@('-S', $leptDir, '-B', $b) + $common + @('-DSW_BUILD=OFF', '-DBUILD_PROG=OFF', '-DENABLE_ZLIB=ON',
  '-DENABLE_PNG=OFF', '-DENABLE_GIF=OFF', '-DENABLE_JPEG=OFF', '-DENABLE_TIFF=OFF', '-DENABLE_WEBP=OFF',
  '-DENABLE_OPENJPEG=OFF', "-DZLIB_LIBRARY=$($zlib.FullName)", "-DZLIB_INCLUDE_DIR=$Prefix\include"))
Run $CMake @('--build', $b, '--parallel')
Run $CMake @('--install', $b)
$leptCfg = Get-ChildItem -LiteralPath $Prefix -Recurse -Filter 'LeptonicaConfig.cmake' | Select-Object -First 1
if (-not $leptCfg) { Fail "no LeptonicaConfig.cmake under $Prefix" }

Say "Tesseract $TesseractTag (static, no training tools, curl, libarchive or TIFF)"
$b = Join-Path $Bld 'tesseract'
Run $CMake (@('-S', $tessDir, '-B', $b) + $common + @("-DLeptonica_DIR=$($leptCfg.DirectoryName)", '-DWIN32_MT_BUILD=ON',
  '-DBUILD_TRAINING_TOOLS=OFF', '-DBUILD_TESTS=OFF', '-DDISABLE_CURL=ON', '-DDISABLE_ARCHIVE=ON', '-DDISABLE_TIFF=ON',
  '-DGRAPHICS_DISABLED=ON', '-DOPENMP_BUILD=OFF', '-DENABLE_CCACHE=OFF', '-DENABLE_NATIVE=OFF', '-DSW_BUILD=OFF',
  '-DCMAKE_DISABLE_FIND_PACKAGE_PkgConfig=ON'))
Run $CMake @('--build', $b, '--parallel', '--target', 'tesseract')
$exe = Get-ChildItem -LiteralPath $b -Recurse -Filter 'tesseract.exe' | Select-Object -First 1
if (-not $exe) { Fail "no tesseract.exe built" }

# ---- dist\tesseract ---------------------------------------------------------------------------------------------------
Say "dist\tesseract"
if (Test-Path $Dist) { Remove-Item -Recurse -Force $Dist }
New-Item -ItemType Directory -Force -Path "$Dist\tessdata\configs", "$Dist\licences" | Out-Null
Copy-Item -LiteralPath $exe.FullName -Destination "$Dist\tesseract.exe"
Copy-Item -LiteralPath (Fetch 'eng.traineddata') -Destination "$Dist\tessdata\eng.traineddata"
Get-ChildItem -LiteralPath "$tessDir\tessdata\configs" -File | Where-Object { $_.Name -ne 'Makefile.am' } | Copy-Item -Destination "$Dist\tessdata\configs"
Copy-Item -LiteralPath "$tessDir\LICENSE" -Destination "$Dist\licences\tesseract-LICENSE.txt"
Copy-Item -LiteralPath (Fetch 'tessdata_fast-LICENSE') -Destination "$Dist\licences\tessdata_fast-LICENSE.txt"
Copy-Item -LiteralPath "$leptDir\leptonica-license.txt" -Destination "$Dist\licences\leptonica-license.txt"
Copy-Item -LiteralPath "$zlibDir\LICENSE" -Destination "$Dist\licences\zlib-LICENSE.txt"
@(
  "Tesseract $TesseractTag (commit $TesseractCommit), Apache-2.0: https://github.com/tesseract-ocr/tesseract",
  "Leptonica 1.87.0, BSD 2-clause: https://github.com/DanBloomberg/leptonica",
  "zlib 1.3.2, zlib licence: https://github.com/madler/zlib",
  "eng.traineddata from tessdata_fast 4.1.0, Apache-2.0: https://github.com/tesseract-ocr/tessdata_fast",
  "Built with MSVC (static C runtime); no other libraries are linked in."
) | Set-Content -LiteralPath "$Dist\licences\SOURCES.txt"

# ---- checks: only Windows' own DLLs, and it reads ---------------------------------------------------------------------
Say "checks"
$deps = & dumpbin /nologo /dependents "$Dist\tesseract.exe" | ForEach-Object { $_.Trim() } | Where-Object { $_ -match '\.dll$' }
foreach ($d in $deps) {
  $sys = ($d -like 'api-ms-win-*') -or (Test-Path (Join-Path "$env:SystemRoot\System32" $d))
  Write-Host "  needs $d$(if ($sys) { ' (Windows)' } else { ' (NOT Windows: not allowed)' })"
  if (-not $sys) { Fail "tesseract.exe needs $d, which Windows does not have" }
}
Run "$Dist\tesseract.exe" @('--version')
Run "$Dist\tesseract.exe" @('--list-langs', '--tessdata-dir', "$Dist\tessdata")
$size = (Get-ChildItem -LiteralPath $Dist -Recurse -File | Measure-Object -Sum Length).Sum
Write-Host ("== done: {0} ({1:N1} MB, {2} files)" -f $Dist, ($size / 1MB), (Get-ChildItem -LiteralPath $Dist -Recurse -File).Count)
Get-ChildItem -LiteralPath $Dist -Recurse -File | ForEach-Object { Write-Host ("  {0,10:N0}  {1}" -f $_.Length, $_.FullName.Substring($Dist.Length + 1)) }
exit 0
