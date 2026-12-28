{
  description = "Team 581 Spot vision appliance";

  nixConfig = {
    # pnpm2nix has one nested attribute lookup per lockfile line, which
    # Determinate Nix 3.24.3 and later count toward the evaluation limit.
    max-call-depth = 20000;
  };

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";
    pnpm2nix = {
      url = "github:mnixry/pnpm2nix-pure";
      flake = false;
    };
    jetpack = {
      url = "github:anduril/jetpack-nixos";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    disko = {
      url = "github:nix-community/disko";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    crane.url = "github:ipetkov/crane";
  };

  outputs =
    inputs@{
      self,
      nixpkgs,
      jetpack,
      disko,
      ...
    }:
    let
      inherit (nixpkgs) lib;
      forSystems = lib.genAttrs [
        "aarch64-linux"
        "x86_64-linux"
        "aarch64-darwin"
      ];
      packageFor = pkgs: import ./nix/packages.nix { inherit inputs pkgs; };
      host = self.nixosConfigurations.spot;
      installerFor =
        system: target:
        lib.nixosSystem {
          modules = [
            "${nixpkgs}/nixos/modules/installer/cd-dvd/installation-cd-minimal.nix"
            jetpack.nixosModules.default
            self.nixosModules.j401
            ./nix/hosts/spot/maintenance.nix
            (
              { pkgs, ... }:
              {
                nixpkgs.buildPlatform = system;
                hardware.enableAllHardware = lib.mkForce false;
                # The installer only runs on Spot's board, which needs only the host's firmware.
                hardware.enableRedistributableFirmware = false;
                # Install the bundled system without general-purpose installer payloads.
                boot.supportedFilesystems.zfs = lib.mkForce false;
                system.installer.channel.enable = false;
                documentation.nixos.enable = lib.mkForce false;
                isoImage.storeContents = [ target.config.system.build.toplevel ];
                environment.systemPackages = [
                  (pkgs.writeShellApplication {
                    name = "spot-install";
                    runtimeInputs = [
                      pkgs.nixos-install
                      target.config.system.build.destroyFormatMount
                    ];
                    text = ''
                      disko-destroy-format-mount
                      nixos-install --system ${target.config.system.build.toplevel} \
                        --no-channel-copy --no-root-passwd --option substituters ""
                      read -rp "Spot is installed. Remove the USB drive and press Enter to reboot."
                      reboot
                    '';
                  })
                ];
                # Start the installer on the consoles the ISO logs in to automatically: the screen and the
                # serial console.
                environment.loginShellInit = ''
                  case "$(tty)" in
                    /dev/tty1 | /dev/ttyTCU0)
                      sudo spot-install || echo "Spot wasn't installed. Run 'sudo spot-install' to try again."
                      ;;
                  esac
                '';
              }
            )
          ];
        };
    in
    {
      nixosModules.spot = import ./nix/module.nix;
      nixosModules.j401 = import ./nix/hardware/j401;
      nixosConfigurations.spot = lib.nixosSystem {
        specialArgs = { inherit packageFor; };
        modules = [
          jetpack.nixosModules.default
          disko.nixosModules.disko
          self.nixosModules.spot
          ./nix/hosts/spot/configuration.nix
          {
            system.configurationRevision = self.rev or self.dirtyRev or null;
            services.spot-vision.revision = self.shortRev or self.dirtyShortRev or null;
            services.spot-vision.commitTime = self.lastModified or null;
          }
        ];
      };
      packages = forSystems (
        system:
        let
          pkgs = if system == "aarch64-linux" then host.pkgs else import nixpkgs { inherit system; };
          packages = packageFor pkgs;
          # Keep the stock guest available from cache to build the configured guest on a new Mac.
          bootstrapBuilder = pkgs.darwin.linux-builder-vz.override {
            modules = [
              {
                virtualisation = {
                  cores = 8;
                  darwin-builder = {
                    memorySize = 16 * 1024;
                    diskSize = 40 * 1024;
                  };
                };
              }
            ];
          };
        in
        {
          default = packages.spot;
          spot-vision = packages.spot;
          opencv = packages.opencv;
          web = packages.web;
          jetson-deploy = pkgs.writeShellApplication {
            name = "jetson-deploy";
            runtimeInputs = [
              pkgs.nixos-rebuild-ng
              pkgs.coreutils
            ]
            ++ lib.optional (!pkgs.stdenv.hostPlatform.isDarwin) pkgs.openssh;
            text = ''
              key=$(mktemp)
              trap 'rm -f "$key"' EXIT
              install -m 0600 ${./nix/maintenance_ed25519} "$key"
              export NIX_SSHOPTS="-i $key -o IdentitiesOnly=yes"
              host="team581@''${SPOT_HOST:-spot.local}"
              if [ "$#" -eq 0 ]; then set -- test; fi
              ${lib.optionalString pkgs.stdenv.hostPlatform.isDarwin ''
                # Use macOS SSH for local network access.
                export PATH="/usr/bin:$PATH"
                # Keep Linux build dependencies in the VM and copy the result directly to Spot.
                NIX_SSHOPTS+=" -i $HOME/.local/share/linux-builder/keys/builder_ed25519 -o GlobalKnownHostsFile=${./tools/linux-builder-known-hosts}"
                set -- "$@" --build-host builder@linux-builder
              ''}
              nixos-rebuild "$@" --flake "$PWD#spot" --target-host "$host" --sudo
            '';
          };
        }
        // lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
          installer = (installerFor system host).config.system.build.isoImage;
          # Only the release workflow builds this, from a release tag.
          release-installer =
            (installerFor system (
              host.extendModules { modules = [ { services.spot-vision.release = true; } ]; }
            )).config.system.build.isoImage;
        }
        // lib.optionalAttrs pkgs.stdenv.hostPlatform.isDarwin {
          # Remote builder VM for building the Linux outputs on macOS.
          linux-builder =
            (bootstrapBuilder.override (previous: {
              modules = previous.modules ++ [
                (
                  { config, ... }:
                  {
                    # The store database persists when the VM's read-only store image changes.
                    systemd.services.register-nix-paths.serviceConfig.ExecStartPost =
                      "-${lib.getExe' config.nix.package.out "nix-store"} --store local --verify";
                    # Reclaim disk space before the on-demand VM shuts down after ten idle minutes.
                    services.fstrim.interval = "*:0/5";
                    systemd.timers.fstrim.timerConfig = {
                      AccuracySec = "1s";
                      RandomizedDelaySec = "0";
                    };
                    nix.settings = {
                      extra-substituters = [ "https://nix.spot.frc581.com" ];
                      extra-trusted-public-keys = [
                        "nix.spot.frc581.com-1:mmw20K4h4s91M+Ukc1ZuOB2Su3L5AhfaSFDcU+TTQ4E="
                      ];
                    };
                  }
                )
              ];
            })).overrideAttrs
              (previous: {
                passthru = previous.passthru // {
                  bootstrap = bootstrapBuilder;
                };
              });
        }
      );
      devShells = lib.genAttrs [ "aarch64-linux" "x86_64-linux" ] (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
        in
        {
          # Link CI's Cargo builds against the same glibc used by OpenCV.
          vision = pkgs.mkShell {
            nativeBuildInputs = [
              pkgs.pkg-config
              pkgs.rustPlatform.bindgenHook
            ];
            buildInputs = [
              self.packages.${system}.opencv
              pkgs.x264
            ];
            # On x86_64, Rust's bundled LLD bypasses the Nix linker wrapper that adds runtime library paths.
            CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS = "-C linker-features=-lld";
          };
        }
      );
      apps = forSystems (system: {
        deploy = {
          type = "app";
          program = "${self.packages.${system}.jetson-deploy}/bin/jetson-deploy";
          meta.description = "Build and test or switch Spot's NixOS generation";
        };
      });
      formatter = forSystems (system: nixpkgs.legacyPackages.${system}.nixfmt);
      checks = forSystems (system: {
        application = self.packages.${system}.spot-vision;
      });
    };
}
