import { useId, useState } from 'react';
import { Link, useParams } from '@tanstack/react-router';
import type { ControlRange } from '../api';
import type { Json } from '../overrides';
import { useConfig, useDevices, useEditOverrides, useStatus } from '../queries';
import { useDetections } from '../live';
import type { Candidate } from '../detections';
import { DataList, ErrorText, PageTitle, Panel, StateBadge } from '../components/common';
import { fmt } from '../format';
import { LiveView } from '../components/LiveView';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { NativeSelect, NativeSelectOption } from '@/components/ui/native-select';
import { Slider } from '@/components/ui/slider';
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/table';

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
			<div className="flex flex-col gap-2">
				<Label>{label}</Label>
				<span className="text-sm text-muted-foreground">Not supported by this camera</span>
			</div>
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
	const labelId = `${id}-label`;
	const errorId = `${id}-error`;
	return (
		<div className="flex flex-col gap-2">
			<div className="flex items-center justify-between gap-2">
				<Label id={labelId} htmlFor={id}>
					{label}
				</Label>
				{current == null && !entry ? <span className="text-sm text-muted-foreground">Default</span> : null}
			</div>
			<div className="flex items-center gap-3">
				<Slider
					aria-labelledby={labelId}
					min={range.min}
					max={range.max}
					step={step}
					value={[shown]}
					onValueChange={(v) => {
						const next = Array.isArray(v) ? v[0] : v;
						if (typeof next === 'number') {
							setEntry(undefined);
							setDraft({ value: next });
						}
					}}
					onValueCommitted={(v) => {
						const next = Array.isArray(v) ? v[0] : v;
						if (typeof next === 'number') {
							commit(next);
						}
					}}
				/>
				<Input
					id={id}
					type="number"
					className="w-24 shrink-0 tabular-nums"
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
					variant="outline"
					size="sm"
					disabled={current == null}
					onClick={() => {
						commit(null);
					}}
				>
					Reset
				</Button>
			</div>
			{entry?.error ? (
				<p id={errorId} role="alert" className="text-sm text-destructive">
					{entry.error}
				</p>
			) : null}
		</div>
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
			<div className="flex flex-col gap-2">
				<Label htmlFor="mode">Mode</Label>
				<NativeSelect
					id="mode"
					className="w-full"
					value={mode}
					onChange={(e) => {
						set(['mode'], e.target.value);
					}}
				>
					{modes.map((m) => (
						<NativeSelectOption key={m} value={m}>
							{m}
						</NativeSelectOption>
					))}
				</NativeSelect>
			</div>
			<div className="flex flex-col gap-2">
				<Label htmlFor="auto-exposure">Auto exposure</Label>
				<NativeSelect
					id="auto-exposure"
					className="w-full"
					value={controls.auto_exposure ?? ''}
					disabled={!range('auto_exposure')}
					onChange={(e) => {
						set(['controls', 'auto_exposure'], e.target.value || null);
					}}
				>
					<NativeSelectOption value="">Camera default</NativeSelectOption>
					<NativeSelectOption value="manual">Manual</NativeSelectOption>
					<NativeSelectOption value="aperture_priority">Aperture priority</NativeSelectOption>
				</NativeSelect>
			</div>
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
			<Panel title="Detections">
				{detections?.tags.length ? (
					<Table>
						<TableHeader>
							<TableRow>
								<TableHead>ID</TableHead>
								<TableHead>Used</TableHead>
								<TableHead>Hamming</TableHead>
								<TableHead>Margin</TableHead>
								<TableHead>Corners (px)</TableHead>
							</TableRow>
						</TableHeader>
						<TableBody>
							{detections.tags.map((t) => (
								<TableRow key={`${t.id}:${t.corners.join(',')}`}>
									<TableCell>{t.id}</TableCell>
									<TableCell>{t.used ? 'Yes' : 'No'}</TableCell>
									<TableCell>{t.hamming}</TableCell>
									<TableCell>{fmt(t.decision_margin)}</TableCell>
									<TableCell className="font-mono text-xs">
										{t.corners.map(([x, y]) => `(${x.toFixed(0)}, ${y.toFixed(0)})`).join(' ')}
									</TableCell>
								</TableRow>
							))}
						</TableBody>
					</Table>
				) : (
					<p className="text-sm text-muted-foreground">{detections ? 'No tags in view' : 'Waiting for detections'}</p>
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
			<>
				<PageTitle>{name}</PageTitle>
				<p className="text-sm">
					{status.data ? 'This camera is not configured.' : 'Loading…'} <Link to="/">All cameras</Link>
				</p>
			</>
		);
	}
	return (
		<>
			<PageTitle>{name}</PageTitle>
			<div className="grid gap-6 xl:grid-cols-[minmax(0,1fr)_22rem]">
				<div className="flex min-w-0 flex-col gap-6">
					<LiveView key={name} camera={name} />
					<Detections key={name} name={name} />
				</div>
				<div className="flex flex-col gap-6">
					<Panel title="Status">
						<DataList
							values={{
								State: <StateBadge state={camera.state} />,
								...(camera.error ? { Error: <span className="text-warning">{camera.error}</span> } : {}),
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
				</div>
			</div>
		</>
	);
}
