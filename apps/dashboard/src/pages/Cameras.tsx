import { useCallback, useState } from 'react';
import { Button } from '@astryxdesign/core/Button';
import { ClickableCard } from '@astryxdesign/core/ClickableCard';
import { Grid } from '@astryxdesign/core/Grid';
import { Heading } from '@astryxdesign/core/Heading';
import { HStack } from '@astryxdesign/core/HStack';
import { Link } from '@astryxdesign/core/Link';
import { Section } from '@astryxdesign/core/Section';
import { Table, pixel, proportional } from '@astryxdesign/core/Table';
import type { TableColumn } from '@astryxdesign/core/Table';
import { Text } from '@astryxdesign/core/Text';
import { VStack } from '@astryxdesign/core/VStack';
import * as stylex from '@stylexjs/stylex';
import { useRouter } from '@tanstack/react-router';
import { calibrationsOf } from '../api';
import type { DeviceStatus } from '../api';
import { useConfig, useDevices, useStatus } from '../queries';
import { useAllDetections, useAllImages } from '../live';
import { ErrorText, Page, Panel, StateBadge } from '../components/common';
import { fmt } from '../format';
import { Field3D } from '../components/Field3D';
import { LiveView } from '../components/LiveView';
import { MediaFrame } from '../components/MediaFrame';
import { common } from '../components/common.stylex';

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
		<Panel title="Field" variant="card">
			<Field3D
				field={view.field_layout}
				cameras={cameras.map(([name, camera]) => ({
					calibrations: calibrationsOf(config, camera),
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
		<VStack as="figure" gap={2} maxWidth="42rem">
			<figcaption {...stylex.props(common.wrap)}>
				<Text weight="medium">
					Live preview: {device.product} ({device.path})
				</Text>
			</figcaption>
			<MediaFrame
				message={
					<span role="status">
						{state === 'loading'
							? 'Waiting for image'
							: state === 'error'
								? 'Preview unavailable. Close it and try again.'
								: null}
					</span>
				}
			>
				{state === 'error' ? null : (
					<img
						ref={attach}
						alt={`Live feed from ${device.path}`}
						onLoad={() => {
							setState('playing');
						}}
						onError={() => {
							setState('error');
						}}
					/>
				)}
			</MediaFrame>
		</VStack>
	);
}

export default function Cameras() {
	const router = useRouter();
	const status = useStatus();
	const cameras = status.data?.cameras ?? [];
	const unassigned = useDevices().data?.filter((d) => !d.camera) ?? [];
	const [previewPath, setPreviewPath] = useState<string>();
	const preview = unassigned.find((d) => d.path === previewPath);
	return (
		<Page title="Cameras" contentWidth="full" action={<Button href="/devices" label="Assign devices" />}>
			{status.data ? (
				cameras.length > 0 ? (
					<Grid columns={{ minWidth: 320, max: 2 }} gap={6}>
						{cameras.map((c) => (
							<ClickableCard
								key={c.name}
								label={c.name}
								href={router.buildLocation({ to: '/cameras/$name', params: { name: c.name } }).href}
								padding={0}
							>
								<HStack vAlign="center" hAlign="between" gap={2} paddingInline={4} paddingBlock={3}>
									<Text weight="semibold" xstyle={common.wrap}>
										{c.name}
									</Text>
									<StateBadge state={c.state} />
								</HStack>
								<LiveView camera={c.name} rounded={false} />
								<HStack vAlign="center" hAlign="between" gap={2} paddingInline={4} paddingBlock={3}>
									<Text>{c.mode}</Text>
									<Text weight="semibold">{fmt(c.fps, 0)} FPS</Text>
								</HStack>
							</ClickableCard>
						))}
					</Grid>
				) : (
					<Section maxWidth="42rem" paddingInline={0}>
						<VStack gap={4}>
							<Heading level={4} accessibilityLevel={2}>
								No cameras configured
							</Heading>
							<Text as="p">
								Add cameras to the robot config, or <Link href="/devices">assign a connected device</Link> to a camera
								name.
							</Text>
						</VStack>
					</Section>
				)
			) : null}
			{cameras.length > 0 ? <Field /> : null}
			{unassigned.length > 0 ? (
				<Panel title="Unassigned devices" action={<Link href="/devices">Assign</Link>} padding={0}>
					<Table<DeviceStatus>
						aria-label="Unassigned devices"
						density="compact"
						data={unassigned}
						idKey="path"
						columns={
							[
								{ key: 'path', header: 'Device', width: proportional(2, { minWidth: 220 }) },
								{ key: 'product', header: 'Product' },
								{ key: 'serial', header: 'Serial', renderCell: (d) => d.serial ?? '—' },
								{ key: 'port', header: 'Port', renderCell: (d) => d.port ?? '—' },
								{
									key: 'preview',
									header: 'Preview',
									width: pixel(152),
									align: 'end',
									renderCell: (d) => (
										<Button
											label={`${preview === d ? 'Close preview of' : 'Preview'} ${d.path}`}
											size="sm"
											aria-expanded={preview === d}
											onClick={() => {
												setPreviewPath(preview === d ? undefined : d.path);
											}}
										>
											{preview === d ? 'Close preview' : 'Preview'}
										</Button>
									),
								},
							] satisfies TableColumn<DeviceStatus>[]
						}
					/>
					{preview ? <DevicePreview key={preview.path} device={preview} /> : null}
				</Panel>
			) : null}
		</Page>
	);
}
