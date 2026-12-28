import { useEffect, useState } from 'react';
import { decodeDetections } from './detections';
import type { Candidate, Detections } from './detections';
import { useCloseReplaced } from './image';

// The dev server proxies the socket so `dev:jetson` reaches Spot's server too.
const liveUrl = import.meta.env.DEV ? `ws://${location.host}/live` : `ws://${location.hostname}:5801`;

type Listener = (payload: Uint8Array) => void;
const topics = new Map<string, { listeners: Set<Listener>; close: () => void }>();

function subscribe(topic: string, receive: Listener) {
	let stream = topics.get(topic);
	if (!stream) {
		const listeners = new Set<Listener>();
		stream = { listeners, close: openTopic(topic, listeners) };
		topics.set(topic, stream);
	}
	stream.listeners.add(receive);
	return () => {
		if (stream.listeners.delete(receive) && stream.listeners.size === 0) {
			topics.delete(topic);
			stream.close();
		}
	};
}

function openTopic(topic: string, listeners: Set<Listener>) {
	let stopped = false;
	let retry: ReturnType<typeof setTimeout> | undefined;
	let socket: WebSocket;
	function connect() {
		socket = new WebSocket(liveUrl);
		socket.binaryType = 'arraybuffer';
		socket.addEventListener('open', () => {
			socket.send(topic);
		});
		socket.addEventListener('message', ({ data }) => {
			if (!stopped) {
				const payload = new Uint8Array(data);
				for (const listener of listeners) {
					listener(payload);
				}
			}
		});
		socket.addEventListener('close', () => {
			if (!stopped) {
				retry = setTimeout(connect, 1000);
			}
		});
	}
	connect();
	return () => {
		stopped = true;
		clearTimeout(retry);
		socket.close();
	};
}

/** The latest message on `topic`, decoded at most once per animation frame. */
function useTopic<T>(topic: string, decode: (payload: Uint8Array) => T) {
	const [value, setValue] = useState<T>();
	useEffect(() => {
		let frame = 0;
		let latest: Uint8Array | undefined;
		const unsubscribe = subscribe(topic, (payload) => {
			latest = payload;
			frame ||= requestAnimationFrame(() => {
				frame = 0;
				try {
					setValue(decode(latest!));
				} catch {
					// Ignore malformed frame payloads so subsequent messages keep updating.
				}
			});
		});
		return () => {
			unsubscribe();
			cancelAnimationFrame(frame);
			setValue(undefined);
		};
		// oxlint-disable-next-line react/exhaustive-effect-dependencies -- The animation callback captures decode; changing it must replace the subscription.
	}, [topic, decode]);
	return value;
}

const text = new TextDecoder();

export const useDetections = (camera: string) => useTopic(`/${camera}/detections`, decodeDetections);

/** The latest detections from each camera, updated at most once per animation frame. */
export function useAllDetections(cameras: string[]) {
	const [value, setValue] = useState(new Map<string, Detections>());
	const key = cameras.join('\n');
	// react-doctor-disable-next-line react-doctor/effect-needs-cleanup -- The cleanup calls every collected unsubscribe.
	useEffect(() => {
		const latest = new Map<string, Uint8Array>();
		let frame = 0;
		const unsubscribes = key
			.split('\n')
			.filter(Boolean)
			.map((camera) =>
				subscribe(`/${camera}/detections`, (payload) => {
					latest.set(camera, payload);
					frame ||= requestAnimationFrame(() => {
						frame = 0;
						const decoded = new Map<string, Detections>();
						for (const [name, bytes] of latest) {
							try {
								decoded.set(name, decodeDetections(bytes));
							} catch {
								// Ignore a bad camera payload without dropping the other cameras.
							}
						}
						setValue(decoded);
					});
				}),
			);
		return () => {
			for (const unsubscribe of unsubscribes) {
				unsubscribe();
			}
			cancelAnimationFrame(frame);
			setValue(new Map());
		};
	}, [key]);
	return value;
}

