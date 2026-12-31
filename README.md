<div align="center">
  <img width="100%" src="https://capsule-render.vercel.app/api?type=rect&color=0d1117&height=130&section=header&text=pi-skill-installer&fontSize=56&fontColor=e6edf3&fontAlignY=42&desc=TUI+for+selecting+and+installing+Pi+skills&descAlignY=68&descSize=16&animation=fadeIn" alt="pi-skill-installer banner: TUI for selecting and installing Pi skills" />
</div>

<h1 align="center">pi-skill-installer</h1>

<p align="center">
  <img src="https://readme-typing-svg.demolab.com?font=Fira+Code&weight=600&size=22&pause=1000&color=38BDF8&center=true&vCenter=true&width=640&lines=Rust+TUI+for+Pi+skills+%26+extensions;Select+with+Space%2C+install+with+ENTER;catalog.toml+drives+the+whole+catalog" alt="Typing tagline: Rust TUI for Pi skills and extensions, select with Space, install with ENTER" />
</p>

<p align="center">
  <a href="https://github.com/One4Shell/pi-skill-installer/releases/latest"><img src="https://img.shields.io/github/v/release/One4Shell/pi-skill-installer?style=for-the-badge&logo=rust&logoColor=white" alt="Latest release" /></a>
  <img src="https://img.shields.io/github/stars/One4Shell/pi-skill-installer?style=for-the-badge&logo=github&logoColor=white" alt="GitHub stars" />
  <img src="https://img.shields.io/badge/Rust-Edition_2021-000?style=for-the-badge&logo=rust&logoColor=white&label=Rust" alt="Rust edition 2021" />
</p>

<p align="center">
  <img src="https://skillicons.dev/icons?i=rust,bash,github,linux&theme=light" alt="Tech stack: Rust, Bash, GitHub Actions, Linux" />
</p>

<p align="center">
  <a href="#quick-start">Quick start</a> ·
  <a href="#requirements">Requirements</a> ·
  <a href="#build-and-run">Build and run</a> ·
  <a href="#tui-controls">TUI controls</a> ·
  <a href="#configuring-the-catalog">Catalog</a> ·
  <a href="#outcomes">Outcomes</a>
</p>

---

Rust TUI to select multiple skills and extensions from a configurable list and install them in the current project with `ENTER`. The catalog lives in [`catalog.toml`](catalog.toml) at the project root and is embedded into the binary at compile time.

## Features

<table>
<tr>
<td>

### 🗂️ Tabbed catalog

Entries are grouped into category tabs. The first tab, `All`, shows the whole catalog; other tabs follow the order of first appearance in `catalog.toml`. Selection is global across tabs.

</td>
<td>

### ⚡ One-key installation

Pick entries with `Space` and install them all with `ENTER`. Commands are composed directly — no shell is ever used.

</td>
</tr>
<tr>
<td>

### 🛡️ Conflict handling

If an `npx-skill` already exists in `.pi/skills/<skill>` or `.agents/skills/<skill>`, the TUI offers **Skip**, **Overwrite** (with backup and restore), or **Abort**.

</td>
<td>

### 🚀 Zero-install launch

Run the latest prebuilt Linux binary straight from `curl` — nothing is installed permanently and Rust/Cargo are not required.

</td>
</tr>
</table>

## Quick start

From the root of the project where you want to install the resources, run:

```bash
curl -fsSL https://raw.githubusercontent.com/One4Shell/pi-skill-installer/main/run.sh | bash
```

The script downloads the latest prebuilt Linux x86_64 binary and the release `SHA256SUMS` into a temporary directory, verifies the binary checksum, attaches it to your terminal, and deletes everything when it exits. Nothing is installed permanently; only `curl`, a SHA-256 tool (`sha256sum`, `shasum` or `openssl`), and the runtime requirements below are needed.

Every release publishes `SHA256SUMS` next to the binaries. `run.sh` refuses to run if the checksum is missing or does not match.

## Requirements

- For the prebuilt Linux binary: `curl` and a Linux x86_64 system
- For building from source: stable Rust and Cargo
- `npx` in `PATH` for `npx-skill` entries
- `pi` in `PATH` for `pi-skill` and `extension` entries
- An interactive terminal (stdin and stdout must be TTYs)

## Build and run

