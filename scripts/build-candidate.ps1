# Candidata a release no Windows. Nada é publicado.
#
# Em ordem:
#   1. Recusa rodar se as versões dos manifestos ou os motores de vendor\bin divergirem, se faltar
#      algo que o build baixaria por conta própria, ou se a chave de assinatura não estiver no lugar
#      (o arquivo da chave só é testado, nunca lido aqui).
#   2. Build limpo: sem o recurso local-preview, sem CARGO_PROFILE_RELEASE_*, sem outros ajustes do
#      Cargo, sem chave em variável e sem SOURCE_DATE_EPOCH vindos do ambiente; apaga build-web,
#      build-mobile e o crate do app em target\release.
#   3. Guarda a versão anterior de instalador\ em instalador\v<versão>\ e roda npm run
#      build:installer: compila, gera o instalador, assina e escreve o latest.json.
#   4. Confere o latest.json contra a chave pública que o app traz, a versão gravada no executável e
#      o marcador do instalador.
#   5. Grava SHA-256 e tamanhos em instalador\SHA256SUMS.txt.
#
# Uso: powershell -ExecutionPolicy Bypass -File scripts/build-candidate.ps1 [-CheckOnly]
#   -CheckOnly  só o passo 1 e a lista do que sairia do ambiente: não apaga nem compila nada.
# Não pede nada durante o build: a senha da chave, se houver, vem de TAURI_SIGNING_PRIVATE_KEY_PASSWORD
# (sem ela, assina com senha vazia e falha se a chave tiver senha).
# Chave em outro lugar: BOLADAO_UPDATER_KEY. Chave com senha: TAURI_SIGNING_PRIVATE_KEY_PASSWORD.

param([switch]$CheckOnly)

$ErrorActionPreference = "Stop"
$Magic = "BOLADAO_INSTALL!"

function Get-Tail {
    param([string]$Path, [int]$Count)
    $Stream = [System.IO.File]::OpenRead($Path)
    try {
        [void]$Stream.Seek(-$Count, [System.IO.SeekOrigin]::End)
        $Buffer = New-Object byte[] $Count
        [void]$Stream.Read($Buffer, 0, $Count)
        return [System.Text.Encoding]::ASCII.GetString($Buffer)
    } finally {
        $Stream.Close()
    }
}

$RepoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $RepoRoot

