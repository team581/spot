import { useEffect, useRef, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { McapIndexedReader } from '@mcap/core';
import type { IReadable } from '@mcap/core';
import type { FieldView, RobotConfig } from './api';
import { decodeDetections } from './detections';
import { decodeImage, useCloseReplaced } from './image';
import type { Detections } from './detections';

/** Values in log time order. Times are nanoseconds, as recorded. */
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

/** Reads byte ranges over HTTP, keeping recent ones since playback rereads the same chunks. */
function httpReadable(url: string, size: bigint): IReadable<AbortSignal> {
	const cache = new Map<string, Promise<Uint8Array>>();
	return {
		read(offset, length, signal) {
			signal?.throwIfAborted();
			if (length === 0n) {
				return Promise.resolve(new Uint8Array());
			}
			const key = `${offset}:${length}`;
			const data =
				cache.get(key) ??
				(async () => {
					try {
						const response = await fetch(url, {
							headers: { Range: `bytes=${offset}-${offset + length - 1n}` },
							signal,
						});
						if (response.status !== 206) {
							throw new Error(`Could not read the recording: HTTP ${response.status}`);
						}
						return new Uint8Array(await response.arrayBuffer());
					} catch (error) {
						cache.delete(key);
						throw error;
					}
				})();
			cache.delete(key);
			cache.set(key, data);
			if (cache.size > 48) {
				cache.delete(cache.keys().next().value!);
			}
			return data;
		},
		size: async () => size,
	};
}

export interface Replay {
	/** Nanoseconds, from when the cameras start to the last message. */
	start: number;
	end: number;
	cameras: string[];
	detections: Map<string, Series<Uint8Array>>;
	configs: Series<RobotConfig>;
	fields: Series<FieldView>;
	/** The camera's latest image at or before `time`, within a second. */
	image: (camera: string, time: number) => Promise<{ time: number; jpeg: Uint8Array } | undefined>;
}

/** Opens a recording over HTTP without downloading it. */
async function openReplay(url: string, signal: AbortSignal): Promise<Replay> {
	const head = await fetch(url, { method: 'HEAD', signal });
	if (!head.ok) {
		throw new Error(`Could not open the recording: HTTP ${head.status}`);
	}
	const length = head.headers.get('content-length');
	if (!length || !/^\d+$/.test(length) || BigInt(length) === 0n) {
		throw new Error('Could not open the recording: missing size');
	}
	return openRecording(httpReadable(url, BigInt(length)), signal);
}

/**
 * Opens a recording. Everything but images loads up front; Spot writes those messages before the
 * images, so this reads only the start of the file and its index.
 */
export async function openRecording(readable: IReadable<AbortSignal>, signal?: AbortSignal): Promise<Replay> {
	const reader = await McapIndexedReader.Initialize({
		messageIndexCacheSizeBytes: 8_000_000,
		readable,
		readOptions: signal,
	});
	const topics = [...new Set([...reader.channelsById.values()].map((c) => c.topic))];
	const cameras = topics
		.filter((t) => t.endsWith('/detections'))
		.map((t) => t.slice(1, -'/detections'.length))
		.toSorted();
	const detections = new Map(cameras.map((c): [string, Series<Uint8Array>] => [c, { times: [], values: [] }]));
	const configs: Series<RobotConfig> = { times: [], values: [] };
	const fields: Series<FieldView> = { times: [], values: [] };
	const text = new TextDecoder();
	const wanted = topics.filter((t) => t.endsWith('/detections') || t === '/spot/config' || t === '/spot/field');
	for await (const message of reader.readMessages({ topics: wanted, readOptions: signal })) {
		const { topic } = reader.channelsById.get(message.channelId)!;
		const time = Number(message.logTime);
		const series =
			topic === '/spot/config'
				? configs
				: topic === '/spot/field'
					? fields
					: detections.get(topic.slice(1, -'/detections'.length));
		series?.times.push(time);
		series?.values.push(series === configs || series === fields ? JSON.parse(text.decode(message.data)) : message.data);
	}
	const firsts = [...detections.values()].flatMap((s) => s.times.slice(0, 1));
	return {
		// Cameras start within moments of each other; open once they all have, unless one is late.
		start:
			firsts.length > 0
				? Math.min(Math.max(...firsts), Math.min(...firsts) + 1e9)
				: Number(reader.statistics?.messageStartTime ?? 0n),
		end: Number(reader.statistics?.messageEndTime ?? 0n),
		cameras,
		detections,
		configs,
		fields,
		async image(camera, time) {
			for await (const message of reader.readMessages({
				endingAt: BigInt(Math.round(time)),
				reverse: true,
				startingAt: BigInt(Math.max(0, Math.round(time - 1e9))),
				topics: [`/${camera}/image`],
			})) {
				return { time: Number(message.logTime), jpeg: decodeImage(message.data) };
			}
			return undefined;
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
	url: string;
	/** Undefined when the JPEG can't be decoded. */
	bitmap: ImageBitmap | undefined;
}

function revoke(frames: Frame[]) {
	for (const frame of frames) {
		URL.revokeObjectURL(frame.url);
	}
}

/** Each camera's image at `time`. Requests run one batch at a time, skipping to the latest time. */
export function useReplayImages(replay: Replay | undefined, time: number) {
	const [frames, setFrames] = useState<{ images: Map<string, Frame>; error?: Error }>({ images: new Map() });
	const wanted = useRef(time);
	const busy = useRef(false);
	const epoch = useRef(0);
	const held = useRef<Frame[]>([]);
	useEffect(
		() => () => {
			epoch.current += 1;
			busy.current = false;
			revoke(held.current);
			held.current = [];
		},
		// oxlint-disable-next-line react/exhaustive-effect-dependencies -- Changing recordings must revoke the previous recording's blob URLs.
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
							// oxlint-disable-next-line typescript/no-unsafe-type-assertion -- MCAP reads use ArrayBuffers created by the HTTP reader, never SharedArrayBuffers.
							const blob = new Blob([result.jpeg as Uint8Array<ArrayBuffer>], { type: 'image/jpeg' });
							const bitmap = await createImageBitmap(blob).catch(() => undefined);
							// react-doctor-disable-next-line react-doctor/no-create-object-url-without-revoke -- `held` tracks these URLs so `revoke` can release them.
							return { bitmap, time: result.time, url: URL.createObjectURL(blob) };
						}),
					);
					if (epoch.current !== myEpoch) {
						for (const frame of results) {
							if (frame) {
								URL.revokeObjectURL(frame.url);
								frame.bitmap?.close();
							}
						}
						return;
					}
					const images = new Map<string, Frame>();
					const previous = held.current;
					held.current = [];
					results.forEach((frame, i) => {
						if (frame) {
							held.current.push(frame);
							images.set(replay.cameras[i], frame);
						}
					});
					setFrames({ images });
					revoke(previous);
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
	useCloseReplaced([...frames.images.values()].flatMap((frame) => (frame.bitmap ? [frame.bitmap] : [])));
	return frames;
}
