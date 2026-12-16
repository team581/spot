# Changelog

## [2.0.1](https://github.com/team581/spot/compare/camera-preview-v2.0.0...camera-preview-v2.0.1) (2026-12-16)


### Dependencies

* The following workspace dependencies were updated
  * dependencies
    * @spot/camera-viewer bumped to 2.2.0

## [2.0.0](https://github.com/team581/spot/compare/camera-preview-v1.2.1...camera-preview-v2.0.0) (2026-12-14)


### ⚠ BREAKING CHANGES

* cameras.<name>.calibrations is no longer accepted. Move each camera's calibrations to devices.<serial>.calibrations, using the camera's serial, or to devices.<serial>.ports.<port>.calibrations when it has a port.

### Features

* key calibrations by device serial ([a75e43a](https://github.com/team581/spot/commit/a75e43a6259c92b51a932fba48133bbde54c1f3d))

## [1.2.1](https://github.com/team581/spot/compare/camera-preview-v1.2.0...camera-preview-v1.2.1) (2026-11-26)


### Bug Fixes

* **vscode-camera-preview:** allow newer VS Code versions ([97948c9](https://github.com/team581/spot/commit/97948c9d22f1005462765cd7d66a3a5c5598ce93))

## [1.2.0](https://github.com/team581/spot/compare/camera-preview-v1.1.0...camera-preview-v1.2.0) (2026-11-19)


### Features

* **camera-viewer:** draw cameras with their 3D model ([6fb0b5c](https://github.com/team581/spot/commit/6fb0b5c3cbf04f0e9e7144143c558f506e2aea2b))
* **vscode-camera-preview:** register spot.toml schema automatically ([6bec498](https://github.com/team581/spot/commit/6bec49807a4231d4747d8a1771c405f4e81c6809))


### Dependencies

* The following workspace dependencies were updated
  * dependencies
    * @spot/camera-viewer bumped to 2.1.0

## [1.1.0](https://github.com/team581/spot/compare/camera-preview-v1.0.1...camera-preview-v1.1.0) (2026-11-13)


### Features

* add Spot logo ([4976076](https://github.com/team581/spot/commit/4976076a79b48d5598ba252342c01a6d04c6a135))


### Dependencies

* The following workspace dependencies were updated
  * dependencies
    * @spot/camera-viewer bumped to 2.0.1

## [1.0.1](https://github.com/team581/spot/compare/camera-preview-v1.0.0...camera-preview-v1.0.1) (2026-11-13)


### Bug Fixes

* **vscode-camera-preview:** run release ([ef44a61](https://github.com/team581/spot/commit/ef44a61d1ce64036552c2027d4c10bc51a104e7b))

## [1.0.0](https://github.com/team581/spot/compare/camera-preview-v0.3.2...camera-preview-v1.0.0) (2026-11-13)


### ⚠ BREAKING CHANGES

* **vscode-camera-preview:** preview cameras from spot.toml

### Features

* **vscode-camera-preview:** preview cameras from spot.toml ([d997223](https://github.com/team581/spot/commit/d99722306561ce46b875ab7598d90965463978a5))


### Dependencies

* The following workspace dependencies were updated
  * dependencies
    * @spot/camera-viewer bumped to 2.0.0

## [0.3.2](https://github.com/team581/spot-2026/compare/camera-preview-v0.3.1...camera-preview-v0.3.2) (2026-11-10)


### Bug Fixes

* **vscode-camera-preview:** fix minimum VS Code version ([1dd3d17](https://github.com/team581/spot-2026/commit/1dd3d179a7204fcc37c8b81433e49f3195d96f17))

## [0.3.1](https://github.com/team581/spot-2026/compare/camera-preview-v0.3.0...camera-preview-v0.3.1) (2026-11-10)


### Dependencies

* The following workspace dependencies were updated
  * dependencies
    * @spot/camera-viewer bumped to 1.1.1

## [0.3.0](https://github.com/team581/spot-2026/compare/camera-preview-v0.2.0...camera-preview-v0.3.0) (2026-11-07)


### Features

* **camera-viewer:** render geometry with Three.js and add WASD navigation ([03fdb19](https://github.com/team581/spot-2026/commit/03fdb19a7e30bc06d460453be0e1b09b9f28a5e9))
* cleanup all documentation ([df29234](https://github.com/team581/spot-2026/commit/df29234a855ff08384e9bb48d4636336dae9a760))
* make robot code's spot-config.json the source of truth for Spot ([861a008](https://github.com/team581/spot-2026/commit/861a00895496ba14734d91d10edbb075ef90537a))


### Dependencies

* The following workspace dependencies were updated
  * dependencies
    * @spot/camera-viewer bumped to 1.1.0

## [0.2.0](https://github.com/team581/spot-2026/compare/camera-preview-v0.1.2...camera-preview-v0.2.0) (2026-11-04)


### Features

* **vscode-camera-preview:** publish to VS Code Marketplace ([845517b](https://github.com/team581/spot-2026/commit/845517bb9c96ae2e9e84335a9b5a6255cb3bed11))


### Dependencies

* The following workspace dependencies were updated
  * dependencies
    * @spot/camera-viewer bumped to 1.0.0
