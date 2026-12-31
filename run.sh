#!/usr/bin/env bash
set -euo pipefail

case "$(uname -s)-$(uname -m)" in
    Linux-x86_64) ;;
    *)
        echo "Unsupported platform: $(uname -s) $(uname -m). Prebuilt binary is Linux x86_64 only." >&2
        exit 2
        ;;
esac

base_url="https://github.com/One4Shell/pi-skill-installer/releases/latest/download"
asset="pi-skill-installer-linux-x86_64"
url="$base_url/$asset"

tmp_dir="$(mktemp -d)"
trap 'rm -rf "$tmp_dir"' EXIT

hash_file() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | awk '{print $1}'
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | awk '{print $1}'
    elif command -v openssl >/dev/null 2>&1; then
        openssl dgst -sha256 "$1" | awk '{print $NF}'
    else
        echo "No SHA-256 tool found (need sha256sum, shasum or openssl)." >&2
        return 1
    fi
}

curl -fsSL "$url" -o "$tmp_dir/$asset"
curl -fsSL "$base_url/SHA256SUMS" -o "$tmp_dir/SHA256SUMS"

expected="$(awk -v asset="$asset" '$2 == asset { print $1; exit }' "$tmp_dir/SHA256SUMS")"
if [ -z "$expected" ]; then
    echo "Checksum entry for $asset not found in SHA256SUMS." >&2
    exit 1
fi

actual="$(hash_file "$tmp_dir/$asset")"
if [ "$actual" != "$expected" ]; then
    echo "Checksum mismatch for $asset (expected $expected, got $actual)." >&2
    exit 1
fi

chmod +x "$tmp_dir/$asset"

# When this script is piped from curl, stdin is not the terminal.
# Reattach the TUI to the controlling terminal.
"$tmp_dir/$asset" </dev/tty >/dev/tty
