import { useEffect, useRef } from 'react';
import type { ReactNode } from 'react';
import { Banner } from '@astryxdesign/core/Banner';
import { Card } from '@astryxdesign/core/Card';
import { Code } from '@astryxdesign/core/Code';
import { HStack } from '@astryxdesign/core/HStack';
import { Heading } from '@astryxdesign/core/Heading';
import { Icon } from '@astryxdesign/core/Icon';
import { Layout, LayoutContent, LayoutHeader } from '@astryxdesign/core/Layout';
import { Link } from '@astryxdesign/core/Link';
import { MetadataList, MetadataListItem } from '@astryxdesign/core/MetadataList';
import { Section } from '@astryxdesign/core/Section';
import { Text } from '@astryxdesign/core/Text';
import { Token } from '@astryxdesign/core/Token';
import { VStack } from '@astryxdesign/core/VStack';
import * as stylex from '@stylexjs/stylex';
import type { StyleXStyles } from '@stylexjs/stylex';
import { FileCog, TriangleAlert } from 'lucide-react';
import type { CameraState } from '../api';
import { stateLabel } from '../format';
import { useStatus } from '../queries';
import { common } from './common.stylex';

/** Spot's health and override notices, at the top of every page's content. */
function StatusBanners() {
	const { data: status, isError } = useStatus();
	return (
		<>
			{isError ? (
				<Banner status="error" role="alert" title="Spot is not responding" description="Reconnecting…" />
			) : status && status.state !== 'ready' ? (
				<Banner status="warning" title={stateLabel(status.state)} description={status.error} />
			) : null}
			{status?.overrides_active ? (
				<Banner
					status="info"
					icon={<Icon icon={FileCog} />}
					title="Dashboard overrides differ from the robot config"
					endContent={<Link href="/config">Review overrides</Link>}
				/>
			) : null}
		</>
	);
}

export function Page({
	title,
	action,
	contentWidth,
	children,
}: {
	title: ReactNode;
	action?: ReactNode;
	contentWidth: 640 | 960 | 'full';
	children: ReactNode;
}) {
	const body = useRef<HTMLDivElement>(null);
	/*
	 * The page body scrolls under its pinned header, not AppShell's main, so the skip link's focus moves on to the body
	 * for the keyboard to scroll it.
	 */
	useEffect(() => {
		const main = body.current?.closest<HTMLElement>('[role="main"], main');
		const forward = (event: FocusEvent) => {
			if (event.target === main) {
				body.current?.focus({ preventScroll: true });
			}
		};
		main?.addEventListener('focus', forward);
		return () => {
			main?.removeEventListener('focus', forward);
		};
	}, []);
	return (
		<Layout
			contentWidth={contentWidth === 'full' ? undefined : contentWidth}
			header={
				<LayoutHeader hasDivider padding={4}>
					<HStack gap={2} wrap="wrap" vAlign="center" hAlign="between">
						<Heading level={1} xstyle={common.wrap}>
							{title}
						</Heading>
						{action}
					</HStack>
				</LayoutHeader>
			}
		>
			<LayoutContent ref={body} tabIndex={-1} padding={4} xstyle={common.pageScroll}>
				<div {...stylex.props(common.pageBody)}>
					<VStack gap={5}>
						<StatusBanners />
						{children}
					</VStack>
				</div>
			</LayoutContent>
		</Layout>
	);
}

export function Panel({
	title,
	action,
	variant = 'section',
	padding = 4,
	xstyle,
	children,
}: {
	title?: ReactNode;
	action?: ReactNode;
	variant?: 'section' | 'card';
	padding?: React.ComponentProps<typeof Section>['padding'];
	xstyle?: StyleXStyles;
	children: ReactNode;
}) {
	const Container = variant === 'card' ? Card : Section;
	return (
		<Container
			padding={padding}
			// A Section has no visible edge, so its text stays on the page's content line, aligned with the navbar.
			paddingInline={variant === 'section' ? 0 : undefined}
			xstyle={[common.panel, xstyle]}
		>
			<VStack gap={4}>
				{title || action ? (
					<HStack gap={2} wrap="wrap" vAlign="center" hAlign="between">
						{title ? (
							<Heading level={4} accessibilityLevel={2} xstyle={common.wrap}>
								{title}
							</Heading>
						) : null}
						{action}
					</HStack>
				) : null}
				<VStack gap={3}>{children}</VStack>
			</VStack>
		</Container>
	);
}

/** A failure message; renders nothing without one. */
export function ErrorText({ error }: { error: Error | string | null | undefined }) {
	return error ? (
		<Banner
			status="error"
			role="alert"
			title={
				<Text type="inherit" color="inherit" xstyle={common.error}>
					{typeof error === 'string' ? error : error.message}
				</Text>
			}
		/>
	) : null;
}

export function StateBadge({ state }: { state: CameraState }) {
	return <Token label={stateLabel(state)} color={state === 'streaming' ? 'green' : 'yellow'} size="sm" />;
}

/**
 * Links the release Spot was built from, or for other builds its Git commit, highlighting builds with
 * uncommitted changes.
 */
export function BuildVersion({ version, revision }: { version?: string | null; revision?: string | null }) {
	if (version) {
		return (
			<Link
				as="a"
				href={`https://github.com/team581/spot/releases/tag/spot-v${version}`}
				target="_blank"
				rel="noreferrer"
				type="inherit"
			>
				v{version}
			</Link>
		);
	}
	if (!revision) {
		return null;
	}
	const dirty = revision.endsWith('-dirty');
	return (
		<Link
			as="a"
			href={`https://github.com/team581/spot/commit/${revision.replace(/-dirty$/, '')}`}
			target="_blank"
			rel="noreferrer"
			type="inherit"
		>
			<Code size="inherit" color="inherit">
				{revision}
			</Code>
			{dirty ? (
				<>
					{' '}
					<Icon
						icon={TriangleAlert}
						color="warning"
						size="xsm"
						label="Built with uncommitted changes"
						xstyle={common.inlineIcon}
					/>
				</>
			) : null}
		</Link>
	);
}

export function DataList({ values }: { values: Record<string, ReactNode> }) {
	return (
		<MetadataList columns="single" label={{ position: 'start' }}>
			{Object.entries(values).map(([key, value]) => (
				<MetadataListItem key={key} label={key}>
					<Text type="inherit" xstyle={common.wrap}>
						{value}
					</Text>
				</MetadataListItem>
			))}
		</MetadataList>
	);
}
