# Builds the no_std afk.exe with no C runtime, the same command the private build tool runs.
# Needs the nightly toolchain: rustup toolchain install nightly --component rust-src
# The flags cannot live in .cargo/config.toml: they would also apply to `cargo test`, whose test binary needs the C runtime.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$env:RUSTFLAGS = @(
  '-Z unstable-options', '-Z location-detail=none', '-Z fmt-debug=none', '-C panic=immediate-abort',
  '-C link-arg=/NODEFAULTLIB', '-C link-arg=/ENTRY:mainCRTStartup', '-C link-arg=/SUBSYSTEM:CONSOLE',
  '-C link-arg=/OPT:REF', '-C link-arg=/OPT:ICF=10', '-C link-arg=/INCREMENTAL:NO', '-C link-arg=/DEBUG:NONE',
  '-C link-arg=/FILEALIGN:512', '-C link-arg=/MERGE:.rdata=.text', '-C link-arg=/MANIFEST:NO'
) -join ' '
cargo +nightly build --release --locked --target x86_64-pc-windows-msvc `
  -Z build-std=core,alloc -Z build-std-features=compiler-builtins-mem,optimize_for_size
if ($LASTEXITCODE) { exit $LASTEXITCODE }
Write-Host "target\x86_64-pc-windows-msvc\release\mcf-afk.exe"
