import * as vscode from 'vscode';
import { basename, dirname, join } from 'node:path';
import { promises as fs, readFileSync } from 'node:fs';
import { randomBytes } from 'node:crypto';
import { parseConfig } from './config';
import { createConfigLoader, renderWebview } from './webview';

const configName = 'spot.toml';
const pathKey = (fsPath: string) => (process.platform === 'win32' ? fsPath.toLowerCase() : fsPath);

export function activate(context: vscode.ExtensionContext) {
	const panels = new Map<string, vscode.WebviewPanel>();
	const suppressed = new Set<string>();
	context.subscriptions.push({
		dispose: () => {
			for (const panel of panels.values()) {
				panel.dispose();
			}
		},
	});
	function open(uri?: vscode.Uri, automatic = false) {
		uri ??= vscode.window.activeTextEditor?.document.uri;
		if (!uri || uri.scheme !== 'file' || basename(uri.fsPath) !== configName || !vscode.workspace.isTrusted) {
			return;
		}
		const config = uri.fsPath;
		const key = pathKey(config);
		if (automatic && suppressed.has(key)) {
			return;
		}
		if (!automatic) {
			suppressed.delete(key);
		}
		if (panels.has(key)) {
			if (!automatic) {
				panels.get(key)!.reveal(vscode.ViewColumn.Beside, true);
			}
			return;
		}
		const panel = vscode.window.createWebviewPanel(
			'spotCameraPreview',
			'Spot Cameras',
			{ preserveFocus: true, viewColumn: vscode.ViewColumn.Beside },
			{
				enableScripts: true,
				localResourceRoots: [vscode.Uri.joinPath(context.extensionUri, 'media')],
			},
		);
		panels.set(key, panel);
		const nonce = randomBytes(16).toString('hex');
		const asset = (name: string) =>
			panel.webview.asWebviewUri(vscode.Uri.joinPath(context.extensionUri, 'media', name)).toString();
		try {
			panel.webview.html = renderWebview(readFileSync(join(context.extensionPath, 'media/preview.html'), 'utf8'), {
				cspSource: panel.webview.cspSource,
				nonce,
				script: asset('preview.bundle.js'),
				stylesheet: asset('preview.css'),
			});
		} catch (error) {
			panels.delete(key);
			panel.dispose();
			throw error;
		}
		let disposed = false;
		const status = (text: string) => !disposed && void panel.webview.postMessage({ status: text });
		const load = createConfigLoader({
			configName,
			isDirty: () => vscode.workspace.textDocuments.some((d) => pathKey(d.uri.fsPath) === key && d.isDirty),
			isDisposed: () => disposed,
			parse: parseConfig,
			post: (message) => void panel.webview.postMessage(message),
			read: () => fs.readFile(config, 'utf8'),
		});
		const watcher = vscode.workspace.createFileSystemWatcher(new vscode.RelativePattern(dirname(config), configName));
		const subscriptions = [
			watcher,
			watcher.onDidChange(load),
			watcher.onDidCreate(load),
			watcher.onDidDelete(load),
			vscode.workspace.onDidChangeTextDocument(({ document }) => {
				if (pathKey(document.uri.fsPath) !== key) {
					return;
				}
				// Saving reloads through the watcher; reverting needs a reload to clear the unsaved status.
				if (document.isDirty) {
					status(`Unsaved changes · showing saved ${configName}`);
				} else {
					void load();
				}
			}),
			panel.webview.onDidReceiveMessage((message: { type?: string }) => {
				if (message.type === 'ready' || message.type === 'refresh') {
					void load();
				}
			}),
		];
		panel.onDidDispose(() => {
			disposed = true;
			subscriptions.forEach((s) => s.dispose());
			panels.delete(key);
			suppressed.add(key);
		});
	}
	context.subscriptions.push(
		vscode.commands.registerCommand('spot.previewCameras', (uri?: vscode.Uri) => {
			open(uri);
		}),
	);
	const auto = (editor?: vscode.TextEditor) => {
		if (editor && vscode.workspace.getConfiguration().get('spot.cameraPreview.autoOpen', true)) {
			open(editor.document.uri, true);
		}
	};
	context.subscriptions.push(vscode.window.onDidChangeActiveTextEditor(auto));
	auto(vscode.window.activeTextEditor);
}
