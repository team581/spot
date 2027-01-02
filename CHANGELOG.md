# Changelog

## [2026.4.0](https://github.com/team581/spot/compare/spot-v2026.3.0...spot-v2026.4.0) (2027-01-02)


### Features

* **dashboard:** calibrate camera mounts relative to a pinned camera ([653eae4](https://github.com/team581/spot/commit/653eae47827f2b440dfe370ac812aba987df14ea))
* replace MCAP and Foxglove with H.264 WPILOG recording and replay ([ee38701](https://github.com/team581/spot/commit/ee3870173f1c1a5196a50f58e554beb398c30191))
* **vision:** publish camera streams and field overlays for DogLog Studio ([6010d0f](https://github.com/team581/spot/commit/6010d0f4671bfb68f26b01842ceac093323473a8))


### Bug Fixes

* **deps:** update documentation dependencies ([#101](https://github.com/team581/spot/issues/101)) ([542a7b6](https://github.com/team581/spot/commit/542a7b61cf6f93e6156a1aad6aa74fb0129b8b43))
* **deps:** update documentation dependencies ([#99](https://github.com/team581/spot/issues/99)) ([e1ad4c9](https://github.com/team581/spot/commit/e1ad4c9060b4b149376d878bc90f48237619c8f3))

## [2026.3.0](https://github.com/team581/spot/compare/spot-v2026.2.0...spot-v2026.3.0) (2026-12-14)


### ⚠ BREAKING CHANGES

* cameras.<name>.calibrations is no longer accepted. Move each camera's calibrations to devices.<serial>.calibrations, using the camera's serial, or to devices.<serial>.ports.<port>.calibrations when it has a port.

### Features

* **dashboard:** allow typing camera tuning values ([32f7853](https://github.com/team581/spot/commit/32f78538a2d0ef5a2e4926ef155a58131ce3cbc5)), closes [#62](https://github.com/team581/spot/issues/62)
* **dashboard:** migrate from shadcn/ui to Astryx ([e3d2176](https://github.com/team581/spot/commit/e3d21763a991e925ce3de1ed9d972f90b76aaf1c))
* default SPOT_HOST to spot.local ([761aa41](https://github.com/team581/spot/commit/761aa41e64f2b402a6d3c01ae541e20bfaa62a7a))
* key calibrations by device serial ([a75e43a](https://github.com/team581/spot/commit/a75e43a6259c92b51a932fba48133bbde54c1f3d))
* **nix:** add IPv4 link-local addresses to Spot ([6260bcd](https://github.com/team581/spot/commit/6260bcd2846eaf0fe88f52d02c5638e7d1df389c))
* **nix:** boot the Jetson in MAXN_SUPER power mode ([#60](https://github.com/team581/spot/issues/60)) ([5ef3679](https://github.com/team581/spot/commit/5ef3679e01dbfc20affe231291463e0c3bd7bc6a))
* **nix:** upgrade to NixOS 26.11 ([c84593c](https://github.com/team581/spot/commit/c84593c48675b6ec33efc55cd4abeafeac040650))
* **vision:** explain cameras that outgrow their USB bandwidth ([5b7560f](https://github.com/team581/spot/commit/5b7560f7580021c90e82c2185b66f2665047e1c8))
* **vision:** record temperatures and power rails in recordings ([#84](https://github.com/team581/spot/issues/84)) ([e965c11](https://github.com/team581/spot/commit/e965c11cd9901158256c50675e15c1fa5339f6a9))


### Bug Fixes

* **dashboard:** align OpenAPI schema and harden config/calibration cache mutations ([#74](https://github.com/team581/spot/issues/74)) ([df106bb](https://github.com/team581/spot/commit/df106bb90b6f70c3fef035d78c945e76d8f64a93))
* **dashboard:** disable autofill for configuration fields ([b2efd78](https://github.com/team581/spot/commit/b2efd7875d73f1a7b414949ec04b95e5e5fefe55))
* **dashboard:** draw AprilTag outlines outside detected edges ([f7ca561](https://github.com/team581/spot/commit/f7ca561f30de2c2221bf3f5efab61821ed1ccea1))
* **dashboard:** enlarge calibration previews and guidance and unify page widths ([c0a69e3](https://github.com/team581/spot/commit/c0a69e3bd34e34a559ada6eed94b2ca075abb770))
* **dashboard:** fix Slider values, stale page state, and live/replay stream handling ([#75](https://github.com/team581/spot/issues/75)) ([337196a](https://github.com/team581/spot/commit/337196a18a2d23ea7318a700bcadb490ab8d82e0))
* **dashboard:** keep the sidebar build footer on one line ([cfce551](https://github.com/team581/spot/commit/cfce551689e4b6a987a223582d24d43fb53f2398))
* **dashboard:** move a device between camera names when reassigning it ([03a461e](https://github.com/team581/spot/commit/03a461e9558ffc266971ae3214d7bbd396a9787e))
* **dashboard:** rotate camera previews for quarter-turn mounts ([bbfd736](https://github.com/team581/spot/commit/bbfd73659c5e21d5eedbb12fe45dba8a943e058f))
* **dashboard:** show unassigned cameras on Cameras and System ([7a03175](https://github.com/team581/spot/commit/7a0317536a7243563f9616cc9ab525901e38cd12))
* **dashboard:** type-check Astryx props against React's types ([c594018](https://github.com/team581/spot/commit/c59401887f240e173202693b845872cd96b8bb18))
* **deps:** update documentation dependencies ([#53](https://github.com/team581/spot/issues/53)) ([440d1b3](https://github.com/team581/spot/commit/440d1b3a97f5adc2a11fff182e6e1e80d0f37abd))
* **deps:** update documentation dependencies ([#86](https://github.com/team581/spot/issues/86)) ([9e8457e](https://github.com/team581/spot/commit/9e8457e7b9e337d4783cf165e55e774b0db38702))
* **deps:** update documentation dependencies ([#94](https://github.com/team581/spot/issues/94)) ([300e474](https://github.com/team581/spot/commit/300e474bf1a90f8e108fe073a9f48c654e1c9548))
* **deps:** update vision dependencies ([#90](https://github.com/team581/spot/issues/90)) ([ace7e8c](https://github.com/team581/spot/commit/ace7e8cd94dd6d1f9c9416c98964b8f8ff780714))
* **java-client:** fail fast on invalid inputs and clear closed resources ([#77](https://github.com/team581/spot/issues/77)) ([49b0c3f](https://github.com/team581/spot/commit/49b0c3f647df6f6e6f42e633e43cf765c1c1a83d))
* **nix:** build the L4T kernel against NixOS 26.11 headers ([#79](https://github.com/team581/spot/issues/79)) ([bd7cdc1](https://github.com/team581/spot/commit/bd7cdc1ea6a733ea975dc94708017a0fdc9d5639))
* **nix:** configure the Spot cache in the daemon ([9a4d696](https://github.com/team581/spot/commit/9a4d69675bff70015b17f0c2c77badcf0d5500ac))
* **nix:** migrate deprecated Avahi options ([8ccaa48](https://github.com/team581/spot/commit/8ccaa48d581df3980bf8bdb33fbeeb65cd057ce6))
* **nix:** reclaim macOS Linux builder disk space during use ([e2b4201](https://github.com/team581/spot/commit/e2b420123adaecbb1bfd80282decd46cf0251b1a))
* **nix:** restore config schema generation in CI ([ebcf8e1](https://github.com/team581/spot/commit/ebcf8e1e5832129783e3d4901971c7e29ac9d0d7))
* **nix:** speed up Jetson link-up and add restart backoff ([#67](https://github.com/team581/spot/issues/67)) ([a69b901](https://github.com/team581/spot/commit/a69b901a18ab0f44ed4c4e02ca999b80508906c0))
* **nix:** update jetpack-nixos ([75fb771](https://github.com/team581/spot/commit/75fb771baaf4d504a00c25081ff56f6483370e6d))
* **nix:** use native SSH and the Linux build host for macOS Jetson deploys ([80449be](https://github.com/team581/spot/commit/80449be3a88989efb6c866be54af5508624ede37))
* **nix:** use the wrapped linker for x86_64 vision CI ([53813a9](https://github.com/team581/spot/commit/53813a961dd5e235e7707279967bc223d87ff1fd))
* **nix:** verify the Linux builder store at boot ([ecce4d7](https://github.com/team581/spot/commit/ecce4d7cc399eef1f85a858b78160130cc99ef4b))
* serve the dashboard and live views over IPv6 ([113ff93](https://github.com/team581/spot/commit/113ff9370ed1ac86686399ad3bb86f9d9dc00227))
* **vision:** check CUDA launches, drop hot-path blob allocations, and align specs ([#72](https://github.com/team581/spot/issues/72)) ([0464827](https://github.com/team581/spot/commit/0464827afccb11073efa00e156b7a8431b8da728))
* **vision:** guard ChArUco board overflow, PNG errors, and post-outlier view count ([#73](https://github.com/team581/spot/issues/73)) ([46badc6](https://github.com/team581/spot/commit/46badc606ea8430a3c44bd1089254d0125d468d6))
* **vision:** harden MCAP recording shutdown, streaming merge, rotation, and disk pruning ([#71](https://github.com/team581/spot/issues/71)) ([fdb9cbe](https://github.com/team581/spot/commit/fdb9cbe1663efea11d0716b1c9fc548ad361acf6))
* **vision:** harden V4L2/SWYFT camera recovery, controls, and serial validation ([#69](https://github.com/team581/spot/issues/69)) ([97377a4](https://github.com/team581/spot/commit/97377a420f19d6e94b5da71377a18a0a5a0bc671))
* **vision:** keep improving calibration coverage after 80 views ([42a2745](https://github.com/team581/spot/commit/42a2745c62ec86cd86533056663a9de73a0e2837))
* **vision:** shorten the live WebSocket queue to cut dashboard lag ([#63](https://github.com/team581/spot/issues/63)) ([bb818e3](https://github.com/team581/spot/commit/bb818e35a881eef9b77d2a79f3e6ce1b9b00d411))
* **vision:** sort camera devices numerically ([35cc98e](https://github.com/team581/spot/commit/35cc98ef0b5800ec1b09bcef48d77be6f4bc4035))
* **vision:** validate config floats, override arrays, and spot.toml schema ([#70](https://github.com/team581/spot/issues/70)) ([d9e158c](https://github.com/team581/spot/commit/d9e158c92460c739e4ab79170832c96cf3410420))
* **vision:** weight AprilTag corners by projected edge length ([8f46e7b](https://github.com/team581/spot/commit/8f46e7b1f8ca958913110180cd03cb9b19822979))

## [2026.2.0](https://github.com/team581/spot/compare/spot-v2026.1.0...spot-v2026.2.0) (2026-11-26)


### Features

* **dashboard:** preview cameras before assigning serial ([f55a5da](https://github.com/team581/spot/commit/f55a5daf1fa57687ecf5288343ee8b4719b52332))


### Bug Fixes

* **deps:** update dashboard dependencies ([#52](https://github.com/team581/spot/issues/52)) ([0d022b6](https://github.com/team581/spot/commit/0d022b661ed85a7bb230dd59e022592e3c85ac3f))
* **nix:** cap J401 USB MJPEG bandwidth reservations ([41270eb](https://github.com/team581/spot/commit/41270eb9eb1ee6fc1325408ea7d7fee648013399))
* **nix:** keep the Linux builder CA bundle available ([40ee25e](https://github.com/team581/spot/commit/40ee25e53859bd5607358672621a1f9c38367bf3))
* **vision:** keep up with four 120 FPS cameras ([9074cec](https://github.com/team581/spot/commit/9074cec7a9889fe22e89e16524fc63920c90e36a))

## [2026.1.0](https://github.com/team581/spot/compare/spot-v2026.0.0...spot-v2026.1.0) (2026-11-20)


### Features

* **vision:** improve AprilTag corpus scoring ([70dd640](https://github.com/team581/spot/commit/70dd6403ed077bd9b57b6518a3192b28b7b1ba0b))

## 2026.0.0 (2026-11-19)


### Features

* publish Spot releases with Release Please ([ca1f9e5](https://github.com/team581/spot/commit/ca1f9e58073f46ae849b228e043d2af772d71da8))
* show the release version on stable release builds ([a7c0f5b](https://github.com/team581/spot/commit/a7c0f5b702b7b21600be02e632653973d82d2781))