/** Each camera's latest image as a bitmap, decoded at most once per animation frame. */
export function useAllImages(cameras: string[]) {
	const [value, setValue] = useState(new Map<string, ImageBitmap>());
	const key = cameras.join('\n');
	// react-doctor-disable-next-line react-doctor/effect-needs-cleanup -- The cleanup calls every collected unsubscribe.
	useEffect(() => {
		const latest = new Map<string, Uint8Array>();
		const bitmaps = new Map<string, ImageBitmap>();
		const run = { decoding: false, frame: 0, stopped: false };
		const decode = async () => {
			run.decoding = true;
			try {
				while (latest.size > 0 && !run.stopped) {
					const batch = [...latest];
					latest.clear();
					// oxlint-disable-next-line no-await-in-loop -- Finish each batch before decoding newer images.
					const decoded = await Promise.all(
						batch.map(async ([camera, jpeg]) => {
							try {
								// oxlint-disable-next-line typescript/no-unsafe-type-assertion -- Live image bytes are views into WebSocket ArrayBuffers, never SharedArrayBuffers.
								return [camera, await createImageBitmap(new Blob([jpeg as Uint8Array<ArrayBuffer>]))] as const;
							} catch {
								return undefined;
							}
						}),
					);
					for (const [camera, bitmap] of decoded.filter((d) => d !== undefined)) {
						if (run.stopped) {
							bitmap.close();
							continue;
						}
						bitmaps.set(camera, bitmap);
					}
					if (!run.stopped) {
						setValue(new Map(bitmaps));
					}
				}
			} finally {
				run.decoding = false;
			}
		};
		const unsubscribes = key
			.split('\n')
			.filter(Boolean)
			.map((camera) =>
				subscribe(`/${camera}/image`, (payload) => {
					latest.set(camera, payload);
					run.frame ||= requestAnimationFrame(() => {
						run.frame = 0;
						if (!run.decoding) {
							void decode();
						}
					});
				}),
			);
		return () => {
			run.stopped = true;
			for (const unsubscribe of unsubscribes) {
				unsubscribe();
			}
			cancelAnimationFrame(run.frame);
			setValue(new Map());
		};
	}, [key]);
	useCloseReplaced([...value.values()]);
	return value;
}

export interface Charuco {
	width: number;
	height: number;
	ids: number[];
	corners: [number, number][];
}
// oxlint-disable-next-line typescript/no-unsafe-type-assertion -- Spot serializes this topic from the backend ChArUco schema.
const decodeCharuco = (payload: Uint8Array) => JSON.parse(text.decode(payload)) as Charuco;
/** ChArUco board corners, only published while the camera is being calibrated. */
export const useCharuco = (camera: string) => useTopic(`/${camera}/charuco`, decodeCharuco);

const decodeImageUrl = (payload: Uint8Array) => {
	// oxlint-disable-next-line typescript/no-unsafe-type-assertion -- Live image bytes are views into WebSocket ArrayBuffers, never SharedArrayBuffers.
	const jpeg = payload as Uint8Array<ArrayBuffer>;
	// react-doctor-disable-next-line react-doctor/no-create-object-url-without-revoke -- `useImage` revokes each URL once a newer one replaces it.
	return URL.createObjectURL(new Blob([jpeg], { type: 'image/jpeg' }));
};

/** A blob URL for the camera's latest JPEG. Each URL is created once per message, outside rendering. */
export function useImage(camera: string) {
	const url = useTopic(`/${camera}/image`, decodeImageUrl);
	useEffect(
		() => () => {
			if (url) {
				URL.revokeObjectURL(url);
			}
		},
		[url],
	);
	return url;
}

/** Subscribe only during a mount capture so a stalled stream can't contribute a cached pose. */
export function subscribePoses(camera: string, receive: (pose: Candidate) => void) {
	return subscribe(`/${camera}/detections`, (payload) => {
		let detections: Detections;
		try {
			detections = decodeDetections(payload);
		} catch {
			return;
		}
		const pose = detections?.estimate?.primary;
		if (pose && [pose.x, pose.y, pose.z, pose.roll, pose.pitch, pose.yaw].every(Number.isFinite)) {
			receive(pose);
		}
	});
}
