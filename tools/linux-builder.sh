#!/usr/bin/env bash
# Start or stop the on-demand macOS Linux builder.
set -euo pipefail

flake="path:$(cd "$(dirname "$0")/.." && pwd)"
dir=~/.local/share/linux-builder
# Keep the raw VZ data disk separate from QEMU's identically named qcow2.
state="$dir/vz"
launcher="$state/run-builder"
label=org.frc581.spot-linux-builder

loaded() { launchctl list "$label" >/dev/null 2>&1; }
# Check the listener without connecting and waking the guest.
listening() { lsof -nP -a -c vzvm -iTCP:31022 -sTCP:LISTEN >/dev/null; }

stop() {
  if loaded; then
    launchctl remove "$label"
    while listening; do sleep 1; done
  fi
}

start() {
  local run_builder=$1 cert_file
  if lsof -nP -iTCP:31022 -sTCP:LISTEN >/dev/null; then
    echo "Port 31022 is in use; stop the existing builder before starting VZ." >&2
    exit 1
  fi
  echo "Preparing the VZ Linux builder." >&2
  cert_file=${NIX_SSL_CERT_FILE:-$(nix config show ssl-cert-file)}
  if [ ! -r "$cert_file" ] || [ ! -s "$cert_file" ]; then
    echo "The linux-builder VM needs a readable CA bundle; check Nix's ssl-cert-file setting." >&2
    exit 1
  fi
  # Installs the VM's SSH key with sudo on the first run.
  KEYS="$dir/keys" nix run "$flake#linux-builder.add-keys"
  install -d -m 700 "$state/vm"
  launchctl submit -l "$label" -o "$state/launcher.log" -e "$state/launcher.log" -- \
    /usr/bin/env "NIX_SSL_CERT_FILE=$cert_file" "TMPDIR=$state/vm" \
    "VZVM_STATE_DIR=$state" "KEYS=$dir/keys" "$run_builder/bin/run-builder"

  if listening; then return; fi
  echo "Waiting for the VZ Linux builder to listen on port 31022; see $state/launcher.log" >&2
  for _ in $(seq 180); do
    sleep 1
    if listening; then return; fi
  done
  echo "The VZ Linux builder didn't start; see $state/launcher.log" >&2
  return 1
}

if [ "${1:-start}" = stop ]; then
  stop
  exit
fi

if loaded && ! listening; then
  stop
fi

target=$(nix eval --raw "$flake#linux-builder.run-builder.outPath")
if [ ! -x "$target/bin/run-builder" ] && ! loaded; then
  # The configured Linux guest needs a running builder the first time it is built.
  bootstrap="$state/bootstrap-builder"
  mkdir -p "$state"
  nix build "$flake#linux-builder.bootstrap.run-builder" --out-link "$bootstrap"
  start "$bootstrap"
fi

if [ ! -x "$target/bin/run-builder" ] || [ "$(readlink "$launcher" || true)" != "$target" ]; then
  # Root the new launcher and guest closure before replacing the running VM.
  mkdir -p "$state"
  nix build "$flake#linux-builder.run-builder" --out-link "$launcher"
  stop
fi

if ! loaded; then
  start "$launcher"
fi