try {
    # 1. Recusas, antes de apagar ou compilar qualquer coisa.
    & node (Join-Path $PSScriptRoot "build-check-versions.mjs") --engines
    if ($LASTEXITCODE -ne 0) { throw "Candidata recusada: versões ou motores divergentes." }
    $Version = (Get-Content (Join-Path $RepoRoot "src-tauri\tauri.conf.json") -Raw | ConvertFrom-Json).version

    $KeyPath = if ($env:BOLADAO_UPDATER_KEY) { $env:BOLADAO_UPDATER_KEY } else { Join-Path $HOME ".boladao\updater.key" }
    if (-not (Test-Path -LiteralPath $KeyPath -PathType Leaf)) {
        throw "Candidata recusada: chave de assinatura ausente em $KeyPath. Sem ela o instalador não serve como atualização."
    }
    # Uma candidata não baixa nada sozinha: o build-installer.ps1 buscaria o bootstrapper e rodaria
    # npm install (que pode reescrever o package-lock.json).
    if (-not (Test-Path "vendor\bin\webview2\MicrosoftEdgeWebview2Setup.exe")) {
        throw "Candidata recusada: falta vendor\bin\webview2\MicrosoftEdgeWebview2Setup.exe. Rode scripts\fetch-binaries.ps1 antes."
    }
    if (-not (Test-Path "node_modules")) {
        throw "Candidata recusada: falta node_modules. Rode npm ci antes."
    }
    Write-Host "Pré-checagens OK: versão $Version, motores conferidos, chave presente." -ForegroundColor Green

    # 2. Ambiente e build limpos. Sai do ambiente o que mudaria o build ou a assinatura: ajustes do
    #    Cargo e o target dir de outra frente; uma chave em variável, que competiria com o arquivo
    #    da chave; e SOURCE_DATE_EPOCH, que atrasaria o horário do build que o atualizador usa para
    #    recusar pacotes mais antigos. A senha (TAURI_SIGNING_PRIVATE_KEY_PASSWORD) fica.
    $Overrides = @(
        "CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR", "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CARGO_BUILD_RUSTFLAGS",
        "TAURI_SIGNING_PRIVATE_KEY", "TAURI_SIGNING_PRIVATE_KEY_PATH", "SOURCE_DATE_EPOCH"
    )
    $Removed = @(Get-ChildItem Env: | Where-Object { $_.Name -like "CARGO_PROFILE_RELEASE_*" -or $Overrides -contains $_.Name } | ForEach-Object { $_.Name })
    if ($CheckOnly) {
        if ($Removed.Count) { Write-Host "Sairiam do ambiente do build: $($Removed -join ', ')" -ForegroundColor Yellow }
        return
    }
    foreach ($Name in $Removed) { Remove-Item "Env:$Name" }
    if ($Removed.Count) { Write-Host "Fora do ambiente deste build: $($Removed -join ', ')" -ForegroundColor Yellow }
    foreach ($Dir in @("build-web", "build-mobile")) {
        if (Test-Path $Dir) { Remove-Item -Recurse -Force $Dir }
    }
    # Só o crate do app: as dependências já compiladas continuam valendo.
    & cargo clean --release -p boladao --manifest-path src-tauri/Cargo.toml
    if ($LASTEXITCODE -ne 0) { throw "cargo clean falhou" }

    # 3. Guarda a versão publicada que está em instalador\ (a única cópia local; a pasta fica fora do
    #    Git) em instalador\v<versão>\, e só então compila, gera o instalador, assina e escreve o
    #    latest.json (sem --features local-preview).
    & node (Join-Path $PSScriptRoot "build-keep-previous.mjs") (Join-Path $RepoRoot "instalador") $Version
    if ($LASTEXITCODE -ne 0) { throw "Não foi possível guardar a versão anterior de instalador\." }
    & npm run build:installer
    if ($LASTEXITCODE -ne 0) { throw "npm run build:installer falhou" }

    # 4. Conferências.
    $Installer = "instalador\Boladao-Instalador.exe"
    $Manifest = "instalador\latest.json"
    $Built = "src-tauri\target\release\boladao.exe"
    foreach ($File in @($Installer, "$Installer.sig", $Manifest, $Built)) {
        if (-not (Test-Path $File)) { throw "$File não foi gerado." }
    }
    & node (Join-Path $PSScriptRoot "build-verify-update.mjs") $Manifest $Installer "Boladao-Instalador.exe"
    if ($LASTEXITCODE -ne 0) { throw "O latest.json não confere com a chave do app." }

    $ProductVersion = (Get-Item $Built).VersionInfo.ProductVersion
    if ($ProductVersion -notlike "$Version*") {
        throw "O executável diz $ProductVersion, mas a versão é $Version."
    }
    if ((Get-Tail $Installer 16) -ne $Magic) { throw "O instalador não termina com o marcador $Magic." }

    # O build-installer.ps1 grava dist\Boladao-novo.exe quando dist\Boladao.exe está aberto.
    $Portable = "dist\Boladao.exe"
    $BuiltHash = (Get-FileHash -Algorithm SHA256 $Built).Hash
    if (-not (Test-Path $Portable) -or (Get-FileHash -Algorithm SHA256 $Portable).Hash -ne $BuiltHash) {
        $Portable = "dist\Boladao-novo.exe"
    }
    if (-not (Test-Path $Portable) -or (Get-FileHash -Algorithm SHA256 $Portable).Hash -ne $BuiltHash) {
        throw "A versão portátil em dist\ não é o executável compilado."
    }
    if ((Get-Tail $Portable 16) -eq $Magic) { throw "A versão portátil não pode ter o marcador do instalador." }

    # 5. SHA-256 e tamanhos.
    $Lines = foreach ($File in @($Installer, "$Installer.sig", $Manifest, $Portable)) {
        $Hash = (Get-FileHash -Algorithm SHA256 $File).Hash.ToLower()
        "{0}  {1,11}  {2}" -f $Hash, (Get-Item $File).Length, (Split-Path -Leaf $File)
    }
    $Sums = Join-Path $RepoRoot "instalador\SHA256SUMS.txt"
    [System.IO.File]::WriteAllText($Sums, (($Lines -join "`n") + "`n"), (New-Object System.Text.UTF8Encoding($false)))

    Write-Host "`nCandidata $Version pronta. Nada foi publicado." -ForegroundColor Green
    $Lines | ForEach-Object { Write-Host "  $_" }
    Write-Host "  (sha256, bytes, arquivo) gravados em instalador\SHA256SUMS.txt"
    Write-Host "`nAntes do commit: git add … && npm run publish-check (recusa documentos internos e roteiros de QA)." -ForegroundColor Cyan
} finally {
    Pop-Location
}
