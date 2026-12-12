import { useId, useState } from 'react';
import { Button } from '@astryxdesign/core/Button';
import { FieldLabel } from '@astryxdesign/core/Field';
import { FieldStatus } from '@astryxdesign/core/FieldStatus';
import { Grid } from '@astryxdesign/core/Grid';
import { HStack } from '@astryxdesign/core/HStack';
import { Icon } from '@astryxdesign/core/Icon';
import { Link } from '@astryxdesign/core/Link';
import { Selector } from '@astryxdesign/core/Selector';
import { Slider } from '@astryxdesign/core/Slider';
import { Table, pixel, proportional } from '@astryxdesign/core/Table';
import type { TableColumn } from '@astryxdesign/core/Table';
import { Text } from '@astryxdesign/core/Text';
import { VStack } from '@astryxdesign/core/VStack';
import * as stylex from '@stylexjs/stylex';
import { useParams } from '@tanstack/react-router';
import { TriangleAlert } from 'lucide-react';
import type { ControlRange } from '../api';
import type { Json } from '../overrides';
import { useConfig, useDevices, useEditOverrides, useStatus } from '../queries';
import { useDetections } from '../live';
import type { Candidate, Detections as DetectionData } from '../detections';
import { DataList, ErrorText, Page, Panel, StateBadge } from '../components/common';
import { fmt } from '../format';
import { LiveView } from '../components/LiveView';
import { styles } from './CameraDetail.stylex';

type Tag = DetectionData['tags'][number];
type DetectionRow = Pick<Tag, keyof Tag>;

/** A numeric device control; unset means the camera's default. */
function NumericControl({
	label,
	range,
	value,
	onChange,
}: {
	label: string;
	range: ControlRange | undefined;
	value: number | null | undefined;
	onChange: (value: number | null, done: () => void) => void;
}) {
	const id = useId();
	const [draft, setDraft] = useState<{ value: number | null }>();
	const [entry, setEntry] = useState<{ text: string; error?: string }>();
	if (!range) {
		return (
			<VStack gap={2}>
				<Text type="label">{label}</Text>
				<Text color="secondary">Not supported by this camera</Text>
			</VStack>
		);
	}
	const current = draft ? draft.value : value;
	const shown = current ?? range.default;
	const step = range.step || 1;
	const commit = (next: number | null) => {
		const pending = { value: next };
		setEntry(undefined);
		setDraft(pending);
		onChange(next, () => {
			setDraft((latest) => (latest === pending ? undefined : latest));
		});
	};
	const commitEntry = (input: HTMLInputElement) => {
		if (!entry) {
			return;
		}
		if (!input.validity.valid) {
			setEntry({ text: input.value, error: input.validationMessage });
			return;
		}
		if (input.valueAsNumber === shown) {
			setEntry(undefined);
		} else {
			commit(input.valueAsNumber);
		}
	};
	const errorId = `${id}-error`;
	return (
		<VStack gap={2}>
			<HStack hAlign="between" vAlign="center" gap={2}>
				<FieldLabel label={label} inputID={id} />
				{current == null && !entry ? <Text color="secondary">Default</Text> : null}
			</HStack>
			<HStack vAlign="center" gap={3}>
				<Slider
					label={label}
					isLabelHidden
					valueDisplay="none"
					containerXstyle={styles.slider}
					min={range.min}
					max={range.max}
					step={step}
					value={shown}
					onChange={(next: number) => {
						setEntry(undefined);
						setDraft({ value: next });
					}}
					onChangeEnd={commit}
				/>
				{/* Keep native validity: NumberInput doesn't reject off-step text entries. */}
				<input
					id={id}
					type="number"
					{...stylex.props(styles.number, entry?.error ? styles.invalid : undefined)}
					min={range.min}
					max={range.max}
					step={step}
					required
					value={entry?.text ?? shown}
					aria-invalid={Boolean(entry?.error)}
					aria-describedby={entry?.error ? errorId : undefined}
					onChange={(e) => {
						setEntry({ text: e.currentTarget.value });
					}}
					onBlur={(e) => {
						commitEntry(e.currentTarget);
					}}
					onKeyDown={(e) => {
						if (e.nativeEvent.isComposing) {
							return;
						}
						if (e.key === 'Enter') {
							e.preventDefault();
							commitEntry(e.currentTarget);
						} else if (e.key === 'Escape') {
							setEntry(undefined);
						}
					}}
				/>
				<Button
					label="Reset"
					size="sm"
					isDisabled={current == null}
					tooltip={current == null ? "Already using the camera's default." : undefined}
					onClick={() => {
						commit(null);
					}}
				/>
			</HStack>
			{entry?.error ? (
				// oxlint-disable-next-line typescript/no-deprecated -- Only the tooltip overload is deprecated, not detached.
				<FieldStatus type="error" variant="detached" id={errorId} message={entry.error} />
			) : null}
		</VStack>
	);
}

