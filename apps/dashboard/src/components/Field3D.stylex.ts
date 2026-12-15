import * as stylex from '@stylexjs/stylex';
import { dataVars } from '@astryxdesign/core/theme/dataTokens.stylex';
import { colorVars, radiusVars, spacingVars } from '@astryxdesign/core/theme/tokens.stylex';

export const fieldView = stylex.create({
	// The viewer mounts its CSS2D overlay here; Card cannot position and clip it against the canvas.
	frame: {
		position: 'relative',
		overflow: 'hidden',
		borderRadius: radiusVars['--radius-element'],
		borderWidth: 1,
		borderStyle: 'solid',
		borderColor: colorVars['--color-border'],
	},
	// AspectRatio cannot preserve the canvas height clamps, orbit gestures and inset focus ring together.
	canvas: {
		aspectRatio: '16 / 9',
		maxHeight: '70vh',
		minHeight: '18rem',
		width: '100%',
		touchAction: 'none',
		outlineOffset: -2,
	},
	mountCanvas: { aspectRatio: '4 / 3' },
	// Astryx has no categorical legend marker; a StatusDot would imply semantic status.
	swatch: {
		width: spacingVars['--spacing-2'],
		height: spacingVars['--spacing-2'],
		borderRadius: radiusVars['--radius-full'],
	},
});

// Static token references emit the Astryx data palette for both the swatches and canvas.
export const cameraColors = stylex.create({
	blue: { backgroundColor: dataVars['--color-data-categorical-blue'] },
	orange: { backgroundColor: dataVars['--color-data-categorical-orange'] },
	green: { backgroundColor: dataVars['--color-data-categorical-green'] },
	pink: { backgroundColor: dataVars['--color-data-categorical-pink'] },
	purple: { backgroundColor: dataVars['--color-data-categorical-purple'] },
	teal: { backgroundColor: dataVars['--color-data-categorical-teal'] },
	brown: { backgroundColor: dataVars['--color-data-categorical-brown'] },
	red: { backgroundColor: dataVars['--color-data-categorical-red'] },
});
