#Requires -Version 7.4
# Run after cargo +stable build --release --locked on the target machine.
param([switch]$NativeVideo)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-StrictMode -Version Latest

function Write-DependencyNotices($Metadata, $Target, $Path) {
    # Cargo metadata can include optional crates that aren't built. Get the
    # enabled normal and build dependencies for this target from the same lock.
    $tree = cargo +stable tree --locked --target $Target --edges normal,build --prefix none --format '{p}'
    $active = @($tree | Select-Object -Skip 1 | ForEach-Object { $_ -replace ' \(\*\)$', '' } | Sort-Object -Unique)
    $packages = @($Metadata.packages | Where-Object { "$($_.name) v$($_.version)" -cin $active })
    if ($packages.Count -ne $active.Count -or 'sdl3-src' -notin $packages.name) {
        throw 'Could not identify all locked desktop dependencies.'
    }

    $notices = foreach ($package in $packages) {
        $base = Split-Path -Parent $package.manifest_path
        $licenses = @(Get-ChildItem -LiteralPath $base -File | Where-Object {
            $_.Name -match '^(LICENSE|LICENCE|COPYING|NOTICE)(-(MIT|APACHE|APACHE-2\.0|ZLIB))?(\.(md|txt))?$'
        } | Sort-Object Name)
        if ($package.name -eq 'sdl3-src') {
            $licenses += Get-Item -LiteralPath (Join-Path $base 'SDL/LICENSE.txt')
        }
        if (!$licenses.Count -or !$package.license) {
            throw "Missing license text for $($package.name) $($package.version)"
        }
        "## $($package.name) $($package.version)"
        $package.license
        "Source code available at https://crates.io/api/v1/crates/$($package.name)/$($package.version)/download"
        foreach ($license in $licenses) {
            ''
            [IO.File]::ReadAllText($license.FullName)
        }
        ''
    }
    $heading = "PoP1 Macintosh Native — third-party notices`n`nBuild and runtime dependencies for $Target`n"
    [IO.File]::WriteAllText($Path, $heading + ($notices -join "`n"))
    Write-Host "Included notices for $($packages.Count) locked packages and SDL."
}

function Test-CleanLaunch($Executable, $Directory, $Driver) {
    Write-Host "Testing the extracted game with the SDL $Driver video driver."
    $launch = [Diagnostics.ProcessStartInfo]::new($Executable)
    $launch.WorkingDirectory = $Directory
    $launch.UseShellExecute = $false
    $launch.CreateNoWindow = $true
    $launch.Environment['SDL_VIDEO_DRIVER'] = $Driver
    $launch.Environment['SDL_AUDIO_DRIVER'] = 'dummy'
    $launch.Environment['PATH'] = if ($IsWindows) { "$env:SystemRoot\System32;$env:SystemRoot" } else { '/usr/bin:/bin' }
    foreach ($arg in '--data-dir', 'Game data', '--smoke') {
        $launch.ArgumentList.Add($arg)
    }
    $process = [Diagnostics.Process]::Start($launch)
    try {
        if (!$process.WaitForExit(30000)) {
            $process.Kill($true)
            throw 'The packaged game did not finish its clean launch test.'
        }
        if ($process.ExitCode -ne 0) {
            throw "Packaged game exited with code $($process.ExitCode)."
        }
    } finally {
        $process.Dispose()
    }
}

