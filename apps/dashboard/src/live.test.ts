import { expect, test, vi } from 'vite-plus/test';

test('live viewers share a topic until the last one leaves', async ({ onTestFinished }) => {
	onTestFinished(() => {
		vi.unstubAllGlobals();
	});
	const sockets: EventTarget[] = [];
	let closes = 0;
	class Socket extends EventTarget {
		constructor() {
			super();
			sockets.push(this);
		}
		close() {
			closes++;
		}
	}
	vi.stubGlobal('location', new URL('http://localhost'));
	vi.stubGlobal('WebSocket', Socket);
	const { subscribePoses } = await import('./live');
	let received = 0;
	const second = vi.fn<() => void>();
	const leave = subscribePoses('Front', () => {
		received++;
	});
	const stop = subscribePoses('Front', second);

	expect(sockets).toHaveLength(1);

	const primary = { x: 1, y: 2, z: 3, roll: 0, pitch: 0, yaw: 0 };
	const data = new TextEncoder().encode(JSON.stringify({ estimate: { primary } })).buffer;
	sockets[0].dispatchEvent(new MessageEvent('message', { data }));
	leave();

	expect(closes).toBe(0);

	sockets[0].dispatchEvent(new MessageEvent('message', { data }));
	stop();

	expect(received).toBe(1);
	expect(second).toHaveBeenCalledTimes(2);
	expect(closes).toBe(1);
});
