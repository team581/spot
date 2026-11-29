#!/usr/bin/env bash
# Start or stop the macOS linux-builder VM in the background.
set -euo pipefail

flake="path:$(cd "$(dirname "$0")/.." && pwd)"
dir=~/.local/share/linux-builder
mkdir -p "$dir"
cd "$dir"

running() { nc -z 127.0.0.1 31022 2>/dev/null; }

action=${1:-start}
case "$action" in
start | stop) ;;
*)
  echo "Usage: $0 [start|stop]" >&2
  exit 2
  ;;
esac

if [ "$action" = stop ]; then
  if running; then
    printf 'system_powerdown\n' | nc -U -w 1 monitor.sock >/dev/null || true
    for _ in $(seq 30); do
      if ! running; then exit 0; fi
      sleep 1
    done
    echo "The linux-builder VM did not stop cleanly; see $dir/console.log" >&2
    exit 1
  fi
  exit 0
fi

pid=""
if ! running; then
  cert_file=${NIX_SSL_CERT_FILE:-$(nix config show ssl-cert-file)}
  if [ ! -r "$cert_file" ] || [ ! -s "$cert_file" ]; then
    echo "The linux-builder VM needs a readable CA bundle; check Nix's ssl-cert-file setting." >&2
    exit 1
  fi
  rm -f "$dir/monitor.sock"
  # Installs the VM's SSH key with sudo on the first run.
  nix run "$flake#linux-builder.add-keys"
  echo "Starting the linux-builder VM; its console log is $dir/console.log"
  # The VM mounts its CA bundle from this directory for its entire lifetime.
  (
    umask 077
    mkdir -p "$dir/vm"
  )
  NIX_SSL_CERT_FILE="$cert_file" TMPDIR="$dir/vm" USE_TMPDIR=1 \
    QEMU_OPTS="-monitor unix:$dir/monitor.sock,server,nowait" \
    nohup nix run "$flake#linux-builder.run-builder" >console.log 2>&1 </dev/null &
  pid=$!
fi

for _ in $(seq 180); do
  if [ -n "$(ssh-keyscan -T 1 -p 31022 127.0.0.1 2>/dev/null)" ]; then exit 0; fi
  if [ -n "$pid" ] && ! kill -0 "$pid" 2>/dev/null; then break; fi
  sleep 1
done
echo "The linux-builder VM didn't start; see $dir/console.log" >&2
exit 1
