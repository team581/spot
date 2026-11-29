---
title: Update or roll back a Jetson
description: Deploy a new Spot build to an installed Jetson, and undo it.
---

These commands run from a checkout of this repository on a laptop with Nix (on macOS, `mise run jetson:deploy` starts the `linux-builder` VM automatically).
They reach Spot at its always-present maintenance IP `10.5.81.11`; set `SPOT_HOST` to use another address.

```mermaid
stateDiagram-v2
  old: Old build running and boot default
  testing: New build running, old build boot default
  switched: New build running and boot default
  old --> testing: deploy test
  testing --> old: reboot or undo
  testing --> switched: deploy switch
  switched --> old: rollback
```

## Deploy a new build

1. Commit or `git add` new files.
   Nix ignores untracked files.
2. Build the new system and start it on the Jetson without making it the boot default:

   ```sh
   mise run jetson:deploy
   ```

3. Check that the dashboard's sidebar shows the commit you deployed, and that Spot reports `ready` with every camera streaming, on the dashboard or with:

   ```sh
   curl -fsS http://10.5.81.11:5800/api/status
   ```

4. Make it the boot default, without changing the checkout in between:

   ```sh
   mise run jetson:deploy switch
   ```

## Undo a test deploy

Reboot the Jetson, or restore the boot default without rebooting:

```sh
mise run jetson:ssh -- sudo /nix/var/nix/profiles/system/bin/switch-to-configuration test
```

## Undo a switch

```sh
mise run jetson:ssh -- sudo nixos-rebuild switch --rollback
```

If SSH doesn't work, pick an older generation from the Jetson's boot menu.

Rolling back doesn't restore Spot's saved state in `/var/lib/spot-vision` (cached robot inputs, overrides, and Jetson settings).
Back up that directory before deploying if a new build might change its state format:

```sh
mise run jetson:ssh -- sudo tar -C /var/lib -cf - spot-vision > spot-vision-backup.tar
```

## Read the service logs

```sh
mise run jetson:ssh -- sudo journalctl -u spot-vision -b
```
