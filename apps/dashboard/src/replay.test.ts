// oxlint-disable-next-line import/no-nodejs-modules -- Read the binary fixture in the Node test runner.
import { readFileSync } from 'node:fs';
import { expect, test } from 'vite-plus/test';
import { detectionsAt, openRecording, valueAt } from './replay';

// Two monochrome streams from the vision recorder, trimmed between keyframes.
const bytes = readFileSync(new URL('testdata/video.wpilog', import.meta.url));
const read = async (offset: number, length: number) => bytes.subarray(offset, offset + length);
const first = 1_999_990_000;

test('loads configuration and exact detections without reading video', async () => {
	let count = 0;
	const replay = await openRecording(async (offset, length) => {
		count += length;
		return read(offset, length);
	});

	expect(count).toBe(Number(bytes.toString('ascii', 12, 28)));
	expect(count).toBeLessThan(bytes.length);
	expect(replay.cameras).toStrictEqual(['Back', 'Front']);
	expect(valueAt(replay.configs, replay.start).ignored_tags).toStrictEqual([4]);
});

test('matches detections by timestamp and expires stale data', async () => {
	const replay = await openRecording(read);

	expect(detectionsAt(replay, 'Front', first, true)?.width).toBe(64);
	expect(detectionsAt(replay, 'Front', first + 1, true)).toBeUndefined();
	expect(detectionsAt(replay, 'Front', first + 1)?.width).toBe(64);
	expect(detectionsAt(replay, 'Front', first + 1e9)).toBeUndefined();
});

test('decodes each camera from its own keyframe and seeks backwards', async () => {
	const replay = await openRecording(read);

	const last = await replay.image('Front', replay.end);

	expect(last?.time).toBe(first + 4 * 33_333_000);
	expect(last?.pixels[0]).toBeLessThan(100);

	const back = await replay.image('Back', replay.initial);

	expect(back?.pixels[0]).toBeGreaterThan(150);

	const front = await replay.image('Front', replay.initial);

	expect(front?.time).toBe(first);
	await expect(replay.image('Front', replay.end + 1e9)).resolves.toBeUndefined();
});

test('rejects a truncated video range before decoding', async () => {
	const replay = await openRecording(read, async (offset, length) => read(offset, length - 1));

	await expect(replay.image('Front', first)).rejects.toThrow('Could not decode');
});

test('a failed seek leaves the current decoded frame available offline', async () => {
	let offline = false;
	const replay = await openRecording(read, async (offset, length) => {
		if (offline) {
			throw new Error('Offline');
		}
		return read(offset, length);
	});
	const last = await replay.image('Front', replay.end);
	offline = true;

	await expect(replay.image('Front', first)).rejects.toThrow('Offline');

	const recovered = await replay.image('Front', replay.end);

	expect(recovered?.time).toBe(last?.time);
	expect(recovered?.pixels).toBe(last?.pixels);
});
