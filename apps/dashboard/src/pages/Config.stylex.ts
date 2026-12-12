import * as stylex from '@stylexjs/stylex';
import { typographyVars } from '@astryxdesign/core/theme/tokens.stylex';

export const styles = stylex.create({
	// TextArea has no code-font variant, and CodeBlock is not editable. Its native textarea reads the body font variable.
	toml: { '--font-family-body': typographyVars['--font-family-code'] },
});
