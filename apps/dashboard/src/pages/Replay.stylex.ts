import * as stylex from '@stylexjs/stylex';

export const replayPage = stylex.create({
	// Slider's width prop cannot make it grow into the remaining row space with a 12rem wrap basis.
	slider: { flex: '1 0 12rem', minWidth: 0 },
});
