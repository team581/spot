import { useEffect } from 'react';
import type { ErrorComponentProps } from '@tanstack/react-router';
import { Link, Outlet, createRootRoute, useLocation, useMatchRoute } from '@tanstack/react-router';
import {
	BookOpen,
	Camera,
	Crosshair,
	FileCog,
	HardDrive,
	Network as NetworkIcon,
	Server,
	TriangleAlert,
} from 'lucide-react';
import { useStatus } from '../queries';
import { BuildVersion } from '../components/common';
import { commitDate, stateLabel } from '../format';
import { Button } from '@/components/ui/button';
import {
	Sidebar,
	SidebarContent,
	SidebarFooter,
	SidebarGroup,
	SidebarHeader,
	SidebarInset,
	SidebarMenu,
	SidebarMenuButton,
	SidebarMenuItem,
	SidebarMenuSub,
	SidebarMenuSubButton,
	SidebarMenuSubItem,
	SidebarProvider,
	SidebarTrigger,
	useSidebar,
} from '@/components/ui/sidebar';
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert';
import { TooltipProvider } from '@/components/ui/tooltip';
/** Close the mobile navigation sheet after following one of its links. */
function CloseMobileSidebar() {
	const { setOpenMobile } = useSidebar();
	const pathname = useLocation({ select: (location) => location.pathname });
	useEffect(() => {
		setOpenMobile(false);
		// oxlint-disable-next-line react/exhaustive-effect-dependencies -- Close after navigation even though the callback does not read the path.
	}, [pathname, setOpenMobile]);
	return null;
}
function RootError({ error, reset }: ErrorComponentProps) {
	return (
		<div className="flex flex-col items-start gap-4 p-6">
			<Alert variant="destructive" className="max-w-xl">
				<TriangleAlert />
				<AlertTitle>Something went wrong</AlertTitle>
				<AlertDescription>{error instanceof Error ? error.message : String(error)}</AlertDescription>
			</Alert>
			<Button variant="outline" onClick={reset}>
				Try again
			</Button>
		</div>
	);
}

export const Route = createRootRoute({ component: Root, errorComponent: RootError });
const pages = [
	{ icon: Crosshair, label: 'Calibration', to: '/calibration' },
	{ icon: FileCog, label: 'Config', to: '/config' },
	{ icon: NetworkIcon, label: 'Network', to: '/network' },
	{ icon: Server, label: 'System', to: '/system' },
	// `/recordings/` serves the recording files themselves.
	{ icon: HardDrive, label: 'Recordings', to: '/downloads' },
] as const;
// react-doctor-disable-next-line react-doctor/no-high-complexity-react-function -- The sidebar is one flat layout of small conditional renders.
function Root() {
	const { data: status, isError } = useStatus();
	const matchRoute = useMatchRoute();
	// The docs pane fills the content area and has its own layout.
	const docs = Boolean(matchRoute({ to: '/help/$' }));
	return (
		<TooltipProvider>
			<SidebarProvider defaultOpen={matchMedia('(min-width: 1150px)').matches}>
				<CloseMobileSidebar />
				<Sidebar collapsible="icon">
					<SidebarHeader>
						<SidebarMenu>
							<SidebarMenuItem>
								<SidebarMenuButton size="lg" render={<Link to="/" />}>
									<img src="/logo-tight.svg" alt="" className="size-8 object-contain dark:hidden" />
									<img src="/logo-tight-dark.svg" alt="" className="hidden size-8 object-contain dark:block" />
									<span className="font-heading text-xl font-semibold">Spot</span>
								</SidebarMenuButton>
							</SidebarMenuItem>
						</SidebarMenu>
					</SidebarHeader>
					<SidebarContent>
						<SidebarGroup>
							<SidebarMenu>
								<SidebarMenuItem>
									<SidebarMenuButton
										isActive={Boolean(matchRoute({ to: '/' }) || matchRoute({ to: '/devices' }))}
										tooltip="Cameras"
										render={<Link to="/" />}
									>
										<Camera />
										<span>Cameras</span>
									</SidebarMenuButton>
									{status?.cameras.length ? (
										<SidebarMenuSub>
											{status.cameras.map((c) => (
												<SidebarMenuSubItem key={c.name}>
													<SidebarMenuSubButton
														isActive={Boolean(matchRoute({ params: { name: c.name }, to: '/cameras/$name' }))}
														render={<Link to="/cameras/$name" params={{ name: c.name }} />}
													>
														<span>{c.name}</span>
														{c.state === 'streaming' ? null : <TriangleAlert className="ml-auto text-warning!" />}
													</SidebarMenuSubButton>
												</SidebarMenuSubItem>
											))}
										</SidebarMenuSub>
									) : null}
								</SidebarMenuItem>
								{pages.map((item) => (
									<SidebarMenuItem key={item.to}>
										<SidebarMenuButton
											isActive={Boolean(matchRoute({ fuzzy: true, to: item.to }))}
											tooltip={item.label}
											render={<Link to={item.to} />}
										>
											<item.icon />
											<span>{item.label}</span>
										</SidebarMenuButton>
									</SidebarMenuItem>
								))}
								<SidebarMenuItem>
									<SidebarMenuButton
										isActive={docs}
										tooltip="Docs"
										render={<Link to="/help/$" params={{ _splat: '' }} />}
									>
										<BookOpen />
										<span>Docs</span>
									</SidebarMenuButton>
								</SidebarMenuItem>
							</SidebarMenu>
						</SidebarGroup>
					</SidebarContent>
					<SidebarFooter>
						<SidebarTrigger className="max-md:hidden" />
						<small className="px-2 text-xs text-muted-foreground group-data-[collapsible=icon]:hidden">
							Spot <BuildVersion version={status?.version} revision={status?.revision} />
							{status?.commit_time == null ? null : ` · ${commitDate(status.commit_time)}`}
						</small>
					</SidebarFooter>
				</Sidebar>
				<SidebarInset className="min-w-0">
					<header className="sticky top-0 z-10 flex items-center gap-2 border-b bg-background/90 px-4 py-2 backdrop-blur md:hidden">
						<SidebarTrigger />
						<span className="font-heading font-semibold">Spot</span>
					</header>
					{docs ? (
						<Outlet />
					) : (
						<div className="flex flex-col gap-5 p-4 md:p-6 lg:p-8">
							{isError ? (
								<Alert variant="destructive">
									<TriangleAlert />
									<AlertTitle>Spot is not responding</AlertTitle>
									<AlertDescription>Reconnecting…</AlertDescription>
								</Alert>
							) : status && status.state !== 'ready' ? (
								<Alert>
									<TriangleAlert className="text-warning!" />
									<AlertTitle>{stateLabel(status.state)}</AlertTitle>
									{status.error ? <AlertDescription>{status.error}</AlertDescription> : null}
								</Alert>
							) : null}
							{status?.overrides_active ? (
								<Alert>
									<FileCog />
									<AlertDescription>
										<span>
											Dashboard overrides differ from the robot config. <Link to="/config">Review overrides</Link>
										</span>
									</AlertDescription>
								</Alert>
							) : null}
							<Outlet />
						</div>
					)}
				</SidebarInset>
			</SidebarProvider>
		</TooltipProvider>
	);
}
