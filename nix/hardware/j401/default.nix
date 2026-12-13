{ lib, pkgs, ... }:
{
  # jetpack-nixos explicitly supports extending its carrier-board enum.
  options.hardware.nvidia-jetpack.carrierBoard = lib.mkOption {
    type = lib.types.enum [ "seeed-robotics-j401" ];
  };

  config = {
    nixpkgs.hostPlatform = "aarch64-linux";
    nixpkgs.config.allowUnfree = true;
    nixpkgs.overlays = [
      (final: prev: {
        cudaPackages = final.cudaPackages_13_2;
        nvidia-jetpack = prev.nvidia-jetpack.overrideScope (
          _: previous: {
            # Firmware is provisioned by Seeed, not built from this NixOS generation.
            otaUtils = previous.otaUtils.override {
              expectedBiosVersion = "39.2.0-gcid-45755727";
            };
          }
        );
      })
    ];

    hardware.nvidia-jetpack = {
      enable = true;
      som = "orin-nano";
      carrierBoard = "seeed-robotics-j401";
      majorVersion = "7";
      super = true;
      # Spot requests CUDA explicitly; keep other packages on the binary cache.
      configureCuda = false;
      # Retain Seeed's board-specific QSPI firmware and pinmux configuration.
      firmware.autoUpdate = lib.mkForce false;
      flashScriptOverrides = {
        targetBoard = lib.mkForce null;
        configFileName = throw "J401 firmware flashing is not supported by this flake; use Seeed's Robotics J401 BSP.";
      };
    };

    # Loading this after mounting a USB root disconnects the onboard hub's devices.
    boot.initrd.kernelModules = [ "onboard_usb_hub" ];

    boot.kernelPatches = [
      {
        name = "uvcvideo-mjpeg-bandwidth-cap";
        patch = ./uvc-mjpeg-bandwidth-cap.patch;
      }
      {
        name = "tools-u128-types";
        patch = ./tools-u128-types.patch;
      }
    ];

    hardware.graphics.enable = true;
    # Preserve the firmware's J401 DTB, including its runtime memory/board fixups.
    hardware.deviceTree.name = lib.mkForce null;

    # These are the policies selected by Seeed's factory image on the 8GB module.
    services.nvfancontrol.enable = true;
    # Verify at build time that mode 2 is still MAXN_SUPER so a package update can't silently
    # renumber modes.
    services.nvpmodel.configFile =
      let
        conf = "${pkgs.nvidia-jetpack.l4t-nvpmodel}/etc/nvpmodel/nvpmodel_p3767_0003_super.conf";
      in
      pkgs.runCommand "nvpmodel_p3767_0003_super.conf" { } ''
        tr -d '\r' < "${conf}" | grep -Eq '^[[:space:]]*<[[:space:]]*POWER_MODEL[[:space:]]+ID=2[[:space:]]+NAME=MAXN_SUPER[[:space:]]*>[[:space:]]*$' || {
          echo "Mode 2 is no longer MAXN_SUPER in ${conf}" >&2
          exit 1
        }
        cp "${conf}" "$out"
      '';
    # The conf's default is mode 1 (25W). Mode 2 is MAXN_SUPER, which removes the power cap.
    services.nvpmodel.profileNumber = 2;
    systemd.services.nvpmodel = {
      before = [ "spot-vision.service" ];
      # jetpack-nixos sets Restart=on-failure, RestartMode=direct, and RestartSec=2s, which
      # outlasts systemd's default 10s/5 start limit and loops forever if nvpmodel fails.
      unitConfig = {
        StartLimitIntervalSec = 30;
        StartLimitBurst = 3;
      };
      serviceConfig.RemainAfterExit = true;
    };
    # Waking the GPU from engine-level power gating adds about half a millisecond to the
    # first kernel after each idle gap, which is every camera frame.
    services.udev.extraRules = ''
      ACTION=="bind", SUBSYSTEM=="platform", DRIVER=="gk20a", ATTR{elpg_enable}="0"
    '';
    # schedutil lowers the CPU clock while each frame waits on NVJPG and the GPU, which made
    # decoding and detection about 0.8 ms slower per frame, for no measurable power saving.
    boot.kernelParams = [ "cpufreq.default_governor=performance" ];

    # Match physical ports, not the shared driver or a per-device MAC address.
    systemd.network.links = {
      "10-spot-ethernet" = {
        matchConfig.Path = "platform-140a0000.pcie-pci-0008:01:00.0";
        linkConfig.Name = "spot0";
      };
      "10-spot-secondary-ethernet" = {
        matchConfig.Path = "platform-141e0000.pcie-pci-0007:01:00.0";
        linkConfig.Name = "spot1";
      };
    };
  };
}
