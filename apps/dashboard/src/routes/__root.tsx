import { useEffect, useState } from 'react';
import type { ReactNode } from 'react';
import { AppShell } from '@astryxdesign/core/AppShell';
import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { HStack } from '@astryxdesign/core/HStack';
import { Icon } from '@astryxdesign/core/Icon';
import { SideNav, SideNavHeading, SideNavItem, useSideNavCollapse } from '@astryxdesign/core/SideNav';
import { Text } from '@astryxdesign/core/Text';
import { VStack } from '@astryxdesign/core/VStack';
import * as stylex from '@stylexjs/stylex';
import type { ErrorComponentProps } from '@tanstack/react-router';
import { Outlet, createRootRoute, useMatchRoute, useRouter } from '@tanstack/react-router';
import { BookOpen, Camera, Crosshair, FileCog, HardDrive, Network, Server, TriangleAlert } from 'lucide-react';
import { BuildVersion } from '../components/common';
import { commitDate, stateLabel } from '../format';
import { useStatus } from '../queries';
import { shell } from './-shell.stylex';

function RootError({ error, reset }: ErrorComponentProps) {
	return (
		<VStack gap={5} padding={6} hAlign="start" maxWidth="36rem">
			<Banner
				status="error"
				role="alert"
				title="Something went wrong"
				description={error instanceof Error ? error.message : String(error)}
			/>
			<Button variant="secondary" label="Try again" onClick={reset} />
		</VStack>
	);
}

export const Route = createRootRoute({ component: Root, errorComponent: RootError });
const pages = [
	{ icon: Crosshair, label: 'Calibration', to: '/calibration' },
	{ icon: FileCog, label: 'Config', to: '/config' },
	{ icon: Network, label: 'Network', to: '/network' },
	{ icon: Server, label: 'System', to: '/system' },
	// `/recordings/` serves the recording files themselves.
	{ icon: HardDrive, label: 'Recordings', to: '/downloads' },
] as const;

/** Hides footer text in the collapsed rail, which is too narrow for it. */
function ExpandedOnly({ children }: { children: ReactNode }) {
	return useSideNavCollapse().isCollapsed ? null : children;
}

function Root() {
	const { data: status } = useStatus();
	const matchRoute = useMatchRoute();
	const router = useRouter();
	const [mobileOpen, setMobileOpen] = useState(false);
	const [collapsed, setCollapsed] = useState(() => !matchMedia('(min-width: 1150px)').matches);
	const docs = Boolean(matchRoute({ to: '/help/$' }));

	useEffect(
		() =>
			router.subscribe('onResolved', ({ pathChanged }) => {
				if (pathChanged) {
					setMobileOpen(false);
				}
			}),
		[router],
	);
	useEffect(() => {
		const onKeyDown = (event: KeyboardEvent) => {
			if (event.key === 'b' && (event.metaKey || event.ctrlKey)) {
				event.preventDefault();
				if (matchMedia('(width < 768px)').matches) {
					setMobileOpen((open) => !open);
				} else {
					setCollapsed((value) => !value);
				}
			}
		};
		globalThis.addEventListener('keydown', onKeyDown);
		return () => {
			globalThis.removeEventListener('keydown', onKeyDown);
		};
	}, []);

	return (
		<AppShell
			variant="section"
			mobileNav={{ isOpen: mobileOpen, onOpenChange: setMobileOpen }}
			sideNav={
				<SideNav
					aria-label="Spot navigation"
					collapsible={{ isCollapsed: collapsed, onCollapsedChange: setCollapsed }}
					header={
						<SideNavHeading
							heading="Spot"
							headingHref="/"
							icon={
								<picture>
									<source media="(prefers-color-scheme: dark)" srcSet="/logo-tight-dark.svg" />
									<img src="/logo-tight.svg" alt="" {...stylex.props(shell.logo)} />
								</picture>
							}
						/>
					}
					footer={
						status && (status.version || status.revision || status.commit_time != null) ? (
							<ExpandedOnly>
								<Text type="supporting">
									Spot <BuildVersion version={status.version} revision={status.revision} />
									{status.commit_time == null ? null : ` · ${commitDate(status.commit_time)}`}
								</Text>
							</ExpandedOnly>
						) : null
					}
				>
					<SideNavItem
						label="Cameras"
						icon={Camera}
						href="/"
						isSelected={Boolean(matchRoute({ to: '/' }) || matchRoute({ to: '/devices' }))}
					>
						{status?.cameras.map((camera) => {
							const route = { to: '/cameras/$name', params: { name: camera.name } } as const;
							return (
								<SideNavItem
									key={camera.name}
									label={camera.name}
									href={router.buildLocation(route).href}
									isSelected={Boolean(matchRoute(route))}
									endContent={
										camera.state === 'streaming' ? null : (
											<Icon icon={TriangleAlert} size="sm" color="warning" label={stateLabel(camera.state)} />
										)
									}
								/>
							);
						})}
					</SideNavItem>
					{pages.map(({ icon: PageIcon, label, to }) => (
						<SideNavItem
							key={to}
							label={label}
							icon={PageIcon}
							href={to}
							isSelected={Boolean(matchRoute({ to, fuzzy: true }))}
						/>
					))}
					<SideNavItem label="Docs" icon={BookOpen} href="/help/" isSelected={docs} />
				</SideNav>
			}
		>
			{docs ? (
				<HStack height="100%" minHeight={0}>
					<Outlet />
				</HStack>
			) : (
				<Outlet />
			)}
		</AppShell>
	);
}
