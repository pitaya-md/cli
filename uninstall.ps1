$ErrorActionPreference = "Stop"

$InstallDir = if ($env:PITAYA_INSTALL_DIR) { $env:PITAYA_INSTALL_DIR } else { Join-Path $HOME ".local\bin" }

function Fail([string]$Message) {
	Write-Error $Message
	exit 1
}

$removed = $false
foreach ($name in @("pitaya.exe", "pitaya")) {
	$path = Join-Path $InstallDir $name
	if (Test-Path $path) {
		Remove-Item -Force $path
		Write-Host "Removed $path"
		$removed = $true
	}
}

if (-not $removed) {
	Fail "pitaya is not installed in $InstallDir"
}
