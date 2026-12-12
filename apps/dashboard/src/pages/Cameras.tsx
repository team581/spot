import { useCallback, useState } from 'react';
import { Button } from '@astryxdesign/core/Button';
import { ClickableCard } from '@astryxdesign/core/ClickableCard';
import { Grid } from '@astryxdesign/core/Grid';
import { Heading } from '@astryxdesign/core/Heading';
import { HStack } from '@astryxdesign/core/HStack';
import { Link } from '@astryxdesign/core/Link';
import { Section } from '@astryxdesign/core/Section';
import { AssignCamera, sharedSerials } from '../components/AssignCamera';
import { Text } from '@astryxdesign/core/Text';
import { VStack } from '@astryxdesign/core/VStack';
import * as stylex from '@stylexjs/stylex';
import { useRouter } from '@tanstack/react-router';
import { calibrationsOf } from '../api';
import type { DeviceStatus } from '../api';
import { useConfig, useDevices, useEditOverrides, useStatus } from '../queries';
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
	const { data: devices = [], error } = useDevices();
	const unassigned = devices.filter((d) => !d.camera);
	const shared = sharedSerials(devices);
	const configured = useConfig().data?.config?.cameras ?? {};
	const edit = useEditOverrides();
	const [previewPath, setPreviewPath] = useState<string>();
	const preview = unassigned.find((d) => d.path === previewPath);
	return (
		<Page title="Cameras" action={<Button href="/devices" label="Assign devices" />}>
			<ErrorText error={error} />
			<ErrorText error={edit.error} />
			{unassigned.length > 0 ? (
				<Panel title="Unassigned cameras" variant="card">
					{unassigned.map((d) => (
						<VStack key={`${d.path}:${d.serial}`} gap={3}>
							<HStack vAlign="center" hAlign="between" wrap="wrap" gap={3}>
								<VStack gap={1}>
									<Text weight="semibold" xstyle={common.wrap}>
										{d.product}
									</Text>
									<Text color="secondary" xstyle={common.wrap}>
										{d.serial ? `Serial ${d.serial}` : 'No serial'}
										{d.port ? ` · Port ${d.port}` : ''} · {d.path}
									</Text>
								</VStack>
								<HStack vAlign="center" wrap="wrap" gap={3}>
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
									<AssignCamera device={d} cameras={configured} shared={shared.has(d.serial)} edit={edit} />
								</HStack>
							</HStack>
							{preview === d ? <DevicePreview device={d} /> : null}
						</VStack>
					))}
					<datalist id="camera-names">
						{Object.keys(configured).map((name) => (
							<option key={name} value={name} />
						))}
					</datalist>
				</Panel>
			) : null}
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
				) : unassigned.length === 0 ? (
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
				) : null
			) : null}
			{cameras.length > 0 ? <Field /> : null}
		</Page>
	);
}
