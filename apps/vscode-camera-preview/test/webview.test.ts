import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { parseConfig } from '../config.ts';
import { createConfigLoader, renderWebview } from '../webview.ts';
import type { LoadMessage } from '../webview.ts';

void test('webview template keeps nonce-based CSP and escapes asset attributes', () => {
	const template = readFileSync(new URL('../media/preview.html', import.meta.url), 'utf8');
	const html = renderWebview(template, {
		cspSource: 'https://vscode-resource.test',
		nonce: 'nonce-value',
		script: 'https://vscode-resource.test/preview".js',
		stylesheet: 'https://vscode-resource.test/style?x=1&y=2',
	});
	assert.match(html, /script-src 'nonce-nonce-value'/);
	assert.match(html, /nonce="nonce-value"/);
	assert.match(html, /style\?x=1&amp;y=2/);
	assert.match(html, /preview&quot;\.js/);
	assert.doesNotMatch(html, /\{\{/);
});

void test('config loader discards out-of-order reads and preserves last valid preview on errors', async () => {
	const posted: LoadMessage[] = [];
	const deferreds: { resolve: (value: string) => void; reject: (error: Error) => void }[] = [];
	let disposed = false;
	const load = createConfigLoader({
		isDirty: () => false,
		isDisposed: () => disposed,
		parse: parseConfig,
		post: (message) => posted.push(message),
		read: () =>
			// oxlint-disable-next-line promise/avoid-new -- Test controls async read completion order directly.
			new Promise<string>((resolve, reject) => {
				deferreds.push({ reject, resolve });
			}),
	});

	const first = load();
	const second = load();
	deferreds[1].resolve('[cameras.newer]\nserial = "N1"');
	await second;
	deferreds[0].reject(new Error('stale read failed'));
	await first;

	assert.equal(posted.length, 1);
	assert.equal(posted[0].cameras?.[0].name, 'newer');

	const broken = load();
	deferreds[2].reject(new Error('disk error'));
	await broken;
	assert.equal(posted.length, 2);
	assert.equal(posted[1].cameras, undefined);
	assert.match(posted[1].status, /^Showing last valid preview · disk error$/);

	disposed = true;
	const afterDispose = load();
	deferreds[3].resolve('[cameras.ignored]\nserial = "I1"');
	await afterDispose;
	assert.equal(posted.length, 2);
});
