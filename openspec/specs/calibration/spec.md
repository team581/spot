# calibration Specification

## Purpose

Camera intrinsic calibration with a ChArUco board, run on the Jetson and guided from the dashboard, producing calibrations that end up in robot config.

## Requirements

### Requirement: On-device ChArUco calibration

Calibration SHALL run on the Jetson from the dashboard, using a ChArUco board, with live board detection.
Spot SHALL capture views automatically while capture is on, and SHALL score how well the views cover each area of the image.
An area SHALL count as covered only once it has several distinct views that vary in apparent size and tilt; sliding or rolling the board doesn't make a view distinct.

#### Scenario: Capturing views

- **WHEN** a session is capturing and the board has moved enough since the last captured view
- **THEN** Spot captures the view, unless nearly all of its corners are in areas already covered
- **AND** the dashboard shows captured corners in yellow, or green once their area is covered, along with overall coverage

#### Scenario: Improving coverage with a full session

- **WHEN** the session already holds 80 views and the board moves enough for another view
- **THEN** Spot tries replacing one retained view and keeps the change only if overall coverage increases
- **AND** a rejected replacement preserves the retained views and any existing solution

#### Scenario: Solving pauses capture

- **WHEN** a user solves
- **THEN** capture pauses, so new views don't discard the solution before it's applied

### Requirement: Solve quality gates

A solve SHALL require a minimum number of views, SHALL drop outlier views on its own, and SHALL be rejected when its RMS reprojection error exceeds a threshold.

#### Scenario: Too few views

- **WHEN** a user solves with fewer than the minimum number of views
- **THEN** the solve is refused

#### Scenario: High error

- **WHEN** the RMS error after dropping outliers is above the threshold
- **THEN** the calibration is rejected and the user is asked to capture more views

### Requirement: Five-coefficient distortion model

Calibrations SHALL use pinhole intrinsics with OpenCV's five-coefficient distortion model (`k1, k2, p1, p2, k3`).

#### Scenario: Calibration result

- **WHEN** a solve succeeds
- **THEN** it produces `fx`, `fy`, `cx`, `cy`, five distortion coefficients, and the RMS error

### Requirement: Configurable board with preview

The board geometry SHALL be configurable, and the dashboard SHALL preview the board for the entered geometry before it's saved.
The default board SHALL be the team's physical calibration board: 15 × 15 squares of 30 mm, with 22 mm markers from the `4x4_250` dictionary.

#### Scenario: No board saved

- **WHEN** a Jetson has no saved board
- **THEN** detection and the preview use the team's calibration board

#### Scenario: Checking settings against a board

- **WHEN** a user enters a board's square counts, sizes, and dictionary
- **THEN** the dashboard previews a board with that geometry, to compare with the physical board

#### Scenario: Board that can't exist

- **WHEN** a user saves a board with more markers than its dictionary has
- **THEN** the service rejects it and keeps the saved board, explaining which settings to check

#### Scenario: Measured square differs

- **WHEN** a user saves a measured square and marker size
- **THEN** detection uses the new geometry

### Requirement: Results become overrides

An applied calibration SHALL be stored as a dashboard override keyed by the camera's device serial and resolution, and also by USB port when the camera has a `port`, to be copied into the robot's `spot.toml`. A calibration SHALL follow its device when the device is assigned to another camera name.

#### Scenario: Applying a calibration

- **WHEN** a user applies a calibration for a camera at 1280x800
- **THEN** `devices.<serial>.calibrations."1280x800"` is overridden and the camera is no longer `uncalibrated` at that resolution

#### Scenario: Reassigning a calibrated device

- **WHEN** a calibrated device is assigned to another camera name
- **THEN** that camera uses the device's calibration
