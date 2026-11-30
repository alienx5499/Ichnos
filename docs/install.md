# Installing ichnos

Three ways to get the `ichnos` binary: a prebuilt archive from GitHub Releases (no Rust needed), `cargo install`, or a build from source.

## From GitHub Releases

Each release has one archive per platform and a `SHA256SUMS` file:

| Platform | Archive |
|----------|---------|
| Linux x86_64 | `ichnos-<version>-x86_64-unknown-linux-gnu.tar.gz` |
| Linux arm64 | `ichnos-<version>-aarch64-unknown-linux-gnu.tar.gz` |
| macOS Intel | `ichnos-<version>-x86_64-apple-darwin.tar.gz` |
| macOS Apple silicon | `ichnos-<version>-aarch64-apple-darwin.tar.gz` |
| Windows x86_64 | `ichnos-<version>-x86_64-pc-windows-msvc.zip` |

Each archive holds one folder, `ichnos-<version>-<target>/`, with the binary, `LICENSE` and `README.md`. The Linux binaries need glibc 2.35 or newer (Ubuntu 22.04, Debian 12, RHEL 10 or later).

In the commands below, set `REPO` to the repository that publishes the releases and `VERSION` to the release you want.

### macOS and Linux

```sh
REPO=alienx5499/Ichnos
VERSION=0.1.0
case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) TARGET=x86_64-unknown-linux-gnu ;;
  Linux-aarch64) TARGET=aarch64-unknown-linux-gnu ;;
  Darwin-x86_64) TARGET=x86_64-apple-darwin ;;
  Darwin-arm64) TARGET=aarch64-apple-darwin ;;
esac
NAME="ichnos-$VERSION-$TARGET"
curl -fsSLO "https://github.com/$REPO/releases/download/v$VERSION/$NAME.tar.gz"
curl -fsSLO "https://github.com/$REPO/releases/download/v$VERSION/SHA256SUMS"
```

Check the archive against `SHA256SUMS` before you unpack it. On Linux:

```sh
sha256sum --check --ignore-missing SHA256SUMS
```

On macOS:

```sh
grep " $NAME.tar.gz\$" SHA256SUMS | shasum -a 256 -c -
```

Both print `OK` for the archive. Then unpack it and put the binary on your `PATH`:

```sh
tar -xzf "$NAME.tar.gz"
sudo install -m 755 "$NAME/ichnos" /usr/local/bin/ichnos
ichnos --version
```

Without `sudo`, copy it to `~/.local/bin` (or any folder on your `PATH`) instead. A file downloaded with `curl` carries no macOS quarantine flag; if you downloaded the archive in a browser and macOS blocks the binary, run `xattr -d com.apple.quarantine "$NAME/ichnos"`.

### Windows (PowerShell)

```powershell
$Repo = "alienx5499/Ichnos"
$Version = "0.1.0"
$Name = "ichnos-$Version-x86_64-pc-windows-msvc"
Invoke-WebRequest "https://github.com/$Repo/releases/download/v$Version/$Name.zip" -OutFile "$Name.zip"
Invoke-WebRequest "https://github.com/$Repo/releases/download/v$Version/SHA256SUMS" -OutFile SHA256SUMS

$Expected = ((Select-String -Path SHA256SUMS -Pattern " $Name.zip$").Line -split '\s+')[0]
$Actual = (Get-FileHash "$Name.zip" -Algorithm SHA256).Hash.ToLower()
if ($Actual -ne $Expected) { throw "checksum mismatch for $Name.zip" }

Expand-Archive "$Name.zip" -DestinationPath .
& ".\$Name\ichnos.exe" --version
```

Move `ichnos.exe` to a folder on your `PATH` to run it as `ichnos`.

## With cargo

Once the crates are on crates.io, any machine with a stable Rust toolchain (1.75 or newer) can install the binary:

```sh
cargo install ichnos-cli
```

This installs `ichnos` into `~/.cargo/bin`. To build without the terminal UI:

```sh
cargo install ichnos-cli --no-default-features
```

## From source

```sh
git clone https://github.com/alienx5499/Ichnos
cd Ichnos
cargo install --locked --path crates/ichnos-cli
```

`--locked` builds with the exact dependency versions in `Cargo.lock`, the same ones CI tests.
