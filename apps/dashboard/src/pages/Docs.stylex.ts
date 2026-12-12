import * as stylex from '@stylexjs/stylex';

export const docsPage = stylex.create({
	// Astryx has no iframe component; the native docs frame needs a border reset and flex sizing.
	frame: { width: '100%', minWidth: 0, flex: 1, borderWidth: 0 },
});
