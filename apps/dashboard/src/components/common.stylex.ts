import * as stylex from '@stylexjs/stylex';

export const common = stylex.create({
	// Astryx has no opt-out for Sections bleeding through the Page inset, including from grid cells.
	pageBody: {
		'--container-padding-inline-start': '0px',
		'--container-padding-inline-end': '0px',
		'--container-padding-block-start': '0px',
		'--container-padding-block-end': '0px',
	},
	// The body takes focus only from the skip link, like AppShell's own main, so it draws no focus ring.
	pageScroll: { outline: { default: null, ':focus': 'none' } },
	// Section has no minWidth prop to keep grids from expanding around scrollable tables.
	panel: { minWidth: 0 },
	// Text and Heading have no wrap setting that shrinks unbroken paths at their min-content size.
	wrap: { overflowWrap: 'anywhere' },
	// Icon renders as a block, which puts an icon inside text on its own line.
	inlineIcon: { display: 'inline-block', verticalAlign: 'middle' },
	// Banner has no option to preserve line breaks in error details or wrap unbroken strings.
	error: { whiteSpace: 'pre-wrap', overflowWrap: 'anywhere' },
});
