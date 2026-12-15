import { useEffect, useState } from 'react';
import { Button } from '@astryxdesign/core/Button';
import { CheckboxInput } from '@astryxdesign/core/CheckboxInput';
import { HStack } from '@astryxdesign/core/HStack';
import { SegmentedControl, SegmentedControlItem } from '@astryxdesign/core/SegmentedControl';
import { Selector } from '@astryxdesign/core/Selector';
import { Grid } from '@astryxdesign/core/Grid';
import { VStack } from '@astryxdesign/core/VStack';
import { Text } from '@astryxdesign/core/Text';
import { CameraView3D } from '../components/Field3D';
import { calibrationsOf } from '../api';
import type { RobotConfig } from '../api';
import { styles } from './Calibration.stylex';
import { ErrorText, Panel } from '../components/common';
import type { Candidate } from '../detections';
import { subscribePoses, useAllImages } from '../live';
import { correctedMount, stationaryPose } from '../mounts';
import { useConfig, useEditOverrides, useStatus } from '../queries';

export function MountCalibration() {
	const config = useConfig();
	const status = useStatus();
	const [pin, setPin] = useState('');
	if (config.isError || status.isError) {
		return <ErrorText error={config.error ?? status.error} />;
	}
	if (config.isPending || status.isPending) {
		return <Text>Loading cameras…</Text>;
	}
	const robot = config.data.config ?? {};
	const names = status.data.cameras
		.filter((c) => c.calibrated && c.state === 'streaming' && robot.cameras?.[c.name])
		.map((c) => c.name);
	const pinned = names.includes(pin) ? pin : names[0];
	return (
		<Panel title="Camera mounts">
			<Text as="p">
				Pin the camera whose configured mount you trust most. Keep the robot still with each camera facing AprilTags in
				the active layout. Use several nearby tags for best results.
			</Text>
			{config.data.field_layout?.tags.length ? (
				names.length < 2 ? (
					<Text color="secondary">
						Connect at least two cameras and calibrate their lenses at the current resolution.
					</Text>
				) : (
					<>
						<Selector
							label="Pinned camera"
							value={pinned}
							options={names.map((value) => ({ value, label: value }))}
							onChange={(value) => {
								setPin(value ?? '');
							}}
						/>
						<Capture
							key={JSON.stringify([pinned, names, config.data.merged, config.data.field_layout])}
							pinned={pinned}
							names={names}
							robot={robot}
						/>
					</>
				)
			) : (
				<Text color="secondary">Load a field or rig layout with AprilTags to calibrate mounts.</Text>
			)}
		</Panel>
	);
}

function MountPreview({
	names,
	robot,
	changes,
}: {
	names: string[];
	robot: RobotConfig;
	changes: Map<string, ReturnType<typeof correctedMount>>;
}) {
	const [feeds, setFeeds] = useState(true);
	const [mode, setMode] = useState('proposed');

	const images = useAllImages(feeds ? names : []);
	return (
		<>
			<CameraView3D
				controls={
					<HStack gap={3} wrap="wrap" vAlign="center">
						{changes.size > 0 && (
							<SegmentedControl label="Mount preview" value={mode} onChange={setMode} size="sm">
								<SegmentedControlItem value="current" label="Current" />
								<SegmentedControlItem value="proposed" label="Proposed" />
							</SegmentedControl>
						)}
						<CheckboxInput label="Live feeds" value={feeds} onChange={setFeeds} />
					</HStack>
				}
				cameras={names.map((name) => {
					const camera = robot.cameras![name];
					const mount = mode === 'proposed' ? changes.get(name) : undefined;
					return {
						name,
						config: mount ? { ...camera, mount } : camera,
						ghostPose: mount ? (camera.mount ?? {}) : undefined,
						calibrations: calibrationsOf(robot, camera),
						detections: undefined,
						image: images.get(name),
					};
				})}
			/>
			{changes.size > 0 && mode === 'proposed' && (
				<Text color="secondary" size="sm">
					Dashed lines show current mounts. Solid lines show proposed mounts.
				</Text>
			)}
		</>
	);
}

