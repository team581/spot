import { useEffect, useRef, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { H264Decoder } from 'h264decoder';
import type { FieldView, RobotConfig } from './api';
import { decodeDetections } from './detections';
import { useCloseReplaced } from './image';
import type { Detections } from './detections';

/** Values in log time order. Times are nanoseconds for the playback controls. */
interface Series<T> {
	times: number[];
	values: T[];
}

/** The index of the last time at or before `time`, or -1. */
function latestAt(times: number[], time: number) {
	let low = 0;
	let high = times.length;
	while (low < high) {
		const middle = (low + high) >>> 1;
		if (times[middle] <= time) {
			low = middle + 1;
		} else {
			high = middle;
		}
	}
	return low - 1;
}

export function valueAt<T>(series: Series<T>, time: number) {
	return series.values[Math.max(0, latestAt(series.times, time))];
}

type Read = (offset: number, length: number) => Promise<Uint8Array>;
type Sample = [timeUs: number, offset: number, length: number, key: boolean];

function videoReader(samples: Sample[], base: number, read: Read) {
	const times = samples.map(([us]) => us * 1000);
	// The dashboard runs over plain HTTP on the robot, where WebCodecs is unavailable.
	let decoder: H264Decoder | undefined;
	let current = -1;
	return async (time: number) => {
		const target = latestAt(times, time);
		if (target < 0 || time - times[target] > 1e9) {
			return undefined;
		}
		let key = target;
		while (key > 0 && !samples[key][3]) {
			key--;
		}
		decoder ??= new H264Decoder();
		if (current !== target) {
			const next = current < key || current > target ? key : current + 1;
			const [, offset] = samples[next];
			const [, last, length] = samples[target];
			const data = await read(base + offset, last + length - offset);
			for (let i = next; i <= target; i++) {
				const [, at, size] = samples[i];
				const record = data.subarray(at - offset, at - offset + size);
				// The WASM decoder reserves a 1 MiB input buffer.
				if (record.length !== size || size > 1024 * 1024 || decoder.decode(record) !== H264Decoder.PIC_RDY) {
					decoder = undefined;
					current = -1;
					throw new Error('Could not decode the video frame.');
				}
				current = i;
			}
		}
		return { time: times[target], pixels: decoder.pic, width: decoder.width, height: decoder.height };
	};
}

export interface Replay {
	start: number;
	initial: number;
	end: number;
	cameras: string[];
	detections: Map<string, Series<Uint8Array>>;
	configs: Series<RobotConfig>;
	fields: Series<FieldView>;
	image: (camera: string, time: number) => ReturnType<ReturnType<typeof videoReader>>;
}

async function openReplay(url: string, signal: AbortSignal) {
	const range = async (offset: number, length: number) => {
		const response = await fetch(url, { headers: { Range: `bytes=${offset}-${offset + length - 1}` }, signal });
		if (response.status !== 206) {
			throw new Error(`Could not read the recording: HTTP ${response.status}`);
		}
		return new Uint8Array(await response.arrayBuffer());
	};
	// Coalesce concurrent camera reads into shared blocks during playback.
	const blocks = new Map<number, Promise<Uint8Array>>();
	const blockSize = 512 * 1024;
	async function loadBlock(pos: number) {
		try {
			return await range(pos, blockSize);
		} catch (error) {
			blocks.delete(pos);
			throw error;
		}
	}
	return openRecording(range, async (offset, length) => {
		const first = Math.floor(offset / blockSize) * blockSize;
		const requests = [];
		for (let pos = first; pos < offset + length; pos += blockSize) {
			const block = blocks.get(pos) ?? loadBlock(pos);
			blocks.set(pos, block);
			if (blocks.size > 16) {
				blocks.delete(blocks.keys().next().value!);
			}
			requests.push(block);
		}
		const parts = await Promise.all(requests);
		const start = offset - first;
		if (parts.length === 1) {
			return parts[0].subarray(start, start + length);
		}
		const data = new Uint8Array(parts.length * blockSize);
		parts.forEach((part, i) => {
			data.set(part, i * blockSize);
		});
		return data.subarray(start, start + length);
	});
}

/** Spot writes fixed-width WPILOG headers and puts the video index before the video data. */
export async function openRecording(read: Read, readVideo: Read = read): Promise<Replay> {
	const text = new TextDecoder();
	const header = await read(0, 28);
	const base = Number(text.decode(header.subarray(12)));
	if (text.decode(header.subarray(0, 6)) !== 'WPILOG' || !Number.isSafeInteger(base) || base <= 28) {
		throw new Error('Could not read the Spot recording header.');
	}
	const data = await read(28, base - 28);
	const view = new DataView(data.buffer, data.byteOffset, data.byteLength);
	const topics = new Map<number, string>();
	const detections = new Map<string, Series<Uint8Array>>();
	const configs: Series<RobotConfig> = { times: [], values: [] };
	const fields: Series<FieldView> = { times: [], values: [] };
	const firstVideos: number[] = [];
	const videos = new Map<string, ReturnType<typeof videoReader>>();
	let end = 0;
	for (let pos = 0; pos < data.length;) {
		const id = view.getUint32(pos + 1, true);
		const size = view.getUint32(pos + 5, true);
		const time = Number(view.getBigInt64(pos + 9, true)) * 1000;
		pos += 17;
		const payload = data.subarray(pos, pos + size);
		pos += size;
		if (id === 0) {
			const start = new DataView(payload.buffer, payload.byteOffset, payload.byteLength);
			topics.set(start.getUint32(1, true), text.decode(payload.subarray(9, 9 + start.getUint32(5, true))));
			continue;
		}
		end = Math.max(end, time);
		const topic = topics.get(id)!;
		if (topic === '/spot/replay') {
			const streams: Record<string, Sample[]> = JSON.parse(text.decode(payload));
			for (const [name, samples] of Object.entries(streams)) {
				if (samples.length > 0) {
					firstVideos.push(samples[0][0] * 1000);
				}
				videos.set(name.slice('/Cameras/'.length), videoReader(samples, base, readVideo));
			}
		} else if (topic === '/spot/config' || topic === '/spot/field') {
			const series = topic === '/spot/config' ? configs : fields;
			series.times.push(time);
			series.values.push(JSON.parse(text.decode(payload)));
		} else if (topic.startsWith('/spot/cameras/') && topic.endsWith('/detections')) {
			const camera = topic.slice('/spot/cameras/'.length, -'/detections'.length);
			const series: Series<Uint8Array> = detections.get(camera) ?? { times: [], values: [] };
			series.times.push(time);
			series.values.push(payload);
			detections.set(camera, series);
		}
	}
	const firsts = [...detections.values()].map((s) => s.times[0]);
	const start = firsts.length > 0 ? Math.min(...firsts) : 0;
	return {
		start,
		initial: Math.min(Math.max(start, ...firsts, ...firstVideos), start + 1e9),
		end,
		cameras: [...detections.keys()].toSorted(),
		detections,
		configs,
		fields,
		async image(camera, time) {
			return videos.get(camera)?.(time);
		},
	};
}

/** The camera's detections at `time`: exactly then, or the latest within half a second. */
export function detectionsAt(replay: Replay, camera: string, time: number, exact = false): Detections | undefined {
	const series = replay.detections.get(camera);
	const index = series ? latestAt(series.times, time) : -1;
	if (!series || index < 0) {
		return undefined;
	}
	const at = series.times[index];
	if (exact ? at !== time : time - at > 0.5e9) {
		return undefined;
	}
	return decodeDetections(series.values[index]);
}

export function useReplay(url: string) {
	return useQuery({
		queryKey: ['replay', url],
		queryFn: ({ signal }) => openReplay(url, signal),
		// Keep the reader stable during playback and release its buffers when leaving the page.
		staleTime: Infinity,
		gcTime: 0,
		structuralSharing: false,
	});
}

interface Frame {
	time: number;
	bitmap: ImageBitmap;
}

/** Spot cameras are monochrome. The decoder exposes the full-range luma plane first. */
function bitmapOf(frame: { width: number; height: number; pixels: Uint8Array }, d: Detections | undefined) {
	const width = d?.width ?? frame.width;
	const height = d?.height ?? frame.height;
	const image = new ImageData(width, height);
	for (let y = 0; y < height; y++) {
		for (let x = 0; x < width; x++) {
			const i = (y * width + x) * 4;
			const luma = frame.pixels[y * frame.width + x];
			image.data[i] = luma;
			image.data[i + 1] = luma;
			image.data[i + 2] = luma;
			image.data[i + 3] = 255;
		}
	}
	return createImageBitmap(image);
}

/** Each camera's image at `time`. Requests run one batch at a time, skipping to the latest time. */
export function useReplayImages(replay: Replay | undefined, time: number) {
	const [frames, setFrames] = useState<{ images: Map<string, Frame>; error?: Error }>({ images: new Map() });
	const wanted = useRef(time);
	const busy = useRef(false);
	const epoch = useRef(0);
	useEffect(
		() => () => {
			epoch.current += 1;
			busy.current = false;
		},
		// oxlint-disable-next-line react/exhaustive-effect-dependencies -- Changing recordings invalidates pending frames.
		[replay],
	);
	// react-doctor-disable-next-line react-doctor/no-set-state-after-await-in-effect -- Async state updates are gated on `epoch.current === myEpoch`, which increments on unmount or replay change.
	useEffect(() => {
		wanted.current = time;
		if (!replay || busy.current) {
			return;
		}
		const myEpoch = epoch.current;
		busy.current = true;
		void (async () => {
			let fetched: number | undefined;
			try {
				while (epoch.current === myEpoch && fetched !== wanted.current) {
					const at = wanted.current;
					fetched = at;
					// oxlint-disable-next-line no-await-in-loop -- Finish each batch before fetching the latest requested time.
					const results = await Promise.all(
						replay.cameras.map(async (camera) => {
							const result = await replay.image(camera, at);
							if (!result) {
								return undefined;
							}
							const bitmap = await bitmapOf(result, detectionsAt(replay, camera, result.time, true));
							return { bitmap, time: result.time };
						}),
					);
					if (epoch.current !== myEpoch) {
						for (const frame of results) {
							if (frame) {
								frame.bitmap.close();
							}
						}
						return;
					}
					const images = new Map<string, Frame>();

					results.forEach((frame, i) => {
						if (frame) {
							images.set(replay.cameras[i], frame);
						}
					});
					setFrames({ images });
				}
			} catch (error) {
				if (epoch.current === myEpoch) {
					setFrames((previous) => ({ ...previous, error: error instanceof Error ? error : new Error(String(error)) }));
				}
			} finally {
				if (epoch.current === myEpoch) {
					busy.current = false;
				}
			}
		})();
	}, [replay, time]);
	useCloseReplaced([...frames.images.values()].map((frame) => frame.bitmap));
	return frames;
}
