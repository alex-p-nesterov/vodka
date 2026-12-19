# Windows release build

The repository has a dedicated GitHub Actions workflow for producing the Windows x64 release packages: [`.github/workflows/windows-build.yml`](../../.github/workflows/windows-build.yml).

## Automated build

The **Windows release build** workflow:

- Runs on pushes to `0.7.7/steamcontroller/rc.2` and `0.7.7/steamcontroller/rc.3` when files under `apps/`, `crates/`, `launcher/`, `shaders/`, `scripts/` or `linux/`, the Cargo manifests/lockfile, the Rust toolchain file, or the workflow itself change. The workflow currently does **not** have a `main` push trigger; use `workflow_dispatch` for a build from `main` until that trigger is added.
- Can also be started manually with **Actions → Windows release build → Run workflow** (`workflow_dispatch`).
- Uses the `windows-2025` runner, Node.js 24, pnpm 11.21.0, Rust from `rust-toolchain.toml`, NSIS and the pinned release DXC.
- Downloads DXC through `scripts/ci-dxc.ps1`. The helper verifies the SHA-512 digest of the pinned Microsoft Windows SDK NuGet package before extracting the compiler and its runtime DLLs.
- Runs `scripts/build-release.ps1` to build both executables and create the portable archive and installer.
- Uploads the release files as a GitHub Actions artifact named `vodka-windows-x64-<commit-sha>`. Artifacts are retained for 14 days.

A successful workflow run is not a published GitHub Release. To retrieve the build, open the successful run and download its artifact from the **Artifacts** section.

On 2026-12-18, all three workflows were manually dispatched against the current `main` HEAD `e937cedb334911071ca933e26c8bb299beb0d050` and passed:

- [Windows Checks](https://github.com/alex-p-nesterov/vodka/actions/runs/50343785432) — success.
- [Linux Checks](https://github.com/alex-p-nesterov/vodka/actions/runs/50343832873) — success (`launcher` and `native-launcher`).
- [Windows release build](https://github.com/alex-p-nesterov/vodka/actions/runs/50343931239) — success, including packaging and artifact upload.

The uploaded artifact is `vodka-windows-x64-e937cedb334911071ca933e26c8bb299beb0d050` (41,470,189 bytes; SHA-256 `a6314af58de1ed85a49e7bd30829a81b8bbc415a14dba0ea797265e58ac8f1c8`). It is available until 2027-01-01. The workflow still has no automatic `main` push trigger; this successful build was started with `workflow_dispatch`.

## Build locally on Windows

Use a clean checkout. The packaging script rejects dirty worktrees by default and checks that both executables were built from the current commit with the same build ID.

Install the prerequisites:

- Rust toolchain specified by `rust-toolchain.toml` and the Windows MSVC build tools.
- Node.js 24 and pnpm 11.21.0.
- NSIS (`makensis.exe`).
- The pinned DXC supplied by `scripts/ci-dxc.ps1`, or a compatible DXC available through `DXC`/PATH.

From the repository root in PowerShell:

```powershell
npm install --global pnpm@11.21.0
choco install nsis --yes --no-progress

# The helper uses RUNNER_TEMP; use the local Windows temp directory outside Actions.
$env:RUNNER_TEMP = $env:TEMP
$dxc = & .\scripts\ci-dxc.ps1
if ($LASTEXITCODE -ne 0) { throw 'DXC installation failed.' }
$env:DXC = $dxc

$env:MAKENSIS = Join-Path ${env:ProgramFiles(x86)} 'NSIS\makensis.exe'
if (-not (Test-Path -LiteralPath $env:MAKENSIS -PathType Leaf)) {
    throw 'NSIS makensis.exe was not found.'
}

.\scripts\build-release.ps1
```

The script builds `vodka.exe`, builds the Tauri launcher (`vodka-launcher.exe`), builds the launcher's web UI, validates the executable build IDs and packaged ZIP contents, then creates the installer and SHA-256 manifest.

## Output files

The build writes these files under `dist/`:

| File | Purpose |
| --- | --- |
| `vodka-win64.zip` | Portable Windows x64 package. |
| `VODKA-Setup.exe` | NSIS per-user installer. |
| `SHA256SUMS.txt` | SHA-256 checksums for the generated release packages. |

Keep the checksum manifest beside the files. Verify a downloaded package before running or extracting it:

```powershell
Get-FileHash -Algorithm SHA256 .\VODKA-Setup.exe
Get-FileHash -Algorithm SHA256 .\vodka-win64.zip
```

Compare each hash with the corresponding entry in `SHA256SUMS.txt`.

For a portable-only local package, use `./scripts/build-release.ps1 -SkipInstaller`; this also removes any previous installer from `dist/`. See the script help (`Get-Help .\scripts\build-release.ps1 -Detailed`) for options such as a separate Cargo target directory and Linux packaging.
