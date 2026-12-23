# Local CI: the gate to run before any push. It answers here, in minutes, what the CI would answer.
#
# Usage: powershell -ExecutionPolicy Bypass -File scripts/ci-local.ps1 [options]
#   -So front,windows,linux,macos  only these parts (default: all)
#   -Ref <commit>                  checks a commit instead of the working tree
#   -Jobs <n>                      compiler processes at once (default 4; each one takes memory)
#   -Distro <name>                 WSL distribution (default: the first one that is not Docker's)
#   -Listar                        only shows what would run
#
# The parts:
#   front    versions, types, tests, build and size budget: every `npm` and `node` step of ci.yml
#   windows  the `windows` job of ci.yml, plus the formatting check
#   linux    the `linux` job, plus what `checks` does besides the above, inside WSL
#            (scripts/ci-local-linux.sh)
#   macos    type check of both Mac targets, inside WSL (scripts/ci-local-macos.sh)
#
# Faithful to the CI by construction:
#   - The commands are read from .github/workflows/ci.yml, never copied here. A step this script
#     does not understand counts as a failure, so a change in ci.yml cannot drop a check in silence.
#     The `if:` conditions count too: what a job would skip after a failure shows up as "pulado".
#     One difference: here a failure in `checks` does not keep the other jobs from running.
#   - It checks the files git would publish (tracked, plus new ones that are not ignored), so a file
#     that only exists on this machine is missed here too.
#   - Line endings are the runner's: CRLF on Windows (Git for Windows' default), LF on Linux.
#   - TEMP is an 8.3 short path, as on the Windows runner (C:\Users\RUNNER~1\...). On Linux the tests
#     also run with TMPDIR behind a symbolic link, as on macOS. The GPU is hidden: a runner has none.
#
# It works on copies: ~\boladao-ci-local on Windows and ~/boladao-ci-local in WSL (some GB each;
# delete them whenever you like). The repository, its build-web and src-tauri\target, and the app's
# profile are never touched. It installs nothing: what is missing is named, and counts as a failure.
# Like the CI, it downloads the npm packages, the crates and the engines into those copies.
#
# Only in the CI: the media tests (CPU video encoders), the packages, ARM64 and the tests on a Mac.