$repo = Split-Path -Parent $PSScriptRoot
$work = $null
$copyFiles = $env:COPYFILE_DISABLE
Push-Location -LiteralPath $repo
try {
    $target = (rustc +stable -vV | Where-Object { $_ -match '^host: ' }) -replace '^host: ', ''
    $metadata = cargo +stable metadata --format-version 1 --locked --filter-platform $target | ConvertFrom-Json
    $version = ($metadata.packages | Where-Object name -eq 'pop1mac').version
    $binary = if ($IsWindows) { 'pop1mac.exe' } else { 'pop1mac' }
    $extension = if ($IsLinux) { 'tar.gz' } else { 'zip' }
    $archive = "PoP1Mac-$version-$target.$extension"
    $release = Join-Path $metadata.target_directory "release/$binary"
    $work = Join-Path $repo "target/package-$([guid]::NewGuid().ToString('N'))"
    $stage = Join-Path $work 'stage'
    $clean = Join-Path $work 'Instalação limpa'
    $package = Join-Path $work $archive
    $root = Join-Path $stage 'PoP1Mac'
    New-Item -ItemType Directory -Path $root, $clean -Force | Out-Null

    $files = @('README.md', 'THIRD-PARTY-NOTICES.txt')
    Copy-Item -LiteralPath 'README.md' -Destination $root
    Write-DependencyNotices $metadata $target (Join-Path $root $files[1])
    $executable = $binary
    if ($IsMacOS) {
        $bundle = 'PoP1 Macintosh Native.app'
        $app = Join-Path $root $bundle
        $executable = "$bundle/Contents/MacOS/$binary"
        New-Item -ItemType Directory -Path (Join-Path $app 'Contents/MacOS'), (Join-Path $app 'Contents/Resources') -Force | Out-Null
        $files += "$bundle/Contents/Info.plist", "$bundle/Contents/Resources/pop1.icns", "$bundle/Contents/_CodeSignature/CodeResources"
        # An icns holding the 512-pixel PNG as is (type ic09), without
        # resampling the pixel art.
        $png = [IO.File]::ReadAllBytes((Join-Path $repo 'icons/pop1.png'))
        $icns = [IO.MemoryStream]::new()
        $bigEndian = { param([int]$n) $b = [BitConverter]::GetBytes($n); [Array]::Reverse($b); $b }
        $icns.Write([Text.Encoding]::ASCII.GetBytes('icns'))
        $icns.Write((& $bigEndian (16 + $png.Length)))
        $icns.Write([Text.Encoding]::ASCII.GetBytes('ic09'))
        $icns.Write((& $bigEndian (8 + $png.Length)))
        $icns.Write($png)
        [IO.File]::WriteAllBytes((Join-Path $app 'Contents/Resources/pop1.icns'), $icns.ToArray())
        $plist = @"
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>pop1mac</string>
  <key>CFBundleIconFile</key><string>pop1</string>
  <key>CFBundleIdentifier</key><string>org.pop1mac.native</string>
  <key>CFBundleName</key><string>PoP1 Macintosh Native</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
"@
        [IO.File]::WriteAllText((Join-Path $app 'Contents/Info.plist'), $plist)
        plutil -lint (Join-Path $app 'Contents/Info.plist')
    }
    Copy-Item -LiteralPath $release -Destination (Join-Path $root $executable)
    if ($IsMacOS) {
        codesign --force --sign - --timestamp=none $app
    }
    $files += $executable
    $members = @($files | ForEach-Object { "PoP1Mac/$_" })
    # BSD tar (macOS and Windows) chooses ZIP from the extension. GNU tar
    # uses gzip for .tar.gz. Pass only known files, never a workspace glob.
    if ($IsMacOS) { $env:COPYFILE_DISABLE = '1' }
    tar -a -cf $package -C $stage @members
    $contents = @(tar -tf $package)
    if (Compare-Object -ReferenceObject $members -DifferenceObject $contents -CaseSensitive) {
        throw 'Unexpected files in the package.'
    }
    tar -xf $package -C $clean
    foreach ($member in $members) {
        $source = Get-FileHash -LiteralPath (Join-Path $stage $member)
        $unpacked = Get-FileHash -LiteralPath (Join-Path $clean $member)
        if ($source.Hash -ne $unpacked.Hash) { throw "Package verification failed for $member" }
    }
    $install = Join-Path $clean 'PoP1Mac'
    if ($IsMacOS) {
        codesign --verify --strict --verbose=2 (Join-Path $install $bundle)
    }
    $installed = Join-Path $install $executable
    Test-CleanLaunch $installed $install 'dummy'
    if ($NativeVideo) {
        $driver = if ($IsWindows) { 'windows' } elseif ($IsMacOS) { 'cocoa' } else { 'x11' }
        Test-CleanLaunch $installed $install $driver
    }
    New-Item -ItemType Directory -Path 'dist' -Force | Out-Null
    Copy-Item -LiteralPath $package -Destination "dist/$archive"
    Write-Host "Verified dist/$archive"
    if ($env:GITHUB_OUTPUT) {
        "archive=dist/$archive" >> $env:GITHUB_OUTPUT
    }
} finally {
    Pop-Location
    if ($IsMacOS) { $env:COPYFILE_DISABLE = $copyFiles }
    if ($work -and (Test-Path -LiteralPath $work)) {
        $resolved = (Resolve-Path -LiteralPath $work).Path
        $parent = Split-Path -Parent $resolved
        if ($parent -ceq (Join-Path $repo 'target') -and
            (Split-Path -Leaf $resolved) -cmatch '^package-[0-9a-f]{32}$' -and
            !(Get-Item -LiteralPath $parent).LinkType -and !(Get-Item -LiteralPath $resolved).LinkType) {
            Remove-Item -LiteralPath $resolved -Recurse -Force
        }
    }
}
