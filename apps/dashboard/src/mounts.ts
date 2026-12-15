import { Euler, MathUtils, Matrix4, Quaternion, Vector3 } from 'three';
import type { CameraConfig } from './api';
import type { Candidate } from './detections';

type Mount = NonNullable<CameraConfig['mount']>;
const { degToRad, radToDeg } = MathUtils;
const round = (value: number) => Number(value.toFixed(5));

function rotation({ roll = 0, pitch = 0, yaw = 0 }: Mount) {
	return new Quaternion().setFromEuler(new Euler(degToRad(roll), degToRad(pitch), degToRad(yaw), 'ZYX'));
}

function position({ x = 0, y = 0, z = 0 }: Mount) {
	return new Vector3(x, y, z);
}

// The robot is stationary. Average rotations on the sphere so headings near ±180° stay together.
export function stationaryPose(samples: Candidate[]) {
	if (samples.length < 10) {
		return 'Need at least 10 poses';
	}
	const center = new Vector3();
	const orientation = new Quaternion();
	for (const [i, sample] of samples.entries()) {
		center.lerp(position(sample), 1 / (i + 1));
		orientation.slerp(rotation(sample), 1 / (i + 1));
	}
	if (
		samples.some(
			(sample) => position(sample).distanceTo(center) > 0.05 || orientation.angleTo(rotation(sample)) > degToRad(2),
		)
	) {
		return 'Unstable poses';
	}
	return new Matrix4().makeRotationFromQuaternion(orientation).setPosition(center);
}

// Keep small adjustments near the configured angle, e.g. 181° instead of -179°.
function nearestAngle(radians: number, current = 0) {
	const degrees = radToDeg(radians);
	return round(degrees + 360 * Math.round((current - degrees) / 360));
}

export function correctedMount(pinnedRobot: Matrix4, targetRobot: Matrix4, mount: Mount) {
	// Recover the observed field-to-camera transform, then express it in the pinned robot frame.
	const camera = new Matrix4().makeRotationFromQuaternion(rotation(mount)).setPosition(position(mount));
	const corrected = pinnedRobot.clone().invert().multiply(targetRobot).multiply(camera);
	const offset = new Vector3().setFromMatrixPosition(corrected);
	const angles = new Euler().setFromRotationMatrix(corrected, 'ZYX');
	return {
		x: round(offset.x),
		y: round(offset.y),
		z: round(offset.z),
		roll: nearestAngle(angles.x, mount.roll),
		pitch: nearestAngle(angles.y, mount.pitch),
		yaw: nearestAngle(angles.z, mount.yaw),
	};
}
