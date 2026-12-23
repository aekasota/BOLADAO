$ErrorActionPreference = "Stop"

function Assert-MicrosoftSignature {
    param([string]$Path)
    # Authenticode válido e assinado pela Microsoft; qualquer outra coisa não entra no instalador.
    $sig = Get-AuthenticodeSignature -FilePath $Path
    $subject = if ($sig.SignerCertificate) { $sig.SignerCertificate.Subject } else { "" }
    if ($sig.Status -ne "Valid" -or $subject -notmatch "O=Microsoft Corporation") {
        throw "Assinatura inválida em $Path (status: $($sig.Status); assinante: $subject). O arquivo não pode ir para o instalador."
    }
}

$RepoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $RepoRoot

try {
    # As cinco fontes de versão precisam bater: um latest.json acima da versão do binário
    # faz o atualizador reinstalar o mesmo build em loop.
    & node (Join-Path $PSScriptRoot "build-check-versions.mjs")
    if ($LASTEXITCODE -ne 0) { throw "Versões diferentes entre package.json, package-lock.json, Cargo.toml, Cargo.lock e tauri.conf.json" }
    $Version = (Get-Content (Join-Path $RepoRoot "src-tauri\tauri.conf.json") -Raw | ConvertFrom-Json).version

    if (-not (Test-Path "vendor\bin\ytdlp\yt-dlp.exe") -or
        -not (Test-Path "vendor\bin\deno\deno.exe") -or
        -not (Test-Path "vendor\bin\ffmpeg\ffmpeg.exe")) {
        Write-Host "Binários em vendor\bin\ ausentes. Executando fetch-binaries.ps1..." -ForegroundColor Cyan
        & powershell -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot "fetch-binaries.ps1")
    }

    $Wv2Exe = "vendor\bin\webview2\MicrosoftEdgeWebview2Setup.exe"
    if (-not (Test-Path $Wv2Exe)) {
        Write-Host "Baixando bootstrapper oficial do Microsoft Edge WebView2..." -ForegroundColor Cyan
        New-Item -ItemType Directory -Force -Path "vendor\bin\webview2" | Out-Null
        $Wv2Download = "vendor\bin\webview2\MicrosoftEdgeWebview2Setup.download.exe"
        Invoke-WebRequest -Uri "https://go.microsoft.com/fwlink/p/?LinkId=2124703" -OutFile $Wv2Download
        try {
            Assert-MicrosoftSignature $Wv2Download
        } catch {
            Remove-Item -Force $Wv2Download
            throw
        }
        Move-Item -Force $Wv2Download $Wv2Exe
    }
    # O bootstrapper vai embutido no instalador: confere a assinatura a cada build.
    Assert-MicrosoftSignature $Wv2Exe

    if (-not (Test-Path "node_modules")) {
        Write-Host "Instalando dependências do frontend (npm install)..." -ForegroundColor Cyan
        & npm install
        if ($LASTEXITCODE -ne 0) { throw "npm install falhou" }
    }

    Write-Host "Compilando Boladão e gerando Instalador Op-Art nativo (Windows x64)..." -ForegroundColor Cyan
    & npx tauri build --no-bundle
    if ($LASTEXITCODE -ne 0) { throw "tauri build --no-bundle falhou" }

    $BuiltExe = Join-Path $RepoRoot "src-tauri\target\release\boladao.exe"
    if (-not (Test-Path $BuiltExe)) {
        throw "Executável compilado não encontrado em $BuiltExe"
    }

    # 1. Atualiza o executável portátil em dist\Boladao.exe
    $DistDir = Join-Path $RepoRoot "dist"
    New-Item -ItemType Directory -Force -Path $DistDir | Out-Null
    $FinalPortable = Join-Path $DistDir "Boladao.exe"
    try {
        Copy-Item -Force -Path $BuiltExe -Destination $FinalPortable -ErrorAction Stop
    } catch {
        Copy-Item -Force -Path $BuiltExe -Destination (Join-Path $DistDir "Boladao-novo.exe")
    }

    # 2. Gera o instalador Op-Art nativo em instalador\Boladao-Instalador.exe (com marcador de 16 bytes BOLADAO_INSTALL!)
    $InstallerDir = Join-Path $RepoRoot "instalador"
    New-Item -ItemType Directory -Force -Path $InstallerDir | Out-Null
    $FinalInstaller = Join-Path $InstallerDir "Boladao-Instalador.exe"
    Copy-Item -Force -Path $BuiltExe -Destination $FinalInstaller

    $MagicBytes = [System.Text.Encoding]::ASCII.GetBytes("BOLADAO_INSTALL!")
    $Stream = [System.IO.File]::Open($FinalInstaller, [System.IO.FileMode]::Append, [System.IO.FileAccess]::Write)
    try {
        $Stream.Write($MagicBytes, 0, $MagicBytes.Length)
    } finally {
        $Stream.Close()
    }

    # 3. Assina o instalador para a atualização automática e gera o latest.json da release.
    #    A chave privada fica fora do repositório (padrão: %USERPROFILE%\.boladao\updater.key).
    $KeyPath = if ($env:BOLADAO_UPDATER_KEY) { $env:BOLADAO_UPDATER_KEY } else { Join-Path $HOME ".boladao\updater.key" }
    $Manifest = Join-Path $InstallerDir "latest.json"
    if (Test-Path $KeyPath) {
        $env:CI = "true"
        if (-not $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD) { $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = "" }
        & npx tauri signer sign -f $KeyPath $FinalInstaller | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "Falha ao assinar o instalador para a atualização automática" }

        $Signature = (Get-Content "$FinalInstaller.sig" -Raw).Trim()
        $Json = [ordered]@{
            version   = $Version
            notes     = "https://github.com/aekasota/BOLADAO/releases/tag/v$Version"
            pub_date  = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
            url       = "https://github.com/aekasota/BOLADAO/releases/download/v$Version/Boladao-Instalador.exe"
            signature = $Signature
        } | ConvertTo-Json
        # UTF-8 sem BOM: o leitor de JSON do app não aceita BOM.
        [System.IO.File]::WriteAllText($Manifest, $Json, (New-Object System.Text.UTF8Encoding($false)))
    } else {
        Remove-Item $Manifest, "$FinalInstaller.sig" -ErrorAction SilentlyContinue
        Write-Host "`nAviso: chave de atualização não encontrada em $KeyPath." -ForegroundColor Yellow
        Write-Host "O instalador foi gerado, mas sem assinatura não serve como atualização automática." -ForegroundColor Yellow
    }

    $SizeMb = [Math]::Round((Get-Item $FinalInstaller).Length / 1MB, 2)
    Write-Host "`nInstalador Op-Art e versão portátil criados com sucesso!" -ForegroundColor Green
    Write-Host "  Instalador : $FinalInstaller ($SizeMb MB)"
    Write-Host "  Portátil   : $FinalPortable"
    if (Test-Path $Manifest) {
        Write-Host "  Atualização: $Manifest (suba junto com o instalador na release v$Version)"
    }
} finally {
    Pop-Location
}
