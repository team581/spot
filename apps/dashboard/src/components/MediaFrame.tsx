import type { ReactNode } from 'react';
import { AspectRatio } from '@astryxdesign/core/AspectRatio';
import { Center } from '@astryxdesign/core/Center';
import { Text } from '@astryxdesign/core/Text';
import { MediaTheme } from '@astryxdesign/core/theme';
import type { StyleXStyles } from '@stylexjs/stylex';
import { feed } from './LiveView.stylex';

/** Pass media as direct children so AspectRatio can letterbox the image. */
export function MediaFrame({
	ratio = 16 / 10,
	rounded = true,
	message,
	xstyle,
	children,
}: {
	ratio?: number;
	rounded?: boolean;
	message?: ReactNode;
	xstyle?: StyleXStyles;
	children?: ReactNode;
}) {
	return (
		<MediaTheme mode="dark">
			<AspectRatio ratio={ratio} fit="contain" xstyle={[feed.frame, rounded && feed.rounded, xstyle]}>
				{children}
				{message == null ? null : (
					<Center padding={2} xstyle={feed.message}>
						<Text justify="center" color="secondary">
							{message}
						</Text>
					</Center>
				)}
			</AspectRatio>
		</MediaTheme>
	);
}
