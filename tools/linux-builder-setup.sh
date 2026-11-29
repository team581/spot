#!/usr/bin/env bash
# Configure Nix on macOS to send Linux builds to the VM started by `mise run linux-builder`.
set -euo pipefail

# The fixed SSH host key that nixpkgs bakes into darwin.linux-builder.
host_key=$(cut -d ' ' -f 2- "$(dirname "$0")/linux-builder-known-hosts" | base64 | tr -d '\n')
if [ -z "$host_key" ]; then
  echo "Failed to read the linux-builder SSH host key." >&2
  exit 1
fi

sudo mkdir -p /etc/ssh/ssh_config.d
sudo tee /etc/ssh/ssh_config.d/100-linux-builder.conf >/dev/null <<'EOF'
Host linux-builder
  Hostname localhost
  HostKeyAlias linux-builder
  Port 31022
EOF

# Determinate Nix overwrites nix.conf, so its custom settings go in nix.custom.conf.
conf=/etc/nix/nix.custom.conf
[ -e "$conf" ] || conf=/etc/nix/nix.conf
if ! grep -q 'builder@linux-builder' "$conf"; then
  sudo tee -a "$conf" >/dev/null <<EOF
builders = ssh-ng://builder@linux-builder aarch64-linux /etc/nix/builder_ed25519 4 1 benchmark,big-parallel - $host_key
builders-use-substitutes = true
EOF
fi
# Nix ignores the flake's binary cache for users it doesn't trust, so add it for everyone.
if ! grep -q 'nix.spot.frc581.com' "$conf"; then
  sudo tee -a "$conf" >/dev/null <<'EOF'
extra-substituters = https://nix.spot.frc581.com
extra-trusted-public-keys = nix.spot.frc581.com-1:mmw20K4h4s91M+Ukc1ZuOB2Su3L5AhfaSFDcU+TTQ4E=
EOF
fi

if [ -d /etc/determinate ]; then
  # Determinate's Native Linux Builder can't build jetpack-nixos, so keep it from taking jobs.
  config=/etc/determinate/config.json
  if [ ! -e "$config" ]; then
    echo '{"builder":{"state":"disabled"}}' | sudo tee "$config" >/dev/null
  elif ! sudo plutil -replace builder.state -string disabled "$config" 2>/dev/null; then
    sudo plutil -insert builder -json '{"state":"disabled"}' "$config"
  fi
  sudo launchctl kickstart -k system/systems.determinate.nix-daemon
else
  sudo launchctl kickstart -k system/org.nixos.nix-daemon
fi
