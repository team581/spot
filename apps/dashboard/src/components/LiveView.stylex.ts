import * as stylex from '@stylexjs/stylex';
import { colorVars, radiusVars } from '@astryxdesign/core/theme/tokens.stylex';

export const feed = stylex.create({
	// MediaTheme scopes ink but does not paint the letterbox background.
	frame: { backgroundColor: colorVars['--color-on-light'] },
	// AspectRatio has no rounded-rectangle option for standalone feeds.
	rounded: { borderRadius: radiusVars['--radius-element'] },
	// AspectRatio fits the image but doesn't layer the SVG over its frame.
	overlay: { position: 'absolute', inset: 0 },
	// Preview status must remain in the frame without taking up space or blocking input.
	message: { position: 'absolute', inset: 0, pointerEvents: 'none' },
});
