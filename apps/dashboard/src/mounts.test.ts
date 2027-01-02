import { expect, test } from 'vite-plus/test';
import { Matrix4 } from 'three';
import { correctedMount, stationaryPose } from './mounts';

test('a mount is expressed in the pinned robot frame, including the lever arm from its rotation', () => {
	const pin = new Matrix4().makeRotationZ(Math.PI / 2).setPosition(4, 3, 0);
	const target = new Matrix4().makeRotationZ(Math.PI).setPosition(4, 3.02, 0.01);
	const mount = { x: 0.3, y: 0.1, z: 0.4, roll: 12, pitch: -20, yaw: 10 };

	expect(correctedMount(pin, target, mount)).toStrictEqual({
		x: -0.08,
		y: 0.3,
		z: 0.41,
		roll: 12,
		pitch: -20,
		yaw: 100,
	});
	expect(correctedMount(pin, pin, mount)).toStrictEqual(mount);
});

const pose = { x: 0, y: 0, z: 0, roll: 0, pitch: 0, yaw: 179.5, error: 0.2 };
const samples = Array.from({ length: 10 }, (_, i) => ({ ...pose, yaw: i % 2 === 0 ? pose.yaw : -pose.yaw }));

test('averaging across the yaw wrap keeps a backward-facing camera facing backward', () => {
	const result = stationaryPose(samples);

	expect(result).toBeInstanceOf(Matrix4);

	if (typeof result === 'string') {
		throw new TypeError(result);
	}

	expect(result.elements[0]).toBeCloseTo(-1, 8);
});

test('short, moving or flipping captures cannot produce corrections', () => {
	expect(stationaryPose(samples.slice(1))).toBeTypeOf('string');
	expect(stationaryPose([...samples, { ...pose, z: 0.1 }])).toBeTypeOf('string');
	expect(stationaryPose([...samples, { ...pose, roll: 10 }])).toBeTypeOf('string');
});

test('a small yaw correction stays near the configured 180 degrees', () => {
	expect(correctedMount(new Matrix4(), new Matrix4().makeRotationZ(Math.PI / 180), { yaw: 180 }).yaw).toBe(181);
});