param(
    [string[]]$So = @("front", "windows", "linux", "macos"),
    [string]$Ref,
    [int]$Jobs = 4,
    [string]$Distro,
    [switch]$Listar
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
# Not in %LOCALAPPDATA%: Windows redirects that folder for packaged apps, and a terminal inside one
# would see two paths for the same file, which breaks Vitest.
$Work = Join-Path $HOME "boladao-ci-local"
$StepDir = Join-Path $Work "passos"
$Logs = Join-Path $Work "logs"
$WinTree = Join-Path $Work "windows"
$Temp = Join-Path $Work "temp-de-nome-longo"
$Utf8 = New-Object System.Text.UTF8Encoding($false)
$Results = New-Object System.Collections.ArrayList
$AllParts = @("front", "windows", "linux", "macos")
$WebStep = '^(npm|node|npx) '
$MinCargo = 97 # 1.97: older ones ignore CARGO_BUILD_WARNINGS, and warnings would pass in silence

# With `-File`, PowerShell hands over "a,b" as one string.
$So = @($So | ForEach-Object { $_ -split "[,\s]+" } | Where-Object { $_ } | ForEach-Object { $_.ToLower() })
$Unknown = @($So | Where-Object { $AllParts -notcontains $_ })
if ($Unknown.Count) { throw "Parte desconhecida: $($Unknown -join ', '). Use: $($AllParts -join ', ')." }

function Add-Result {
    param([string]$Part, [string]$Name, [string]$Status, [int]$Seconds = 0, [string]$Log = "", [string]$Message = "")
    [void]$Results.Add([pscustomobject]@{
        Part = $Part; Name = $Name; Status = $Status; Seconds = $Seconds; Log = $Log; Message = $Message
    })
}

# --- ci.yml ---------------------------------------------------------------------------------------

# An `if:` as a list of tests that must all pass: "always", "success", "failure", "never" or
# "step:<id>". $null when it says something this script does not know. The run here is a push.
function Convert-Condition {
    param([string]$If)
    $Tokens = @()
    $Status = $false
    foreach ($Term in @($If -split '\s*&&\s*' | Where-Object { $_ })) {
        switch -Regex ($Term.Trim()) {
            '^(always\(\)|!\s*cancelled\(\))$' { $Tokens += "always"; $Status = $true; break }
            '^success\(\)$' { $Tokens += "success"; $Status = $true; break }
            '^(failure|cancelled)\(\)$' { $Tokens += "never"; $Status = $true; break }
            "^steps\.([\w-]+)\.outcome == 'success'$" { $Tokens += "step:$($Matches[1])"; break }
            "^github\.event_name (==|!=) '(\w+)'$" {
                if (($Matches[2] -eq "push") -ne ($Matches[1] -eq "==")) { $Tokens += "never" }
                break
            }
            default { return $null }
        }
    }
    # As in the CI: without a status function, a step only runs if none before it failed.
    if (-not $Status) { $Tokens += "success" }
    return ,$Tokens
}

# Reads the subset of YAML that ci.yml uses: two-space indentation, plain or quoted values and block
# scalars. Returns the workflow's env and, per job, its env and its `run` steps in order.
function Read-Workflow {
    param([string]$Text)
    $Lines = $Text.Replace("`r", "").Split("`n")
    $Flow = @{ Env = [ordered]@{}; Jobs = [ordered]@{}; Matrix = @() }
    $Top = ""; $JobKey = ""; $StepKey = ""; $Job = $null; $Step = $null
    $i = 0
    while ($i -lt $Lines.Count) {
        $Line = $Lines[$i]
        $i++
        if ($Line -match '^\s*(#|$)') { continue }
        $Indent = $Line.Length - $Line.TrimStart().Length
        $Body = $Line.Trim()
        if ($JobKey -eq "steps" -and $Indent -eq 6 -and $Body.StartsWith("- ")) {
            $Step = @{ Id = ""; Name = ""; Run = ""; Shell = ""; If = ""; Dir = ""; Env = [ordered]@{} }
            [void]$Job.Steps.Add($Step)
            $Indent = 8
            $Body = $Body.Substring(2).Trim()
        }
        if ($Body -notmatch '^([\w.-]+):(?:\s+(.*))?$') { continue }
        $Key = $Matches[1]
        $Value = "$($Matches[2])"
        if ($Value -match '^[|>][+-]?$') {
            $Block = New-Object System.Collections.ArrayList
            while ($i -lt $Lines.Count -and ($Lines[$i].Trim() -eq "" -or $Lines[$i] -match "^ {$($Indent + 1),}")) {
                [void]$Block.Add($Lines[$i])
                $i++
            }
            $First = "$($Block | Where-Object { $_.Trim() } | Select-Object -First 1)"
            $Margin = $First.Length - $First.TrimStart().Length
            $Separator = if ($Value[0] -eq '|') { "`n" } else { " " }
            $Value = (@($Block | ForEach-Object { if ($_.Length -gt $Margin) { $_.Substring($Margin) } else { "" } }) -join $Separator).TrimEnd()
        } elseif ($Value -match '^"(.*?)"\s*(#.*)?$' -or $Value -match "^'(.*?)'\s*(#.*)?$") {
            $Value = $Matches[1]
        } else {
            $Value = ($Value -replace '\s+#.*$', '').Trim()
        }

        if ($Indent -eq 0) { $Top = $Key; $JobKey = "" }
        elseif ($Top -eq "env" -and $Indent -eq 2) { $Flow.Env[$Key] = $Value }
        elseif ($Top -eq "jobs" -and $Indent -eq 2) {
            $Job = @{ Env = [ordered]@{}; Steps = New-Object System.Collections.ArrayList }
            $Flow.Jobs[$Key] = $Job
            $JobKey = ""
        }
        elseif ($Top -eq "jobs" -and $Indent -eq 4) {
            $JobKey = $Key
            $StepKey = ""
            if ($Key -eq "strategy") { $Flow.Matrix += @($Flow.Jobs.Keys)[-1] }
        }
        elseif ($JobKey -eq "env" -and $Indent -eq 6) { $Job.Env[$Key] = $Value }
        elseif ($JobKey -eq "steps" -and $Indent -eq 8) {
            $StepKey = $Key
            switch ($Key) {
                "id" { $Step.Id = $Value }
                "name" { $Step.Name = $Value }
                "run" { $Step.Run = $Value }
                "shell" { $Step.Shell = $Value }
                "if" { $Step.If = ($Value -replace '^\$\{\{\s*(.*?)\s*\}\}$', '$1') }
                "working-directory" { $Step.Dir = $Value }
            }
        }
        elseif ($JobKey -eq "steps" -and $StepKey -eq "env" -and $Indent -eq 10) { $Step.Env[$Key] = $Value }
        elseif ($Key -eq "defaults" -or $JobKey -eq "defaults" -or $Top -eq "defaults") {
            throw "O ci.yml usa defaults:, que o ci-local.ps1 não lê. Ponha shell e pasta no passo."
        }
    }
    foreach ($Id in @("windows", "linux")) {
        if (-not $Flow.Jobs.Contains($Id)) { throw "O ci.yml não tem o job '$Id'. Ajuste Get-Steps em scripts/ci-local.ps1." }
    }
    foreach ($Id in @($Flow.Jobs.Keys)) {
        $Runs = @($Flow.Jobs[$Id].Steps | Where-Object { $_.Run })
        foreach ($Item in $Runs) {
            $Item.Job = $Id
            if (-not $Item.Name) { $Item.Name = $Item.Run.Split("`n")[0] }
            $All = [ordered]@{}
            foreach ($Source in @($Flow.Env, $Flow.Jobs[$Id].Env, $Item.Env)) {
                foreach ($Name in $Source.Keys) { $All[$Name] = $Source[$Name] }
            }
            $Item.Env = $All
            $Item.When = Convert-Condition $Item.If
        }
        $Flow.Jobs[$Id] = $Runs
    }
    return $Flow
}

# The tests behind BOLADAO_MEDIA_CI encode video on the CPU and only run in the CI: no step that
# turns them on ever gets past here.
function Test-MediaStep { param($Step) return ($Step.Env.Contains("BOLADAO_MEDIA_CI") -or $Step.Run -match 'BOLADAO_MEDIA_CI|media_ci') }

# The steps of a part, each different command once.
function Get-Steps {
    param($Flow, [string]$Part)
    $All = @($Flow.Jobs.Keys | ForEach-Object { $Flow.Jobs[$_] })
    $Picked = switch ($Part) {
        "front" { $All | Where-Object { $_.Run -match $WebStep } }
        "windows" { @($All | Where-Object { $_.Run -match '^cargo fmt ' }) + @($Flow.Jobs["windows"]) }
        "linux" {
            @($All | Where-Object { @("windows", "linux", "macos") -notcontains $_.Job -and $_.Run -notmatch $WebStep -and $_.Run -notmatch '^cargo ' }) +
            @($Flow.Jobs["linux"])
        }
    }
    $Seen = @{}
    foreach ($Step in $Picked) {
        if ((Test-MediaStep $Step) -or $Step.When -contains "never" -or $Seen.ContainsKey($Step.Run)) { continue }
        $Seen[$Step.Run] = $true
        $Step
    }
}

# Fills in the expressions both sides know. Anything else would run with the wrong meaning.
function Resolve-Expressions {
    param([string]$Text, [string]$Workspace, [string]$TempDir)
    $Text = $Text -replace '\$\{\{\s*github\.workspace\s*\}\}', $Workspace.Replace('$', '$$')
    return ($Text -replace '\$\{\{\s*runner\.temp\s*\}\}', $TempDir.Replace('$', '$$'))
}

function Test-Step {
    param([string]$Part, $Step)
    $Text = Resolve-Expressions ((@($Step.Run, $Step.Dir) + @($Step.Env.Values)) -join "`n") "" ""
    $Reason = if ($Text -match '\$\{\{.*?\}\}') { "expressão $($Matches[0])" }
    elseif ($null -eq $Step.When) { "condição if: $($Step.If)" }
    elseif (@("", "powershell", "pwsh", "bash") -notcontains $Step.Shell) { "shell: $($Step.Shell)" }
    if (-not $Reason) { return $true }
    Add-Result $Part $Step.Name "falhou" -Message "O CI local não sabe rodar este passo do ci.yml ($Reason)."
    return $false
}

# --- the tree -------------------------------------------------------------------------------------

$Latin1 = [System.Text.Encoding]::GetEncoding(28591)
function Convert-Eol {
    param([byte[]]$Bytes, [string]$Eol)
    $Text = $Latin1.GetString($Bytes).Replace("`r`n", "`n")
    if ($Eol -eq "crlf") { $Text = $Text.Replace("`n", "`r`n") }
    return ,$Latin1.GetBytes($Text)
}

# path -> content of what git would publish, with the line endings of a checkout with core.autocrlf
# on (crlf) or off (lf). Read-only: the index and the objects of the repository are not touched.
function Get-Tree {
    param([string]$Eol)
    $Tree = New-Object "System.Collections.Generic.Dictionary[string,byte[]]" ([System.StringComparer]::Ordinal)
    if ($Ref) {
        Add-Type -AssemblyName System.IO.Compression
        $Zip = Join-Path $Work "commit.zip"
        $AutoCrlf = if ($Eol -eq "crlf") { "true" } else { "false" }
        & git -C $RepoRoot -c "core.autocrlf=$AutoCrlf" archive --format=zip -o $Zip $Ref
        if ($LASTEXITCODE -ne 0) { throw "O git não achou o commit $Ref." }
        $Stream = [System.IO.File]::OpenRead($Zip)
        try {
            $Archive = New-Object System.IO.Compression.ZipArchive($Stream)
            foreach ($Entry in $Archive.Entries) {
                if ($Entry.FullName.EndsWith("/")) { continue }
                $Memory = New-Object System.IO.MemoryStream
                $Source = $Entry.Open()
                $Source.CopyTo($Memory)
                $Source.Close()
                $Tree[$Entry.FullName] = $Memory.ToArray()
            }
        } finally {
            $Stream.Close()
            Remove-Item -LiteralPath $Zip
        }
        return $Tree
    }
    $Listing = (& git -C $RepoRoot ls-files --eol -z --cached --others --exclude-standard) -join "`n"
    if ($LASTEXITCODE -ne 0) { throw "O git não listou os arquivos do repositório." }
    foreach ($Item in $Listing.Split([char]0)) {
        if ($Item -notmatch '(?s)^i/(\S*)\s+w/(\S*)\s+attr/(.*?)\s*\t(.+)$') { continue }
        $Index, $OnDisk, $Attr, $Path = $Matches[1], $Matches[2], $Matches[3], $Matches[4]
        $File = Join-Path $RepoRoot $Path
        if (-not [System.IO.File]::Exists($File)) { continue }
        $Bytes = [System.IO.File]::ReadAllBytes($File)
        # Git leaves alone binaries and files committed with CRLF.
        $IsText = @("lf", "crlf", "mixed") -contains $OnDisk
        if ($IsText -and $Attr -notmatch '-text' -and @("crlf", "mixed") -notcontains $Index) {
            $Want = if ($Attr -match 'eol=(crlf|lf)') { $Matches[1] } else { $Eol }
            $Bytes = Convert-Eol $Bytes $Want
        }
        $Tree[$Path] = $Bytes
    }
    return $Tree
}

# Makes $Target hold exactly $Tree, besides what the build creates there. A changed file keeps the
# current time: Cargo compares dates, and an older one would pass for already built.
function Sync-Tree {
    param($Tree, [string]$Target)
    $ListFile = "$Target.lista"
    if (Test-Path -LiteralPath $ListFile) {
        foreach ($Old in [System.IO.File]::ReadAllLines($ListFile)) {
            if ($Old -and -not $Tree.ContainsKey($Old)) { Remove-Item -LiteralPath (Join-Path $Target $Old) -Force -ErrorAction SilentlyContinue }
        }
    }
    foreach ($Path in $Tree.Keys) {
        $File = Join-Path $Target $Path
        if ([System.IO.File]::Exists($File) -and
            [Convert]::ToBase64String([System.IO.File]::ReadAllBytes($File)) -ceq [Convert]::ToBase64String($Tree[$Path])) { continue }
        [void][System.IO.Directory]::CreateDirectory((Split-Path -Parent $File))
        [System.IO.File]::WriteAllBytes($File, $Tree[$Path])
    }
    [System.IO.File]::WriteAllLines($ListFile, [string[]]@($Tree.Keys), $Utf8)
}

# --- running --------------------------------------------------------------------------------------

function Test-Command { param([string]$Name) return [bool](Get-Command $Name -CommandType Application -ErrorAction SilentlyContinue) }

# cmd.exe merges the two outputs in order, which PowerShell 5.1 cannot do without breaking stderr.
function Invoke-Logged {
    param([string]$Exe, [string]$Arguments, [string]$Log, [string]$Directory)
    $Info = New-Object System.Diagnostics.ProcessStartInfo
    $Info.FileName = Join-Path $env:SystemRoot "System32\cmd.exe"
    $Info.Arguments = "/d /s /c `"`"$Exe`" $Arguments > `"$Log`" 2>&1 < NUL`""
    $Info.WorkingDirectory = $Directory
    $Info.UseShellExecute = $false
    $Process = [System.Diagnostics.Process]::Start($Info)
    $Process.WaitForExit()
    return $Process.ExitCode
}

# The bash of Git for Windows, as on the runner: the one in System32 is WSL.
function Get-GitBash {
    $Folder = "$(& git --exec-path)".Replace("/", "\")
    while ($Folder) {
        $Bash = Join-Path $Folder "bin\bash.exe"
        if (Test-Path -LiteralPath $Bash) { return $Bash }
        $Folder = Split-Path -Parent $Folder
    }
    throw "Falta o bash do Git for Windows: https://git-scm.com"
}

function Invoke-WindowsStep {
    param([string]$Part, $Step, [int]$Number)
    $Base = "{0}-{1:d2}" -f $Part, $Number
    $Run = Resolve-Expressions $Step.Run $WinTree $env:TEMP
    $Stamp = Join-Path $WinTree "node_modules\.ci-local"
    if ($Run -eq "npm ci") {
        $Lock = "$(& node -v) $((Get-FileHash -LiteralPath (Join-Path $WinTree 'package-lock.json') -Algorithm SHA256).Hash)"
        if ((Test-Path -LiteralPath $Stamp) -and [System.IO.File]::ReadAllText($Stamp) -eq $Lock) {
            Add-Result $Part $Step.Name "ok" -Message "em dia"
            return
        }
    }
    if ($Step.Shell -eq "bash") {
        $File = Join-Path $StepDir "$Base.sh"
        [System.IO.File]::WriteAllText($File, "$Run`n", $Utf8)
        $Exe = Get-GitBash
        $Arguments = "--noprofile --norc -eo pipefail `"$File`""
    } else {
        $File = Join-Path $StepDir "$Base.ps1"
        $Script = "`$ErrorActionPreference = 'stop'`r`n$Run`r`nif (Test-Path variable:LASTEXITCODE) { exit `$LASTEXITCODE }`r`n"
        [System.IO.File]::WriteAllText($File, $Script, (New-Object System.Text.UTF8Encoding($true)))
        $Exe = if ($Step.Shell -ne "powershell" -and (Test-Command "pwsh.exe")) { "pwsh.exe" } else { "powershell.exe" }
        $Arguments = "-NoProfile -NonInteractive -ExecutionPolicy Bypass -File `"$File`""
    }
    $Saved = @{}
    foreach ($Name in $Step.Env.Keys) {
        $Saved[$Name] = [Environment]::GetEnvironmentVariable($Name)
        [Environment]::SetEnvironmentVariable($Name, (Resolve-Expressions $Step.Env[$Name] $WinTree $env:TEMP))
    }
    Write-Host ("  {0,-8} {1}" -f $Part, $Step.Name)
    $Watch = [System.Diagnostics.Stopwatch]::StartNew()
    try {
        $Code = Invoke-Logged $Exe $Arguments (Join-Path $Logs "$Base.log") (Join-Path $WinTree $Step.Dir)
    } finally {
        foreach ($Name in $Saved.Keys) { [Environment]::SetEnvironmentVariable($Name, $Saved[$Name]) }
    }
    if ($Run -eq "npm ci" -and $Code -eq 0 -and (Test-Path -LiteralPath (Split-Path -Parent $Stamp))) {
        [System.IO.File]::WriteAllText($Stamp, $Lock)
    }
    $Status = if ($Code -eq 0) { "ok" } else { "falhou" }
    Add-Result $Part $Step.Name $Status $Watch.Elapsed.TotalSeconds "$Base.log"
}

function Invoke-WindowsParts {
    param($Flow)
    $Missing = $false
    $First = if ($So -contains "front") { "front" } else { "windows" }
    foreach ($Tool in @(@("node", "Instale o Node 22: https://nodejs.org"), @("npm", "Instale o npm (vem com o Node)"))) {
        if (-not (Test-Command $Tool[0])) { Add-Result $First "falta $($Tool[0])" "faltou" -Message $Tool[1]; $Missing = $true }
    }
    $Rust = $So -contains "windows"
    if ($Rust) {
        if (-not (Test-Command "cargo") -or -not (Test-Command "rustup")) {
            Add-Result "windows" "falta o Rust" "faltou" -Message "Instale o Rust: https://rustup.rs"
            $Rust = $false
        } elseif (-not (@(& rustup toolchain list) -match '^stable')) {
            Add-Result "windows" "falta o Rust stable" "faltou" -Message "Rode: rustup toolchain install stable"
            $Rust = $false
        } elseif ([int]((& cargo +stable -V) -split '\.')[1] -lt $MinCargo) {
            Add-Result "windows" "Rust antigo" "faltou" -Message "O CI usa o Rust stable mais novo. Rode: rustup update stable"
            $Rust = $false
        } elseif (-not (@(& rustup component list --installed --toolchain stable) -match '^rustfmt')) {
            Add-Result "windows" "falta o rustfmt" "faltou" -Message "Rode: rustup component add rustfmt --toolchain stable"
            $Rust = $false
        }
    }
    if ($Missing) { return }
    if ($Rust -and @(& rustup check) -match '^stable.*update available') {
        Write-Host "  aviso: há um Rust stable mais novo, que é o do CI. Rode: rustup update stable" -ForegroundColor Yellow
    }

    Sync-Tree $Trees.Windows $WinTree
    if ($Rust) {
        # Spares a download: fetch-binaries.ps1 checks the SHA-256 of whatever is in the cache.
        $Cache = Join-Path $RepoRoot "vendor\cache"
        $Copy = Join-Path $WinTree "vendor\cache"
        [void][System.IO.Directory]::CreateDirectory($Copy)
        if (Test-Path -LiteralPath $Cache) {
            Get-ChildItem -LiteralPath $Cache -File |
                Where-Object { -not (Test-Path -LiteralPath (Join-Path $Copy $_.Name)) } |
                Copy-Item -Destination $Copy
        }
    }

    # Out goes what would change the build here and not there (and BOLADAO_MEDIA_CI, which encodes
    # video on the CPU). In come a runner's settings and an empty profile.
    $NpmCache = "$(& npm config get cache)"
    foreach ($Name in @(Get-ChildItem Env: | ForEach-Object { $_.Name })) {
        if ($Name -match '^(CARGO_(BUILD|PROFILE|TARGET|ENCODED)_.*|RUSTFLAGS|RUSTC_.*|BOLADAO_.*|TAURI_.*|SOURCE_DATE_EPOCH|NODE_ENV)$') {
            [Environment]::SetEnvironmentVariable($Name, $null)
        }
    }
    $AppProfile = Join-Path $Work "perfil"
    foreach ($Dir in @($Temp, $AppProfile)) {
        if (Test-Path -LiteralPath $Dir) { Remove-Item -LiteralPath $Dir -Recurse -Force }
    }
    foreach ($Dir in @($Temp, "$AppProfile\roaming", "$AppProfile\local")) { [void][System.IO.Directory]::CreateDirectory($Dir) }
    $Short = (New-Object -ComObject Scripting.FileSystemObject).GetFolder($Temp).ShortPath
    if ($Short -notmatch '~\d') {
        Write-Host "  aviso: este disco não gera nomes curtos (8.3), então o TEMP do runner não é imitado." -ForegroundColor Yellow
    }
    $Runner = @{
        CI = "true"; GITHUB_WORKSPACE = $WinTree; RUNNER_TEMP = $Short; GITHUB_OUTPUT = "$Short\saida"
        TEMP = $Short; TMP = $Short
        APPDATA = "$AppProfile\roaming"; LOCALAPPDATA = "$AppProfile\local"
        npm_config_cache = $NpmCache; RUSTUP_TOOLCHAIN = "stable"
        CUDA_VISIBLE_DEVICES = "-1" # A runner has no GPU: the NVENC tests skip themselves.
        CARGO_BUILD_JOBS = "$Jobs"; CARGO_INCREMENTAL = "0"; CARGO_PROFILE_DEV_DEBUG = "0"
    }
    foreach ($Name in $Runner.Keys) { [Environment]::SetEnvironmentVariable($Name, $Runner[$Name]) }

    $Done = @{}
    foreach ($Part in @("front", "windows")) {
        if ($So -notcontains $Part -or ($Part -eq "windows" -and -not $Rust)) { continue }
        $Number = 0
        $Job = ""
        foreach ($Step in @(Get-Steps $Flow $Part)) {
            $Number++
            if ($Step.Job -ne $Job) { $Job = $Step.Job; $Broken = $false; $Passed = @{} }
            if (-not $Done.ContainsKey($Step.Run)) {
                if (-not (Test-Step $Part $Step)) { $Broken = $true; continue }
                $Blocked = @($Step.When | Where-Object { ($_ -eq "success" -and $Broken) -or ($_ -like "step:*" -and -not $Passed[$_]) })
                if ($Blocked.Count) { Add-Result $Part $Step.Name "pulado"; continue }
                Invoke-WindowsStep $Part $Step $Number
                $Done[$Step.Run] = $Results[$Results.Count - 1].Status -eq "ok"
            }
            $Passed["step:$($Step.Id)"] = $Done[$Step.Run]
            if (-not $Done[$Step.Run]) { $Broken = $true }
        }
    }
}

function Invoke-WslParts {
    param($Flow)
    $Parts = @(@("linux", "macos") | Where-Object { $So -contains $_ })
    $Distros = @()
    if (Test-Command "wsl.exe") {
        # wsl.exe answers in UTF-16.
        $Distros = @(((& wsl.exe -l -q) -join "`n").Replace("`0", "") -split "[\r\n]+" | Where-Object { $_.Trim() -and $_ -notlike "docker-desktop*" })
    }
    $Name = if ($Distro) { $Distro } elseif ($Distros.Count) { $Distros[0].Trim() } else { "" }
    if (-not $Name -or $Distros -notcontains $Name) {
        $Hint = if ($Distro -and $Distros.Count) { "Distribuições instaladas: $($Distros -join ', ')" } else { "Instale o WSL com uma distribuição: wsl --install -d Ubuntu" }
        foreach ($Part in $Parts) { Add-Result $Part "falta o WSL" "faltou" -Message $Hint }
        return
    }

    Sync-Tree $Trees.Linux (Join-Path $Work "linux")
    $Steps = @(Get-Steps $Flow "linux")
    # When ci.yml has its own pass with TMPDIR, this script does not add another.
    $HasTmpdir = [bool](@($Steps | Where-Object { $_.Run -match 'TMPDIR' -or $_.Env.Contains("TMPDIR") }).Count)
    $Lines = New-Object System.Collections.ArrayList
    $Number = 0
    foreach ($Step in $Steps) {
        $Number++
        if ($Parts -notcontains "linux" -or -not (Test-Step "linux" $Step)) { continue }
        $File = "linux-{0:d2}.sh" -f $Number
        $Header = if ($Step.Shell) { "set -eo pipefail" } else { "set -e" }
        foreach ($Key in $Step.Env.Keys) {
            $Header += "`nexport $Key=`"$((Resolve-Expressions $Step.Env[$Key].Replace('"', '\"') '$GITHUB_WORKSPACE' '$RUNNER_TEMP'))`""
        }
        if ($Step.Dir) { $Header += "`ncd `"$(Resolve-Expressions $Step.Dir '$GITHUB_WORKSPACE' '$RUNNER_TEMP')`"" }
        $Run = Resolve-Expressions $Step.Run '$GITHUB_WORKSPACE' '$RUNNER_TEMP'
        [System.IO.File]::WriteAllText((Join-Path $StepDir $File), "$Header`n$Run`n", $Utf8)
        $Kind = if ($Run -eq "npm ci") { "npm-ci" } elseif ($Run -match 'cargo test' -and $Run -notmatch '--no-run' -and -not $HasTmpdir) { "cargo-test" } else { "-" }
        $Id = if ($Step.Id) { $Step.Id } else { "-" }
        [void]$Lines.Add("$File`t$Kind`t$($Step.Job)`t$Id`t$($Step.When -join ' ')`t$($Step.Name)")
    }
    [System.IO.File]::WriteAllText((Join-Path $StepDir "linux.passos"), (($Lines -join "`n") + "`n"), $Utf8)
    foreach ($File in @("ci-local-linux.sh", "ci-local-macos.sh")) {
        $Bytes = Convert-Eol ([System.IO.File]::ReadAllBytes((Join-Path $PSScriptRoot $File))) "lf"
        [System.IO.File]::WriteAllBytes((Join-Path $StepDir $File), $Bytes)
    }

    $env:BOLADAO_CI_JOBS = "$Jobs"
    $env:WSLENV = "BOLADAO_CI_JOBS/u:$env:WSLENV"
    foreach ($Part in $Parts) {
        & wsl.exe -d $Name --cd $StepDir -- bash "ci-local-$Part.sh" | Out-Host
        $Table = Join-Path $Logs "$Part.tsv"
        $Rows = @(if (Test-Path -LiteralPath $Table) { [System.IO.File]::ReadAllLines($Table) })
        if (-not $Rows.Count) { Add-Result $Part "rodar no WSL" "falhou" -Message "A distribuição $Name não rodou o ci-local-$Part.sh." }
        foreach ($Row in $Rows) {
            $Cell = $Row.Split("`t")
            Add-Result $Cell[0] $Cell[1] $Cell[2] $Cell[3] $Cell[4].Replace("-.", "") $Cell[5]
        }
    }
}

# --- the report -----------------------------------------------------------------------------------

# What broke, in a line each: failed tests with their place, then errors of the compilers, of the
# formatter, of TypeScript and of Vitest. With none of those, the end of the log.
function Get-Failures {
    param([string]$Log)
    $Lines = @([System.IO.File]::ReadAllLines($Log) | ForEach-Object { $_ -replace "\x1b\[[0-9;]*[A-Za-z]", "" })
    $Found = New-Object System.Collections.Specialized.OrderedDictionary
    $Place = @{}
    foreach ($Line in $Lines) {
        if ($Line -match "^thread '(.+?)' .*panicked at (.+?:\d+):\d+") { $Place[$Matches[1]] = $Matches[2] }
    }
    $Level = if (@($Lines) -match 'warnings are denied') { "error|warning" } else { "error" }
    for ($i = 0; $i -lt $Lines.Count; $i++) {
        $Line = $Lines[$i]
        $Text = $null
        if ($Line -match '^test (\S+)( - should panic)? \.\.\. FAILED') {
            $Text = "teste $($Matches[1])"
            if ($Place[$Matches[1]]) { $Text += " ($($Place[$Matches[1]]))" }
        } elseif ($Line -cmatch "^($Level)(\[E\d+\])?: " -and $Line -notmatch 'could not compile|test failed|targets? failed|aborting due to|generated \d+ warning|warnings are denied') {
            $Text = $Line
            $Where = $Lines[($i + 1)..([Math]::Min($i + 4, $Lines.Count - 1))] | Where-Object { $_ -match '^\s*--> ' } | Select-Object -First 1
            if ($Where) { $Text += " ($($Where -replace '^\s*--> ', ''))" }
        } elseif ($Line -match '^Diff in (.+?):(\d+)') {
            $Text = "formatação: $($Matches[1] -replace '^\\\\\?\\', ''):$($Matches[2])"
        } elseif ($Line -match '^\S.*\(\d+,\d+\): error TS\d+|^\s*FAIL\s+\S|^\.github/workflows/\S+:\d+:\d+: ' -or
            # 101 is a test that failed, listed above. Anything else is a test program that crashed.
            ($Line -match "process didn.t exit successfully" -and $Line -notmatch 'exit (code|status): 101\)')) {
            $Text = $Line.Trim()
        }
        if ($Text -and -not $Found.Contains($Text)) { $Found.Add($Text, $true) }
    }
    if ($Found.Count) { return @($Found.Keys) }
    return @($Lines | Where-Object { $_.Trim() } | Select-Object -Last 8)
}

function Write-Report {
    param($Flow, [double]$Seconds)
    Write-Host "`n  Parte    Resultado   Tempo  Etapa"
    foreach ($Row in $Results) {
        $Color = switch ($Row.Status) { "ok" { "Green" } "pulado" { "Yellow" } default { "Red" } }
        $Note = if ($Row.Status -eq "ok" -and $Row.Message) { " ($($Row.Message))" } else { "" }
        Write-Host ("  {0,-8} " -f $Row.Part) -NoNewline
        Write-Host ("{0,-9} " -f $Row.Status) -NoNewline -ForegroundColor $Color
        Write-Host ("{0,6}s  {1}{2}" -f $Row.Seconds, $Row.Name, $Note)
    }
    $Bad = @($Results | Where-Object { @("ok", "pulado") -notcontains $_.Status })
    foreach ($Row in $Bad) {
        Write-Host "`n$($Row.Part): $($Row.Name)" -ForegroundColor Red
        if ($Row.Message) { Write-Host "  $($Row.Message)"; continue }
        $Log = Join-Path $Logs $Row.Log
        $Failures = @(Get-Failures $Log)
        $Failures | Select-Object -First 30 | ForEach-Object { Write-Host "  $_" }
        if ($Failures.Count -gt 30) { Write-Host "  … e mais $($Failures.Count - 30)" }
        Write-Host "  log: $Log" -ForegroundColor DarkGray
    }
    $Covered = @(foreach ($Part in $AllParts) { Get-Steps $Flow $Part }) | ForEach-Object { $_.Run }
    $CiOnly = @(foreach ($Id in $Flow.Jobs.Keys) {
        $Steps = @($Flow.Jobs[$Id] | Where-Object { $_.When -notcontains "never" })
        $Left = @($Steps | Where-Object { $Covered -notcontains $_.Run })
        if ($Id -eq "macos" -or $Left.Count -eq $Steps.Count) { $Id } else { $Left | ForEach-Object { "$Id ($($_.Name))" } }
        if ($Flow.Matrix -contains $Id) { "$Id (as outras arquiteturas)" }
    })
    if ($CiOnly.Count) { Write-Host "`nSó no CI: $($CiOnly -join ', '). O macOS aqui é só checagem de tipos." -ForegroundColor DarkGray }
    $Total = "{0}min{1:d2}s" -f [int][Math]::Floor($Seconds / 60), [int]($Seconds % 60)
    if ($Bad.Count) { Write-Host "`n$($Bad.Count) de $($Results.Count) etapas não passaram, em $Total. Não suba." -ForegroundColor Red }
    else { Write-Host "`nTudo passou, em $Total." -ForegroundColor Green }
    return $Bad.Count
}

# --- main -----------------------------------------------------------------------------------------

if (-not (Test-Command "git")) { throw "Falta o Git: https://git-scm.com" }
$Lock = $null
$Encoding = [Console]::OutputEncoding
$Environment = [Environment]::GetEnvironmentVariables()
$Clock = [System.Diagnostics.Stopwatch]::StartNew()
$Failed = 1
try {
    [Console]::OutputEncoding = $Utf8
    $Workflow = if ($Ref) { (& git -C $RepoRoot show "${Ref}:.github/workflows/ci.yml") -join "`n" }
    else { [System.IO.File]::ReadAllText((Join-Path $RepoRoot ".github\workflows\ci.yml")) }
    if (-not $Workflow) { throw "Sem .github/workflows/ci.yml em $Ref." }
    $Flow = Read-Workflow $Workflow
    if ($Listar) {
        foreach ($Part in @($So | Where-Object { $_ -ne "macos" })) {
            foreach ($Step in @(Get-Steps $Flow $Part)) { Write-Host ("  {0,-8} {1}`n           {2}" -f $Part, $Step.Name, $Step.Run.Replace("`n", "`n           ")) }
        }
        $Failed = 0
        return
    }
    [void][System.IO.Directory]::CreateDirectory($Work)
    # Two runs at once would share the same copies.
    try { $Lock = [System.IO.File]::Open((Join-Path $Work "em-uso"), "OpenOrCreate", "ReadWrite", "None") }
    catch { throw "Já há um ci-local rodando (pasta $Work)." }
    foreach ($Dir in @($StepDir, $Logs)) {
        if (Test-Path -LiteralPath $Dir) { Remove-Item -LiteralPath $Dir -Recurse -Force }
        [void][System.IO.Directory]::CreateDirectory($Dir)
    }
    $Origin = if ($Ref) { "commit $Ref" } else { "árvore de trabalho" }
    Write-Host "CI local: $($So -join ', ') ($Origin)"
    # Both read now: someone may go on editing while the first parts run.
    $Trees = @{ Windows = (Get-Tree "crlf"); Linux = (Get-Tree "lf") }
    if ($So -contains "front" -or $So -contains "windows") { Invoke-WindowsParts $Flow }
    foreach ($Name in @($Environment.Keys)) { [Environment]::SetEnvironmentVariable($Name, $Environment[$Name]) }
    if ($So -contains "linux" -or $So -contains "macos") { Invoke-WslParts $Flow }
    $Failed = Write-Report $Flow $Clock.Elapsed.TotalSeconds
} finally {
    foreach ($Name in @([Environment]::GetEnvironmentVariables().Keys)) {
        if (-not $Environment.Contains($Name)) { [Environment]::SetEnvironmentVariable($Name, $null) }
    }
    foreach ($Name in @($Environment.Keys)) { [Environment]::SetEnvironmentVariable($Name, $Environment[$Name]) }
    [Console]::OutputEncoding = $Encoding
    if ($Lock) { $Lock.Close() }
}
exit [int]($Failed -gt 0)
