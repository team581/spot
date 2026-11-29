# apriltag-detection Specification

## Purpose

Finding AprilTags in camera frames, and how quickly Spot turns frames into pose estimates on the Jetson Orin.

## Requirements

### Requirement: tag36h11 only

Spot SHALL detect tag36h11 tags only.

#### Scenario: Other tag family

- **WHEN** a frame contains a tag from another family
- **THEN** no detection is reported for it

### Requirement: Jetson hardware acceleration

Spot SHALL decode MJPEG frames to grayscale on the CPU in parallel (avoiding contention on the Jetson's shared NVJPG engine) and run dense per-pixel tag detection stages on the Jetson Orin GPU, instead of doing that work on the CPU alone.

#### Scenario: Running on the Jetson

- **WHEN** Spot processes camera frames on a Jetson Orin
- **THEN** MJPEG frames are decoded on the CPU and dense per-pixel detection runs on the Jetson's GPU

### Requirement: Estimate latency

With four cameras streaming at the same time, Spot SHALL publish each estimate no more than 20 ms after its frame's capture time, and SHOULD do so in under 5 ms.

#### Scenario: Four cameras at full rate

- **WHEN** four cameras stream at `1280x800@120` and all see tags
- **THEN** each estimate is published within 20 ms of its frame's capture time, and typically within 5 ms

### Requirement: Distortion-aware detection

When a camera has a calibration for its resolution, detection SHALL account for its lens distortion.

#### Scenario: Tag near the image edge

- **WHEN** a calibrated camera sees a tag near the edge of the image
- **THEN** the tag's corners are located with the lens distortion taken into account

### Requirement: Measurable detector changes

`spot-vision corpus` SHALL score detection accuracy and speed on labelled frames.
It SHALL match detections one-to-one by ID and convex-quad intersection over union of at least 0.5, matching complete labels before partial ones.
Recall and the share of tags with all four corners within one pixel SHALL use all complete labels, including misses, as the denominator.
Detections matched to partial labels SHALL count neither as hits nor as unmatched detections.

#### Scenario: Evaluating a detector change

- **WHEN** a developer runs `spot-vision corpus`
- **THEN** it reports recall, precision, unmatched and ignored detection counts, corner accuracy, and detection timing for the labelled frames
