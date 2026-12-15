import * as stylex from '@stylexjs/stylex';
import { colorVars } from '@astryxdesign/core/theme/tokens.stylex';

export const styles = stylex.create({
	// Let the preview take the extra space until the board needs its own row.
	camera: { flexBasis: '32rem', flexGrow: 1 },
	mountPreview: { flexBasis: '30rem', flexGrow: 4, minWidth: 0 },
	measurements: { flexBasis: '20rem', flexGrow: 1, maxWidth: '100%' },
	board: { flexBasis: '22rem', maxWidth: '100%' },
	// No Card variant keeps the printed board's paper white in both themes.
	boardPaper: { backgroundColor: colorVars['--color-on-dark'] },
});
