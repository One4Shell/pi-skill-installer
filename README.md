# pi-skill-installer

Rust TUI to select multiple skills and extensions from a configurable list
and install them in the current project with `ENTER`.

## Run directly on Linux with curl

From the root of the project where you want to install the resources, run:

```bash
curl -fsSL https://raw.githubusercontent.com/One4Shell/pi-skill-installer/main/run.sh | bash
```

The script downloads the latest prebuilt Linux x86_64 binary into a temporary
directory, attaches it to your terminal, and deletes it when it exits. Nothing
is installed permanently and Rust/Cargo are not required; only `curl` and the
runtime requirements below are needed.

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

Run the binary from the root of the project where you want to install the
resources. The program always uses project-local destinations:

- `npx skills add <repo> --skill <skill> --agent pi -y`
- `pi install --local <source>`

If at least one installation succeeds, the program also creates
`./.pi/AGENTS.md` (when it does not already exist) containing the rule that all
Pi resources must remain in the current project's `.pi/` directory rather than
the user-level `~/.pi/`. Existing files, directories, or symlinks at that path
are left untouched. If creating the file fails, the program reports an error
and exits with code `1` while keeping the completed installations.

No shell is ever used to compose commands.

## TUI controls

- `↑`/`↓` or `j`/`k`: move the cursor
- `Tab`/`Shift-Tab` or `←`/`→`: switch category tab
- `Space`: select or deselect the current resource
- `ENTER`: start installing the selected resources
- `q`, `Esc` or `Ctrl-C`: quit without installing

The list is divided into tabs: the first one, `All`, shows the entire
catalog, followed by categories in order of first appearance in
`catalog.toml`. Selection is global and remains valid when switching tabs;
the cursor position is remembered for each tab.

Each entry shows a type label: `[skill]` for `npx-skill`,
`[pi skill]` for `pi-skill`, `[extension]` for `extension`.

If an `npx-skill` skill already exists in `.pi/skills/<skill>` or
`.agents/skills/<skill>`, the TUI shows a conflict with three choices:

- **Skip**: do not install that entry
- **Overwrite**: move existing copies to a temporary backup, run the
  installation, and restore the backup if the command fails
- **Abort**: return to the selection without running any commands

`pi-skill` and `extension` entries have no preflight: any conflicts or
updates are handled by `pi install --local`.

## Configuring the list

Entries live in `catalog.toml` at the project root. The file is embedded in
the binary at compile time: rebuild with `cargo build --release` after every
change.

Each entry is an element of `[[entries]]` with `name`, `description`,
`category`, and `kind`. `category` is a non-empty string (max 64 characters,
no leading/trailing spaces or control characters); categories with the same
text (case-sensitive) end up in the same tab. Additional required fields
depend on `kind`:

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

A file with no active entries (for example, only commented-out examples)
is valid and shows an empty list. Unknown fields, fields not applicable to
the kind, unknown `kind` values, and missing required fields make the
catalog invalid. Names must use `[a-z0-9-]`, without leading/trailing or
double `-`, and cannot be duplicated. `repo`, `source`, and `skill` cannot be
empty or start with `-`. Validation runs at startup, and a TOML or schema
error exits with code `2` before opening the TUI.

## Outcomes

At the end, the program prints a summary with succeeded, skipped, and failed
entries. A failure does not stop subsequent installations.

- Exit code `0`: no failures (even with skipped entries)
- Exit code `1`: at least one installation failed
- Exit code `2`: invalid catalog or terminal error

After a successful installation, run `/reload` in Pi to load the new
resources.

## Verification

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```