interface Observation {
	count: number;
	pose: ReturnType<typeof stationaryPose>;
}
function Capture({ pinned, names, robot }: { pinned: string; names: string[]; robot: RobotConfig }) {
	const [capturing, setCapturing] = useState(false);
	const [samples, setSamples] = useState<Map<string, Observation>>();
	const [selected, setSelected] = useState(new Set<string>());
	const save = useEditOverrides();
	const topics = names.join('\n');
	useEffect(() => {
		if (!capturing) {
			return undefined;
		}
		const frames = new Map<string, Candidate[]>();
		const unsubscribe = topics.split('\n').map((name) => {
			const poses: Candidate[] = [];
			frames.set(name, poses);
			return subscribePoses(name, (pose) => poses.push(pose));
		});
		const timer = setTimeout(() => {
			const observations = new Map<string, Observation>();
			for (const [name, poses] of frames) {
				observations.set(name, { count: poses.length, pose: stationaryPose(poses) });
			}
			setSamples(observations);
			setCapturing(false);
		}, 3000);
		return () => {
			clearTimeout(timer);
			for (const stop of unsubscribe) {
				stop();
			}
		};
	}, [capturing, topics]);
	const reference = samples?.get(pinned)?.pose;
	const changes = new Map<string, ReturnType<typeof correctedMount>>();
	const rows = names.map((name) => {
		const observation = samples?.get(name);
		const mount = robot.cameras![name].mount ?? {};
		let state = name === pinned ? 'Pinned' : 'Current';
		if (observation && reference) {
			const { pose } = observation;
			if (typeof pose === 'string') {
				state = pose;
			} else if (typeof reference === 'string') {
				state = 'Check pinned camera';
			} else if (name !== pinned) {
				state = 'Proposed';
				changes.set(name, correctedMount(reference, pose, mount));
			}
		}
		const proposed = changes.get(name);
		return (
			<Panel variant="card" key={name}>
				<HStack hAlign="between" gap={2} vAlign="center" wrap="wrap">
					{proposed ? (
						<CheckboxInput
							label={name}
							value={selected.has(name)}
							onChange={(checked) => {
								const next = new Set(selected);
								if (checked) {
									next.add(name);
								} else {
									next.delete(name);
								}
								setSelected(next);
							}}
						/>
					) : (
						<Text weight="semibold">{name}</Text>
					)}
					<Text color="secondary" size="sm">
						{state}
						{observation && ` · ${observation.count} poses`}
					</Text>
				</HStack>
				<Grid columns={3} gap={3}>
					{(['x', 'y', 'z', 'roll', 'pitch', 'yaw'] as const).map((axis) => {
						const digits = axis === 'x' || axis === 'y' || axis === 'z' ? 4 : 2;
						return (
							<VStack key={axis} gap={0}>
								<Text color="secondary" size="sm">
									{axis.charAt(0).toUpperCase() + axis.slice(1)} ({digits === 4 ? 'm' : '°'})
								</Text>
								<Text type="code" size="sm" color={proposed ? 'secondary' : undefined}>
									{(mount[axis] ?? 0).toFixed(digits)}
								</Text>
								{proposed && (
									<Text type="code" size="sm">
										{proposed[axis].toFixed(digits)}
									</Text>
								)}
							</VStack>
						);
					})}
				</Grid>
			</Panel>
		);
	});
	return (
		<>
			<HStack gap={3} vAlign="center" wrap="wrap">
				<Button
					label={capturing ? 'Capturing…' : samples ? 'Capture again' : 'Capture for 3 seconds'}
					variant={changes.size > 0 ? 'secondary' : 'primary'}
					isDisabled={capturing || save.isPending}
					tooltip={capturing ? 'Keep the robot still.' : save.isPending ? 'Saving mounts…' : undefined}
					onClick={() => {
						save.reset();
						setSamples(undefined);
						setSelected(new Set());
						setCapturing(true);
					}}
				/>
				{changes.size > 0 && (
					<Button
						label="Apply selected mounts"
						variant="primary"
						isDisabled={selected.size === 0 || save.isPending}
						tooltip={selected.size === 0 ? 'Select a camera to apply its proposed mount.' : undefined}
						onClick={() => {
							save.set(
								Array.from(selected, (name) => [['cameras', name, 'mount'], changes.get(name)!]),
								{
									onSuccess: () => {
										setSamples(undefined);
										setSelected(new Set());
									},
								},
							);
						}}
					/>
				)}
			</HStack>
			<ErrorText error={save.error} />
			<HStack gap={4} wrap="wrap" vAlign="start">
				<VStack gap={3} xstyle={styles.mountPreview}>
					<MountPreview names={names} robot={robot} changes={changes} />
				</VStack>
				<VStack gap={3} xstyle={styles.measurements}>
					{changes.size > 0 && (
						<Text color="secondary">
							Proposed values appear below current values. Select the cameras to save as overrides.
						</Text>
					)}
					{rows}
				</VStack>
			</HStack>
		</>
	);
}
