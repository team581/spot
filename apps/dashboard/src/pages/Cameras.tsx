import { Link } from '@tanstack/react-router';
import { useCallback, useState } from 'react';
import type { DeviceStatus } from '../api';
import { useConfig, useDevices, useStatus } from '../queries';
import { useAllDetections, useAllImages } from '../live';
import { ErrorText, PageTitle, Panel, StateBadge } from '../components/common';
import { fmt } from '../format';
import { Field3D } from '../components/Field3D';
import { LiveView } from '../components/LiveView';
import { Card } from '@/components/ui/card';
import { Button } from '@/components/ui/button';
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table';

/** Live estimates, mounts, and seen tags from every camera on the field. */
function Field() {
	const configQuery = useConfig();
	const view = configQuery.data;
	const config = view?.config;
	const cameras = Object.entries(config?.cameras ?? {});
	const detections = useAllDetections(cameras.map(([name]) => name));
	const images = useAllImages(cameras.map(([name]) => name));
	if (configQuery.isError) {
		return (
			<Panel title="Field">
				<ErrorText error={configQuery.error} />
			</Panel>
		);
	}
	if (!config) {
		return null;
	}
	return (
		<Panel title="Field">
			<Field3D
				field={view.field_layout}
				cameras={cameras.map(([name, camera]) => ({
					config: camera,
					detections: detections.get(name),
					image: images.get(name),
					name,
				}))}
			/>
		</Panel>
	);
}

function DevicePreview({ device }: { device: DeviceStatus }) {
	const [state, setState] = useState<'loading' | 'playing' | 'error'>('loading');
	const attach = useCallback(
		(image: HTMLImageElement | null) => {
			if (image) {
				image.src = `/api/devices/preview?${new URLSearchParams({ path: device.path })}`;
			}
			// An MJPEG request can outlive a detached image. Stop it when closing or switching previews.
			return () => {
				image?.removeAttribute('src');
			};
		},
		[device.path],
	);
	return (
		<figure className="grid max-w-2xl gap-2">
			<figcaption className="text-sm font-medium">
				Live preview: {device.product} ({device.path})
			</figcaption>
			<div className="relative aspect-[16/10] overflow-hidden rounded-md bg-feed">
				{state === 'error' ? null : (
					<img
						ref={attach}
						alt={`Live feed from ${device.path}`}
						className="absolute inset-0 size-full object-contain"
						onLoad={() => {
							setState('playing');
						}}
						onError={() => {
							setState('error');
						}}
					/>
				)}
				{state === 'loading' ? (
					<span className="pointer-events-none absolute inset-0 grid place-items-center text-sm text-white/70">
						Waiting for image
					</span>
				) : null}
				<span
					role="status"
					className="pointer-events-none absolute inset-0 grid place-items-center text-sm text-white/70"
				>
					{state === 'error' ? 'Preview unavailable. Close it and try again.' : null}
				</span>
			</div>
		</figure>
	);
}

export default function Cameras() {
	const status = useStatus();
	const cameras = status.data?.cameras ?? [];
	const unassigned = useDevices().data?.filter((d) => !d.camera) ?? [];
	const [previewPath, setPreviewPath] = useState<string>();
	const preview = unassigned.find((d) => d.path === previewPath);
	return (
		<>
			<PageTitle
				action={
					<Button variant="outline" render={<Link to="/devices" />}>
						Assign devices
					</Button>
				}
			>
				Cameras
			</PageTitle>
			{status.data ? (
				cameras.length > 0 ? (
					<div className="grid gap-6 md:grid-cols-2">
						{cameras.map((c) => (
							<Link
								key={c.name}
								to="/cameras/$name"
								params={{ name: c.name }}
								className="group/tile rounded-xl text-foreground no-underline"
							>
								<Card className="gap-0 py-0 transition-shadow group-hover/tile:ring-foreground/30">
									<header className="flex items-center justify-between gap-2 px-4 py-3">
										<strong className="font-heading text-base">{c.name}</strong>
										<StateBadge state={c.state} />
									</header>
									<LiveView camera={c.name} className="rounded-none" />
									<div className="flex justify-between gap-2 px-4 py-3 text-sm">
										<span>{c.mode}</span>
										<span className="font-semibold">{fmt(c.fps, 0)} FPS</span>
									</div>
								</Card>
							</Link>
						))}
					</div>
				) : (
					<Panel title="No cameras configured" className="max-w-2xl">
						<p className="text-sm">
							Add cameras to the robot config, or <Link to="/devices">assign a connected device</Link> to a camera name.
						</p>
					</Panel>
				)
			) : null}
			{cameras.length > 0 ? <Field /> : null}
			{unassigned.length > 0 ? (
				<Panel title="Unassigned devices" action={<Link to="/devices">Assign</Link>}>
					<Table>
						<TableHeader>
							<TableRow>
								<TableHead>Device</TableHead>
								<TableHead>Product</TableHead>
								<TableHead>Serial</TableHead>
								<TableHead>Port</TableHead>
								<TableHead scope="col" className="text-right">
									Preview
								</TableHead>
							</TableRow>
						</TableHeader>
						<TableBody>
							{unassigned.map((d) => (
								<TableRow key={d.path}>
									<TableCell>{d.path}</TableCell>
									<TableCell>{d.product}</TableCell>
									<TableCell>{d.serial ?? '—'}</TableCell>
									<TableCell>{d.port ?? '—'}</TableCell>
									<TableCell className="text-right">
										<Button
											variant="outline"
											size="sm"
											aria-expanded={preview === d}
											aria-label={`${preview === d ? 'Close preview of' : 'Preview'} ${d.path}`}
											onClick={() => {
												setPreviewPath(preview === d ? undefined : d.path);
											}}
										>
											{preview === d ? 'Close preview' : 'Preview'}
										</Button>
									</TableCell>
								</TableRow>
							))}
						</TableBody>
					</Table>
					{preview ? <DevicePreview key={preview.path} device={preview} /> : null}
				</Panel>
			) : null}
		</>
	);
}
