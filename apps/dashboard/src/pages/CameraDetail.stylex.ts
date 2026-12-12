import * as stylex from '@stylexjs/stylex';
import { colorVars, radiusVars, spacingVars, typeScaleVars } from '@astryxdesign/core/theme/tokens.stylex';

export const styles = stylex.create({
	// Slider has no prop to take the remaining width alongside the number input and reset button.
	slider: { flex: '1 1 0', minWidth: 0 },
	// NumberInput cannot reject off-step entries, so the native control needs token-based chrome.
	number: {
		width: '6rem',
		flexShrink: 0,
		fontSize: typeScaleVars['--text-body-size'],
		fontVariantNumeric: 'tabular-nums',
		color: colorVars['--color-text-primary'],
		backgroundColor: colorVars['--color-background-surface'],
		borderWidth: 1,
		borderStyle: 'solid',
		borderColor: colorVars['--color-border-emphasized'],
		borderRadius: radiusVars['--radius-element'],
		paddingBlock: spacingVars['--spacing-1-5'],
		paddingInline: spacingVars['--spacing-2'],
	},
	// FieldStatus doesn't paint the standalone native input's invalid border.
	invalid: { borderColor: colorVars['--color-border-error'] },
});
