# dashboard Specification

## Purpose

The web dashboard served by Spot, which covers everything needed to bring up, tune, and review Spot without other tools.

## Requirements

### Requirement: Complete bring-up

The dashboard SHALL cover camera assignment, tuning, calibration, mount checks, config, network settings, system health, recording review, and docs, so bring-up needs no other tools.
The dashboard SHALL opt out of browser and supported password manager autofill for camera names and serials, network settings, calibration board dimensions, and the TOML paste field.

#### Scenario: New robot

- **WHEN** a team sets up Spot on a new robot
- **THEN** every step from assigning cameras to checking mounts is done on the dashboard

### Requirement: Camera views

The dashboard SHALL show a camera grid with tag overlays, and a 3D field view showing field tags, each camera's robot estimate, the camera on that robot, lines to its tags, and the camera's latest image in front of it, undistorted and placed with its calibration or, without one, the intrinsics Spot assumes for uncalibrated cameras.
Live and replay camera images SHALL outline detected tags with a two-pixel stroke outside the detected edges, regardless of display scale.

#### Scenario: Camera mounted sideways or upside down

- **WHEN** the mount roll is 90°, 180°, 270°, or an equivalent angle
- **THEN** the camera grid, camera detail, and replay previews rotate the image and tag outlines clockwise by that angle while keeping tag IDs upright
- **AND** sideways previews swap width and height to show the full frame

#### Scenario: Other mount angles

- **WHEN** the mount roll is not a multiple of 90°
- **THEN** the previews show the original orientation

#### Scenario: Checking a mount

- **WHEN** several cameras see tags
- **THEN** the field view draws each camera's robot estimate so mismatched mounts stand out

#### Scenario: Seeing what a camera sees

- **WHEN** a camera is streaming
- **THEN** the field view shows its image in its view frustum, live or in a replay

#### Scenario: Connecting an unassigned camera

- **WHEN** Spot discovers a connected camera without an assignment
- **THEN** Cameras lists it above the configured feeds with preview and assignment controls
- **AND** System lists it as Unassigned without reporting stream metrics
- **AND** both lists update without a reload when it disconnects or is assigned

#### Scenario: Previewing an unassigned camera

- **WHEN** a user selects **Preview** for a connected, unassigned device on the Cameras page
- **THEN** the dashboard shows its live feed without an assignment, an override, or a robot code deploy
- **AND** the feed stops when the user closes the preview, the device disconnects, or the device is assigned

### Requirement: Relative mount calibration

The Calibration page SHALL let users pin one streaming, lens-calibrated camera at its configured mount and estimate other calibrated mounts from fresh robot poses in the same AprilTag layout.
It SHALL show current and proposed translations and rotations before saving only selected mounts as overrides.

#### Scenario: Cameras face different tags

- **WHEN** a stationary robot's cameras see different AprilTags in the active layout
- **THEN** the dashboard expresses each observed camera pose in the pinned camera's estimated robot frame
- **AND** applying a correction leaves the pinned mount, unselected cameras, and unrelated settings unchanged

#### Scenario: Previewing corrections

- **WHEN** a capture produces proposed mounts
- **THEN** users can switch between current and proposed camera positions in the same robot-relative 3D view without saving changes
- **AND** the proposed view overlays the current mounts as translucent cameras with dashed sight lines, without duplicating labels or images
- **AND** the pinned camera and cameras without proposals stay fixed and appear only once
- **AND** users can show or hide live feeds projected from the displayed mounts

#### Scenario: Insufficient or unstable observations

- **WHEN** the pinned camera lacks enough stable observations during capture
- **THEN** no corrections are offered
- **AND** with a stable reference, each other camera lacking stable observations is individually excluded

### Requirement: Camera tuning

The dashboard SHALL let users assign connected devices to camera names, and set each camera's mode, exposure, and gain while watching its live view and detections table.
The camera name field SHALL suggest names from the camera configuration.
For supported exposure and gain controls, the dashboard SHALL offer both a slider and an exact number field that respects the camera's range and step.

#### Scenario: Adding a camera

- **WHEN** a user assigns a newly plugged-in device to a name and adjusts its exposure
- **THEN** both changes are saved as overrides

#### Scenario: Fixing swapped cameras

- **WHEN** devices are assigned to `left` and `right` backwards, and a user assigns the `left` device to `right`
- **THEN** the two names trade devices in one save, and each keeps its other settings

#### Scenario: Assigning a device to a new name

- **WHEN** a user assigns an assigned device to a name the config doesn't have
- **THEN** its camera is renamed, keeping its settings

#### Scenario: Entering an exact camera setting

- **WHEN** a user changes an exposure or gain value by typing and presses Enter or leaves the field
- **THEN** a valid value is saved as an override, and an invalid value is flagged without changing the setting

### Requirement: Setting SWYFT camera serials

The Devices page SHALL let users write a new serial, 1 to 48 letters and digits, to a SWYFT camera's flash. Spot SHALL pause any camera capturing from that device while writing, and SHALL change only the camera's USB config block. Spot MUST refuse camera revisions whose controller or flash it hasn't been verified on.

#### Scenario: Giving a camera a unique serial

- **WHEN** a user sets a SWYFT camera's serial to `FRONT` and replugs it
- **THEN** the camera enumerates with serial `FRONT`, and its old assignment no longer matches until it's assigned again

### Requirement: Config page

The Config page SHALL list overrides next to robot code's values, offer the merged config as copyable TOML, and accept pasted TOML to replace the config as overrides.

#### Scenario: Saving changes to robot code

- **WHEN** a user copies the merged config into `spot.toml` and deploys robot code
- **THEN** Spot deletes the overrides that robot code's config now matches

### Requirement: Network and system pages

The dashboard SHALL let users change team number, DHCP or static addressing, and the NT server override, and SHALL show CPU, GPU, temperature, and per-camera FPS.
Every page SHALL show the release version of stable release builds, or for other builds the Git commit Spot was built from, and that commit's date, and SHALL mark builds with uncommitted changes, except while the sidebar is collapsed.

#### Scenario: Checking what's deployed

- **WHEN** a user wants to know which build a Jetson is running
- **THEN** the dashboard shows its release version or commit, linked to GitHub, and the commit's date

#### Scenario: Overheating

- **WHEN** the Jetson is running hot
- **THEN** the System page shows its temperature

### Requirement: Recordings page

The dashboard SHALL list recordings for WPILOG download and replay them in the browser with the 3D field view and camera images with tag overlays.

#### Scenario: Reviewing a match

- **WHEN** a user replays a match recording
- **THEN** the field view shows each camera's estimates next to its images

### Requirement: Embedded docs

The dashboard SHALL embed the Astro docs site.

#### Scenario: No internet at an event

- **WHEN** a user opens the docs from the dashboard without internet access
- **THEN** the docs load from the Jetson

### Requirement: Overrides warning

The dashboard SHALL warn on every dashboard page while any overrides are active. The embedded docs pane shows only the docs.

#### Scenario: Unsaved tuning

- **WHEN** a user changed exposure on the dashboard and hasn't copied it into robot code
- **THEN** the dashboard shows an overrides warning
