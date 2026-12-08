# Publica una versión de Mixer en GitHub Releases (blazzito/mixer).
#
#   .\scripts\release.ps1
#
# Antes: subir la versión en src-tauri/tauri.conf.json, src-tauri/Cargo.toml
# y package.json (las tres iguales), escribir su sección "## <versión>" en
# CHANGELOG.md (español) y CHANGELOG.en.md (inglés), hacer commit y push a
# main. Las notas del release son las dos secciones (las mismas que muestra
# la app según el idioma); -Notes las reemplaza.
#
# Compila el instalador firmado con la clave de %USERPROFILE%\.tauri\mixer.key
# (nunca entra en git), genera latest.json (lo que lee "Buscar
# actualizaciones…") y crea el release v<versión> en el commit actual.
param(
    [string]$Notes = ""
)
$ErrorActionPreference = "Stop"
$repo = "blazzito/mixer"
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    $key = Join-Path $env:USERPROFILE ".tauri\mixer.key"
    if (-not (Test-Path $key)) { throw "No está la clave de firma en $key" }

    # --- Versión: igual en los tres archivos -----------------------------------
    $version = (Get-Content "src-tauri\tauri.conf.json" -Raw | ConvertFrom-Json).version
    $cargoVersion = (Select-String -Path "src-tauri\Cargo.toml" -Pattern '^version = "(.+)"' |
        Select-Object -First 1).Matches[0].Groups[1].Value
    $npmVersion = (Get-Content "package.json" -Raw | ConvertFrom-Json).version
    if ($cargoVersion -ne $version -or $npmVersion -ne $version) {
        throw "Las versiones no coinciden: tauri.conf.json $version, Cargo.toml $cargoVersion, package.json $npmVersion"
    }
    $tag = "v$version"

    # --- Notas: la sección "## <versión>" de CHANGELOG.md y CHANGELOG.en.md ----
    function Get-Section([string]$file) {
        $path = Join-Path $root $file
        if (-not (Test-Path $path)) { return "" }
        $lines = [System.IO.File]::ReadAllLines($path, [System.Text.Encoding]::UTF8)
        $section = New-Object System.Collections.Generic.List[string]
        $inside = $false
        foreach ($line in $lines) {
            if ($line -match '^##\s+(.+?)\s*$') {
                if ($inside) { break }
                $inside = ($Matches[1] -eq $version)
                continue
            }
            if ($inside) { $section.Add($line) }
        }
        return ($section -join "`n").Trim()
    }
    if (-not $Notes) {
        $es = Get-Section "CHANGELOG.md"
        $en = Get-Section "CHANGELOG.en.md"
        if (-not $es) { throw "CHANGELOG.md no tiene notas para la versión $version (## $version)." }
        if (-not $en) { throw "CHANGELOG.en.md no tiene notas para la versión $version (## $version)." }
        # Las dos: español y, debajo, inglés.
        $Notes = "$es`n`n---`n`n$en"
    }

    # --- El release sale del commit que ya está en GitHub -----------------------
    if (git status --porcelain) { throw "Hay cambios sin commit." }
    git fetch --quiet origin
    if ($LASTEXITCODE -ne 0) { throw "No se pudo consultar GitHub (git fetch)." }
    $head = (git rev-parse HEAD).Trim()
    $remote = (git rev-parse origin/main).Trim()
    if ($head -ne $remote) { throw "HEAD ($head) no es origin/main ($remote): haz push o actualiza primero." }

    # --- Token de blazzito solo mientras corre el script --------------------------
    $token = (gh auth token -u blazzito)
    if ($LASTEXITCODE -ne 0 -or -not $token) { throw "No hay sesión de gh para blazzito (gh auth login)." }
    $env:GH_TOKEN = $token.Trim()

    # gh escribe en stderr si el release no existe: con "Stop", PowerShell 5.1
    # lo convertiría en excepción, así que aquí se relaja.
    $ErrorActionPreference = "Continue"
    gh release view $tag --repo $repo 2>&1 | Out-Null
    $exists = ($LASTEXITCODE -eq 0)
    $ErrorActionPreference = "Stop"
    if ($exists) { throw "El release $tag ya existe." }

    # --- Compilar y firmar (la clave no tiene contraseña) --------------------
    $env:TAURI_SIGNING_PRIVATE_KEY = $key
    Write-Host "Si pide la contraseña de la clave, presiona Enter (no tiene)." -ForegroundColor Yellow
    npm run tauri build
    if ($LASTEXITCODE -ne 0) { throw "Falló la compilación." }

    $bundle = Join-Path $root "src-tauri\target\release\bundle\nsis"
    $setupName = "Mixer_${version}_x64-setup.exe"
    $setup = Join-Path $bundle $setupName
    $sig = "$setup.sig"
    if (-not (Test-Path $sig)) { throw "No se generó la firma $sig" }

    $latest = [ordered]@{
        version   = $version
        notes     = $Notes
        pub_date  = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ", [cultureinfo]::InvariantCulture)
        platforms = [ordered]@{
            "windows-x86_64" = [ordered]@{
                signature = (Get-Content $sig -Raw).Trim()
                url       = "https://github.com/$repo/releases/download/$tag/$setupName"
            }
        }
    }
    $latestPath = Join-Path $bundle "latest.json"
    # UTF-8 sin BOM (el actualizador lee JSON estricto).
    [System.IO.File]::WriteAllText($latestPath, ($latest | ConvertTo-Json -Depth 5), (New-Object System.Text.UTF8Encoding $false))

    # Las notas van en un archivo: PowerShell 5.1 parte los argumentos con
    # comillas dobles al pasarlos a un programa externo.
    $notesPath = Join-Path $bundle "release-notes.md"
    [System.IO.File]::WriteAllText($notesPath, $Notes, (New-Object System.Text.UTF8Encoding $false))
    gh release create $tag $setup $latestPath --repo $repo --target $head --title "Mixer $version" --notes-file $notesPath
    if ($LASTEXITCODE -ne 0) { throw "No se pudo crear el release." }
    Write-Host "Publicado: https://github.com/$repo/releases/tag/$tag"
}
finally {
    Remove-Item env:GH_TOKEN, env:TAURI_SIGNING_PRIVATE_KEY -ErrorAction SilentlyContinue
    Pop-Location
}
