import type { KnipConfig } from 'knip';

const config: KnipConfig = {
	workspaces: {
		'.': {},
		'apps/dashboard': {
			project: ['src/**/*.{ts,tsx}', '*.ts'],
			// Generated schemas export their complete types and descriptors.
			ignore: ['src/api.gen.ts', 'src/gen/**'],
		},
		'apps/docs': {},
		'apps/vscode-camera-preview': {
			entry: ['test/*.test.ts'],
			project: ['*.{ts,mts,cjs}', 'media/*.ts', 'test/**/*.ts'],
		},
		'packages/camera-viewer': {},
	},
};

export default config;
