[CmdletBinding()]
param(
    [ValidateSet('build', 'setup', 'serve', 'status', 'restart', 'down')]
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
if ($Action -eq 'build') {
    $npm = Get-Command npm.cmd -CommandType Application | Select-Object -First 1
    & $npm.Source --prefix (Join-Path $PSScriptRoot 'app') run build:cli
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    & $npm.Source --prefix (Join-Path $PSScriptRoot 'app') run build
    exit $LASTEXITCODE
}

$arguments = @((Join-Path $PSScriptRoot 'app/cli/index.cjs'), $Action.ToLowerInvariant())
if ($Action -eq 'serve') { $arguments += @('--port', "$Port") }
if ($HomePath) {
    $HomePath = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($HomePath)
    $arguments += @('--home', $HomePath)
}
$credentialHome = $HomePath
if (-not $credentialHome) { $credentialHome = $env:OCTOPUS_HOME }
if (-not $credentialHome) { $credentialHome = Join-Path $env:USERPROFILE '.octopus' }
$credentialFile = Join-Path $credentialHome '.env.agent-server.dpapi.xml'

$credentialFields = [ordered]@{
    OCTOPUS_CLIENT_ADMIN_USERNAME = 'Administrator username'
    OCTOPUS_CLIENT_ADMIN_SECRET = 'Administrator password (at least 8 characters)'
    OCTOPUS_TURNSTILE_SITE_KEY = 'Cloudflare Turnstile site key'
    OCTOPUS_TURNSTILE_SECRET_KEY = 'Cloudflare Turnstile secret key'
}
$secretFields = @('OCTOPUS_CLIENT_ADMIN_SECRET', 'OCTOPUS_TURNSTILE_SECRET_KEY')

$priorEnvironment = @{}
function Set-LaunchEnvironment([string]$Name, [string]$Value) {
    $priorEnvironment[$Name] = [Environment]::GetEnvironmentVariable($Name, 'Process')
    [Environment]::SetEnvironmentVariable($Name, $Value, 'Process')
}

function Read-ServerCredentials {
    $values = @{}
    foreach ($field in $credentialFields.GetEnumerator()) {
        if ($field.Key -in $secretFields) {
            $values[$field.Key] = Read-Host -Prompt $field.Value -AsSecureString
        } else {
            $values[$field.Key] = (Read-Host -Prompt $field.Value).Trim()
        }
    }
    return $values
}

function Get-ServerCredential($Values, [string]$Name) {
    if ($Name -in $secretFields) {
        if ($Values[$Name] -isnot [System.Security.SecureString]) {
            throw 'Saved server credentials are invalid. Run .\octopus-windows.ps1 setup again.'
        }
        return [System.Net.NetworkCredential]::new('', $Values[$Name]).Password
    }
    return [string]$Values[$Name]
}

if ($Action -eq 'setup') {
    $values = Read-ServerCredentials
    $username = $values['OCTOPUS_CLIENT_ADMIN_USERNAME']
    if (-not $username -or $username.Length -gt 128) { throw 'Provide an administrator username of at most 128 characters.' }
    if ((Get-ServerCredential $values 'OCTOPUS_CLIENT_ADMIN_SECRET').Trim().Length -lt 8) {
        throw 'Provide an administrator password of at least 8 characters.'
    }
    if (-not $values['OCTOPUS_TURNSTILE_SITE_KEY'] -or
        [string]::IsNullOrWhiteSpace((Get-ServerCredential $values 'OCTOPUS_TURNSTILE_SECRET_KEY'))) {
        throw 'Provide both Cloudflare Turnstile keys.'
    }
    [void][IO.Directory]::CreateDirectory($credentialHome)
    $stagedFile = "$credentialFile.$([Guid]::NewGuid()).tmp"
    try {
        Export-Clixml -InputObject $values -LiteralPath $stagedFile
        [IO.File]::Move($stagedFile, $credentialFile, $true)
    } finally {
        [IO.File]::Delete($stagedFile)
    }
    Write-Output "Agent server credentials saved for Home: $credentialHome"
    exit 0
}

$node = Get-Command node.exe -CommandType Application | Select-Object -First 1
try {
    if ($NoProcessSandbox) { Set-LaunchEnvironment 'OCTOPUS_WINDOWS_UNSANDBOXED' '1' }
    if ($Action -eq 'serve') {
        $missing = @($credentialFields.Keys | Where-Object { -not [Environment]::GetEnvironmentVariable($_, 'Process') })
        $values = $null
        if ($PromptForServerCredentials) {
            $values = Read-ServerCredentials
            $missing = $credentialFields.Keys
        } elseif ($missing.Count -and (Test-Path -LiteralPath $credentialFile -PathType Leaf)) {
            try {
                $values = Import-Clixml -LiteralPath $credentialFile
            } catch {
                throw 'Could not open saved server credentials with this Windows account. Run .\octopus-windows.ps1 setup again.'
            }
        }
        if ($null -ne $values) {
            foreach ($name in $missing) {
                Set-LaunchEnvironment $name (Get-ServerCredential $values $name)
            }
        }
    }
    & $node.Source @arguments
    $result = $LASTEXITCODE
} finally {
    foreach ($entry in $priorEnvironment.GetEnumerator()) {
        [Environment]::SetEnvironmentVariable($entry.Key, $entry.Value, 'Process')
    }
}
exit $result
