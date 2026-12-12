import * as stylex from '@stylexjs/stylex';
import { sizeVars } from '@astryxdesign/core/theme/tokens.stylex';

export const shell = stylex.create({
	// SideNavHeading's icon slot does not size or fit native brand images.
	logo: { width: sizeVars['--size-element-md'], height: sizeVars['--size-element-md'], objectFit: 'contain' },
});