```bash
cargo build --release
./target/release/pi-skill-installer
```

Run the binary from the root of the project where you want to install the resources. The program always uses project-local destinations:

- `npx skills add <repo> --skill <skill> --agent pi -y`
- `pi install --local <source>`

No shell is ever used to compose commands.

## TUI controls

| Key | Action |
|---|---|
| `↑`/`↓` or `j`/`k` | Move the cursor |
| `Tab`/`Shift-Tab` or `←`/`→` | Switch category tab |
| `Space` | Select or deselect the current resource |
| `ENTER` | Start installing the selected resources |
| `q`, `Esc`, or `Ctrl-C` | Quit without installing |

The cursor position is remembered for each tab, and selection remains valid when switching tabs. Each entry shows a type label: `[skill]` for `npx-skill`, `[pi skill]` for `pi-skill`, `[extension]` for `extension`.

If an `npx-skill` skill already exists in `.pi/skills/<skill>` or `.agents/skills/<skill>`, the TUI shows a conflict with three choices:

- **Skip**: do not install that entry
- **Overwrite**: move existing copies to a temporary backup, run the installation, and restore the backup if the command fails
- **Abort**: return to the selection without running any commands

`pi-skill` and `extension` entries have no preflight: any conflicts or updates are handled by `pi install --local`.

## Configuring the catalog

By default, entries live in [`catalog.toml`](catalog.toml) at the project root and the file is embedded in the binary at compile time: rebuild with `cargo build --release` after every change.

You can also point the binary at another catalog at runtime without rebuilding. Precedence is:

1. `--catalog <PATH>`
2. `PI_SKILL_CATALOG=<PATH>`
3. the embedded `catalog.toml`

To validate a catalog without opening the TUI:

```bash
cargo run -- --check-catalog
cargo run -- --check-catalog --catalog path/to/catalog.toml
```

`--check-catalog` prints errors on stderr and exits with code `2` when the catalog is invalid. Run `cargo run -- --help` for all options.

Each entry is an element of `[[entries]]` with `name`, `description`, `category`, and `kind`. `category` is a non-empty string (max 64 characters, no leading/trailing spaces or control characters); categories with the same text (case-sensitive) end up in the same tab. Additional required fields depend on `kind`:

| `kind` | Additional fields | Command |
|---|---|---|
| `npx-skill` | `repo`, `skill` | `npx skills add <repo> --skill <skill> --agent pi -y` |
| `pi-skill` | `source` | `pi install --local <source>` |
| `extension` | `source` | `pi install --local <source>` |

Example:

```toml
[[entries]]
name = "pdf-tools"
description = "Extracts text and tables from PDF files."
category = "documents"
kind = "npx-skill"
repo = "owner/repo"
skill = "pdf-tools"

[[entries]]
name = "pi-subagents"
description = "Delegated subagents for Pi."
category = "subagents"
kind = "pi-skill"
source = "npm:pi-subagents"

[[entries]]
name = "formatter"
description = "Formatting extension for Pi."
category = "development"
kind = "extension"
source = "npm:pi-formatter"
```

A file with no active entries (for example, only commented-out examples) is valid and shows an empty list. Unknown fields, fields not applicable to the kind, unknown `kind` values, and missing required fields make the catalog invalid. Names must use `[a-z0-9-]`, without leading/trailing or double `-`, and cannot be duplicated. `repo`, `source`, and `skill` cannot be empty or start with `-`. Validation runs at startup, and a TOML or schema error exits with code `2` before opening the TUI.

## Outcomes

At the end, the program prints a summary with succeeded, skipped, and failed entries. A failure does not stop subsequent installations.

- Exit code `0`: no failures (even with skipped entries)
- Exit code `1`: at least one installation failed
- Exit code `2`: invalid catalog or terminal error

After a successful installation, run `/reload` in Pi to load the new resources.

## Verification

```bash
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
cargo fmt --check
```

The CI workflow (`.github/workflows/ci.yml`) runs the same checks on every push and pull request, on Linux and Windows.

> [!NOTE]
> Pushes to `main` are built on Linux and Windows by the CI workflow and published as GitHub Releases with prebuilt binaries (`pi-skill-installer-linux-x86_64`, `pi-skill-installer-windows.exe`). macOS is not a supported build target.