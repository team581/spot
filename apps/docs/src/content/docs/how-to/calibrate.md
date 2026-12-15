---
title: Calibrate a camera
description: Calibrate a camera with a ChArUco board from the dashboard.
---

Calibrate each camera once per resolution, and again after changing its lens or focus.

1. On **Calibration**, enter your board's square counts, measured square and marker sizes, and dictionary.
   Check that the preview matches your board, then choose **Save board**.
2. Choose the camera.
   Check that the mode shown next to it is the one it will run in.
3. Choose **Start calibrating**.
4. Move the board slowly in front of the camera at varied distances and tilts.
   Spot captures a view each time the board has moved enough and shows part of the image that needs more views.
   Captured corners show as yellow dots, which turn green once their area has views at enough distances and tilts.
   Keep going until most dots are green, including near the image's edges and corners, where distortion is strongest.
   At 80 views, Spot keeps the count steady and replaces older views when coverage improves.
   If coverage stalls, tilt the board or change its distance in a yellow area.
5. Choose **Solve**. This pauses capture.
   - **Calibration ready**: choose **Apply**.
   - **Calibration error is too high**: choose **Resume capture**, capture more sharp views, and solve again.
     Spot drops outlier views once on its own, so a few bad captures are fine.
6. [Copy the change into `spot.toml`](../save-dashboard-changes/).

## Align camera mounts

Start with your CAD mounts and calibrate each lens at its operating resolution.
Use the field or a stationary rig whose tag IDs, positions, orientations, and tag size match Spot's active layout.
The cameras can see different tags.

1. Open **Calibration** and choose **Mounts**. Pin the camera whose configured mount you trust most.
   Any error in that mount carries over to the others.
2. Keep the robot still and choose **Capture for 3 seconds**. Aim for several nearby tags per camera.
   Spot needs at least 10 poses per camera. If poses are unstable, improve the view and capture again.
3. In **Proposed**, compare each solid mount with its translucent current position and dashed sight lines.
   Choose **Current** to see the original mounts alone.
   Drag to orbit, scroll to zoom, or turn off **Live feeds** to see the camera bodies more clearly.
   The preview shows all proposed corrections. The checkboxes control which ones you save.
   Compare the proposed positions in meters and angles in degrees with your CAD values.
   If a correction looks surprising, repeat from another location before applying it.
4. Select the cameras to update and choose **Apply selected mounts**.
   Check that their robot estimates line up in the field view, then [save the overrides to robot code](../save-dashboard-changes/).
