[CmdletBinding()]
param(
    [ValidateSet('build', 'serve', 'status', 'restart', 'down')]
    [string]$Action = 'serve',

    [string]$HomePath,

    [ValidateRange(1, 65535)]
    [int]$Port = 4180,

    [switch]$NoProcessSandbox,

    [switch]$PromptForServerCredentials
)

if ($env:OS -ne 'Windows_NT') { throw 'Use the Windows launcher on Windows.' }
$ErrorActionPreference = 'Stop'
if ($PromptForServerCredentials -and $Action -ne 'serve') {
    throw '-PromptForServerCredentials is only available with -Action serve.'
}
$node = Get-Command node.exe -CommandType Application | Select-Object -First 1
if ($Action -eq 'build') {
    $npm = Get-Command npm.cmd -CommandType Application | Select-Object -First 1
    & $npm.Source --prefix (Join-Path $PSScriptRoot 'app') run build:cli
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    & $npm.Source --prefix (Join-Path $PSScriptRoot 'app') run build
    exit $LASTEXITCODE
}

$arguments = @((Join-Path $PSScriptRoot 'app/cli/index.cjs'), $Action.ToLowerInvariant())
if ($Action -eq 'serve') { $arguments += @('--port', "$Port") }
if ($HomePath) { $arguments += @('--home', $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($HomePath)) }

$priorEnvironment = @{}
function Set-LaunchEnvironment([string]$Name, [string]$Value) {
    $priorEnvironment[$Name] = [Environment]::GetEnvironmentVariable($Name, 'Process')
    [Environment]::SetEnvironmentVariable($Name, $Value, 'Process')
}

function Read-ServerSecret([string]$Label) {
    $secureValue = Read-Host -Prompt $Label -AsSecureString
    try {
        return [System.Net.NetworkCredential]::new('', $secureValue).Password
    } finally {
        $secureValue.Dispose()
    }
}

try {
    if ($NoProcessSandbox) { Set-LaunchEnvironment 'OCTOPUS_WINDOWS_UNSANDBOXED' '1' }
    if ($PromptForServerCredentials) {
        Set-LaunchEnvironment 'OCTOPUS_CLIENT_ADMIN_USERNAME' (Read-Host 'Administrator username')
        Set-LaunchEnvironment 'OCTOPUS_CLIENT_ADMIN_SECRET' (Read-ServerSecret 'Administrator password (at least 8 characters)')
        Set-LaunchEnvironment 'OCTOPUS_TURNSTILE_SITE_KEY' (Read-Host 'Cloudflare Turnstile site key')
        Set-LaunchEnvironment 'OCTOPUS_TURNSTILE_SECRET_KEY' (Read-ServerSecret 'Cloudflare Turnstile secret key')
    }
    & $node.Source @arguments
    $result = $LASTEXITCODE
} finally {
    foreach ($entry in $priorEnvironment.GetEnumerator()) {
        [Environment]::SetEnvironmentVariable($entry.Key, $entry.Value, 'Process')
    }
}
exit $result
