#!/usr/bin/env bash
set -euo pipefail

case "$(uname -s)-$(uname -m)" in
    Linux-x86_64) ;;
    *)
        echo "Unsupported platform: $(uname -s) $(uname -m). Prebuilt binary is Linux x86_64 only." >&2
        exit 2
        ;;
esac

url="https://github.com/One4Shell/pi-skill-installer/releases/latest/download/pi-skill-installer-linux-x86_64"

tmp_dir="$(mktemp -d)"
trap 'rm -rf "$tmp_dir"' EXIT

curl -fsSL "$url" -o "$tmp_dir/pi-skill-installer"
chmod +x "$tmp_dir/pi-skill-installer"

# When this script is piped from curl, stdin is not the terminal.
# Reattach the TUI to the controlling terminal.
"$tmp_dir/pi-skill-installer" </dev/tty >/dev/tty
