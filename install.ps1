$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$Repo = if ($env:PITAYA_CLI_REPO) { $env:PITAYA_CLI_REPO } else { "pitaya-md/cli" }
$InstallDir = if ($env:PITAYA_INSTALL_DIR) { $env:PITAYA_INSTALL_DIR } else { Join-Path $HOME ".local\bin" }
$Version = $env:PITAYA_VERSION

function Fail([string]$Message) {
	Write-Error $Message
	exit 1
}

$arch = switch ($env:PROCESSOR_ARCHITECTURE) {
	"AMD64" { "amd64" }
	"ARM64" { "arm64" }
	default { Fail "unsupported architecture: $($env:PROCESSOR_ARCHITECTURE)" }
}

if (-not $Version) {
	if ($env:PITAYA_DOWNLOAD_BASE) {
		Fail "set PITAYA_VERSION when PITAYA_DOWNLOAD_BASE is set"
	}
	$releases = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases?per_page=100"
	$newest = @($releases | Where-Object { -not $_.prerelease }) + @($releases) | Select-Object -First 1
	if (-not $newest) {
		Fail "could not resolve the latest release of $Repo"
	}
	$Version = $newest.tag_name
}

$VersionNumber = $Version.TrimStart("v")
$Tag = "v$VersionNumber"
$Archive = "pitaya_${VersionNumber}_windows_${arch}.zip"
$Base = if ($env:PITAYA_DOWNLOAD_BASE) { $env:PITAYA_DOWNLOAD_BASE.TrimEnd("/") } else { "https://github.com/$Repo/releases/download/$Tag" }

$Temp = Join-Path ([System.IO.Path]::GetTempPath()) ("pitaya-" + [guid]::NewGuid().ToString())
New-Item -ItemType Directory -Path $Temp | Out-Null
try {
	Write-Host "Installing pitaya $Tag for windows/$arch"
	$ArchivePath = Join-Path $Temp $Archive
	$ChecksumPath = Join-Path $Temp "checksums.txt"
	Invoke-WebRequest -UseBasicParsing -Uri "$Base/$Archive" -OutFile $ArchivePath
	Invoke-WebRequest -UseBasicParsing -Uri "$Base/checksums.txt" -OutFile $ChecksumPath

	$expected = $null
	Get-Content $ChecksumPath | ForEach-Object {
		$parts = $_ -split "\s+"
		if ($parts.Count -ge 2 -and $parts[1] -eq $Archive) {
			$expected = $parts[0].ToLowerInvariant()
		}
	}
	if (-not $expected) {
		Fail "checksums.txt has no entry for $Archive"
	}
	$actual = (Get-FileHash -Algorithm SHA256 -Path $ArchivePath).Hash.ToLowerInvariant()
	if ($expected -ne $actual) {
		Fail "checksum mismatch for $Archive"
	}

	$unpacked = Join-Path $Temp "unpacked"
	Expand-Archive -Path $ArchivePath -DestinationPath $unpacked -Force
	$binary = Join-Path $unpacked "pitaya.exe"
	if (-not (Test-Path $binary)) {
		Fail "archive does not contain pitaya.exe"
	}
	New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
	Copy-Item -Path $binary -Destination (Join-Path $InstallDir "pitaya.exe") -Force
	Write-Host "Installed $(Join-Path $InstallDir 'pitaya.exe')"
	if (-not (($env:PATH -split ";") -contains $InstallDir)) {
		Write-Host "Add $InstallDir to PATH, then run: pitaya version"
	}
}
finally {
	Remove-Item -Recurse -Force $Temp -ErrorAction SilentlyContinue
}
