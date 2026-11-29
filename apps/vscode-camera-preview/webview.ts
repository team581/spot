import type { PreviewCamera } from './config';

interface WebviewAssets {
	cspSource: string;
	nonce: string;
	stylesheet: string;
	script: string;
}
export interface LoadMessage {
	cameras?: PreviewCamera[];
	status: string;
}
const escapes: Record<string, string> = { '"': '&quot;', '&': '&amp;', '<': '&lt;', '>': '&gt;' };
const attribute = (value: string) => value.replaceAll(/[&"<>]/g, (char: string) => escapes[char]);
export function renderWebview(template: string, assets: WebviewAssets): string {
	return template.replaceAll(/\{\{(?<asset>cspSource|nonce|stylesheet|script)\}\}/g, (_, key: keyof WebviewAssets) =>
		attribute(assets[key]),
	);
}

/** Reloads config while ignoring stale async completions or updates after disposal. */
export function createConfigLoader(options: {
	read: () => Promise<string>;
	parse: (text: string) => PreviewCamera[];
	isDirty: () => boolean;
	isDisposed: () => boolean;
	post: (message: LoadMessage) => void;
	configName?: string;
}): () => Promise<void> {
	const configName = options.configName ?? 'spot.toml';
	let seq = 0;
	let latest: PreviewCamera[] | undefined;
	return async () => {
		const current = ++seq;
		try {
			const parsed = options.parse(await options.read());
			if (options.isDisposed() || current !== seq) {
				return;
			}
			latest = parsed;
			options.post({
				cameras: latest,
				status: options.isDirty() ? `Unsaved changes · showing saved ${configName}` : `Current · saved ${configName}`,
			});
		} catch (error) {
			if (options.isDisposed() || current !== seq) {
				return;
			}
			options.post({
				status: `${latest ? 'Showing last valid preview' : `Cannot preview ${configName}`} · ${error instanceof Error ? error.message : String(error)}`,
			});
		}
	};
}