function Settings({ name }: { name: string }) {
	const edit = useEditOverrides();
	const config = useConfig();
	const devices = useDevices();
	const camera = config.data?.config?.cameras?.[name];
	const device = devices.data?.find((d) => d.camera === name);
	const controls = camera?.controls ?? {};
	const mode = camera?.mode ?? '';
	const modes = device?.modes.includes(mode) || !mode ? (device?.modes ?? []) : [mode, ...(device?.modes ?? [])];
	const range = (control: string) => device?.controls.find((c) => c.name === control);
	const set = (key: string[], value: Json, done?: () => void) => {
		edit.set([[['cameras', name, ...key], value]], { onSettled: done });
	};
	return (
		<Panel title="Settings">
			<Selector
				label="Mode"
				width="100%"
				value={mode || modes[0]}
				placeholder=""
				options={modes}
				onChange={(value) => {
					if (value !== null) {
						set(['mode'], value);
					}
				}}
			/>
			<Selector
				label="Auto exposure"
				width="100%"
				value={controls.auto_exposure ?? 'default'}
				options={[
					{ value: 'default', label: 'Camera default' },
					{ value: 'manual', label: 'Manual' },
					{ value: 'aperture_priority', label: 'Aperture priority' },
				]}
				isDisabled={!range('auto_exposure')}
				disabledMessage="Not supported by this camera"
				onChange={(value) => {
					set(['controls', 'auto_exposure'], value === 'default' ? null : value);
				}}
			/>
			<NumericControl
				label="Exposure"
				range={range('exposure_time_absolute')}
				value={controls.exposure_time_absolute}
				onChange={(v, done) => {
					set(['controls', 'exposure_time_absolute'], v, done);
				}}
			/>
			<NumericControl
				label="Gain"
				range={range('gain')}
				value={controls.gain}
				onChange={(v, done) => {
					set(['controls', 'gain'], v, done);
				}}
			/>
			<ErrorText error={edit.error ?? config.error ?? devices.error} />
		</Panel>
	);
}

const candidate = (c: Candidate | null | undefined) =>
	c
		? `x ${fmt(c.x, 2)} m · y ${fmt(c.y, 2)} m · z ${fmt(c.z, 2)} m · roll ${fmt(c.roll)}° · pitch ${fmt(c.pitch)}° · yaw ${fmt(c.yaw)}° · error ${fmt(c.error, 2)} px`
		: '—';

function Detections({ name }: { name: string }) {
	const detections = useDetections(name);
	const estimate = detections?.estimate;
	return (
		<>
			<Panel title="Estimate">
				<DataList
					values={{
						Primary: candidate(estimate?.primary),
						Alternate: candidate(estimate?.alternate),
						'Average tag distance': estimate ? `${fmt(estimate.average_tag_distance, 2)} m` : '—',
						'Tag area': estimate ? `${fmt(estimate.tag_area * 100, 2)}%` : '—',
					}}
				/>
			</Panel>
			<Panel title="Detections" padding={0}>
				{detections?.tags.length ? (
					<Table<DetectionRow>
						aria-label="Detections"
						density="compact"
						data={detections.tags}
						idKey={(t: Tag) => `${t.id}:${t.corners.join(',')}`}
						columns={
							[
								{ key: 'id', header: 'ID', width: pixel(52) },
								{ key: 'used', header: 'Used', width: pixel(64), renderCell: (t) => (t.used ? 'Yes' : 'No') },
								{ key: 'hamming', header: 'Hamming', width: pixel(90) },
								{
									key: 'decision_margin',
									header: 'Margin',
									width: pixel(80),
									renderCell: (t) => fmt(t.decision_margin),
								},
								{
									key: 'corners',
									header: 'Corners (px)',
									width: proportional(1, { minWidth: 350 }),
									renderCell: (t) => (
										<Text type="code" size="sm" textWrap="nowrap">
											{t.corners.map(([x, y]) => `(${x.toFixed(0)}, ${y.toFixed(0)})`).join(' ')}
										</Text>
									),
								},
							] satisfies TableColumn<DetectionRow>[]
						}
					/>
				) : (
					<Text as="p" color="secondary">
						{detections ? 'No tags in view' : 'Waiting for detections'}
					</Text>
				)}
			</Panel>
		</>
	);
}

export default function CameraDetail() {
	const { name } = useParams({ from: '/cameras/$name' });
	const status = useStatus();
	const camera = status.data?.cameras.find((c) => c.name === name);
	if (!camera) {
		return (
			<Page title={name}>
				<Text as="p">
					{status.data ? 'This camera is not configured.' : 'Loading…'} <Link href="/">All cameras</Link>
				</Text>
			</Page>
		);
	}
	return (
		<Page title={name}>
			<Grid columns={{ minWidth: 360, max: 2 }} gap={6} align="start">
				<VStack gap={6}>
					<Panel variant="card" padding={0}>
						<LiveView key={name} camera={name} rounded={false} />
					</Panel>
					<Detections key={name} name={name} />
				</VStack>
				<VStack gap={6}>
					<Panel title="Status">
						<DataList
							values={{
								State: <StateBadge state={camera.state} />,
								...(camera.error
									? {
											Error: (
												<HStack as="span" vAlign="start" gap={2}>
													<Icon icon={TriangleAlert} color="warning" size="sm" />
													<Text>{camera.error}</Text>
												</HStack>
											),
										}
									: {}),
								Mode: camera.mode,
								FPS: fmt(camera.fps),
								'Capture FPS': fmt(camera.capture_fps),
								'Dropped frames': camera.dropped_frames,
								Calibrated: camera.calibrated ? 'Yes' : 'No',
								Required: camera.required ? 'Yes' : 'No',
								Device: camera.device ?? '—',
							}}
						/>
					</Panel>
					<Settings key={name} name={name} />
				</VStack>
			</Grid>
		</Page>
	);
}
