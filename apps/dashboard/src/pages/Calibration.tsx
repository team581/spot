import { useState } from 'react';
import { SegmentedControl, SegmentedControlItem } from '@astryxdesign/core/SegmentedControl';
import { MountCalibration } from './MountCalibration';
import { Button } from '@astryxdesign/core/Button';
import { Card } from '@astryxdesign/core/Card';
import { FormLayout } from '@astryxdesign/core/FormLayout';
import { Grid } from '@astryxdesign/core/Grid';
import { HStack } from '@astryxdesign/core/HStack';
import { ProgressBar } from '@astryxdesign/core/ProgressBar';
import { Selector } from '@astryxdesign/core/Selector';
import { Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
import { VStack } from '@astryxdesign/core/VStack';
import * as stylex from '@stylexjs/stylex';
import { useForm, useSelector } from '@tanstack/react-form';
import { z } from 'zod';
import { calibrationsPath } from '../api';
import type { Settings } from '../api';
import { $api, queryClient, useConfig, useEditOverrides, useSaveSettings, useSettings, useStatus } from '../queries';
import { useCharuco, useImage } from '../live';
import { DataList, ErrorText, Page, Panel } from '../components/common';
import { MediaFrame } from '../components/MediaFrame';
import { fmt } from '../format';
import type { components } from '../api.gen';
import { feed } from '../components/LiveView.stylex';
import { styles } from './Calibration.stylex';

type Board = components['schemas']['Board'];
type Session = components['schemas']['CalibrationView'];
const dictionaries: Board['dictionary'][] = ['4x4_50', '4x4_100', '4x4_250', '5x5_50', '5x5_100', '6x6_50', '6x6_250'];
const cameraParams = (camera: string) => ({ params: { path: { camera } } });
const sessionKey = (camera: string) =>
	$api.queryOptions('get', '/api/calibration/{camera}', cameraParams(camera)).queryKey;
const setSession = (data: Session) => queryClient.setQueryData(sessionKey(data.camera), data);

const count = z.string().trim().regex(/^\d+$/, 'Enter a whole number.').transform(Number);
const millimeters = z
	.string()
	.trim()
	.regex(/^\d*\.?\d+$/, 'Enter a size in millimeters.')
	.transform((mm) => Number(mm) / 1000);
/** The board form takes sizes in millimeters, and the service in meters. */
const boardSchema = z.object({
	dictionary: z.enum(dictionaries),
	squares_x: count,
	squares_y: count,
	square_size: millimeters,
	marker_size: millimeters,
}) satisfies z.ZodType<Board>;

function BoardForm({ settings }: { settings: Settings }) {
	const board = settings.calibration_board;
	const [failedPreview, setFailedPreview] = useState({ preview: '', error: '' });
	const save = useSaveSettings();
	const form = useForm({
		defaultValues: {
			dictionary: board.dictionary,
			squares_x: String(board.squares_x),
			squares_y: String(board.squares_y),
			square_size: String(board.square_size * 1000),
			marker_size: String(board.marker_size * 1000),
		},
		validators: { onSubmit: boardSchema },
		onSubmit: ({ value }) => {
			save.mutate({ body: { ...settings, calibration_board: boardSchema.parse(value) } });
		},
	});
	const draft = boardSchema.safeParse(useSelector(form.store, (state) => state.values));
	const preview = draft.success
		? `/api/calibration/board.png?${new URLSearchParams(
				Object.entries(draft.data).map(([key, value]) => [key, String(value)]),
			).toString()}`
		: undefined;
	// oxlint-disable-next-line unicorn/consistent-function-scoping -- It renders `form.Field`, which the rule misses in JSX.
	const numberField = (
		name: 'squares_x' | 'squares_y' | 'square_size' | 'marker_size',
		label: string,
		inputMode: 'numeric' | 'decimal',
	) => (
		<form.Field name={name}>
			{(field) => {
				const error = field.state.meta.isTouched ? field.state.meta.errors[0]?.message : undefined;
				return (
					<TextInput
						label={label}
						htmlName={field.name}
						width="100%"
						autoComplete="off"
						data-1p-ignore
						data-bwignore="true"
						data-lpignore="true"
						inputMode={inputMode}
						value={field.state.value}
						onBlur={field.handleBlur}
						onChange={field.handleChange}
						status={error ? { type: 'error', message: error } : undefined}
					/>
				);
			}}
		</form.Field>
	);
	return (
		<form
			onSubmit={(e) => {
				e.preventDefault();
				void form.handleSubmit();
			}}
		>
			<VStack gap={4}>
				<FormLayout>
					<Grid columns={{ minWidth: 116, max: 2 }} gap={3}>
						{numberField('squares_x', 'Squares across', 'numeric')}
						{numberField('squares_y', 'Squares down', 'numeric')}
						{numberField('square_size', 'Square size (mm)', 'decimal')}
						{numberField('marker_size', 'Marker size (mm)', 'decimal')}
					</Grid>
					<form.Field name="dictionary">
						{(field) => (
							<Selector
								label="Dictionary"
								htmlName={field.name}
								width="100%"
								value={field.state.value}
								options={dictionaries.map((d) => ({ value: d, label: d.toUpperCase() }))}
								onChange={(value) => {
									const dictionary = dictionaries.find((d) => d === value);
									if (dictionary) {
										field.handleChange(dictionary);
									}
								}}
							/>
						)}
					</form.Field>
				</FormLayout>
				{preview === undefined ? null : failedPreview.preview === preview ? (
					<ErrorText error={failedPreview.error} />
				) : (
					<Card padding={2} xstyle={styles.boardPaper}>
						<img
							src={preview}
							alt="Board preview"
							onError={async () => {
								let error = "Couldn't load the board preview.";
								try {
									const response = await fetch(preview);
									if (!response.ok) {
										error = await response.text();
									}
								} catch {}
								setFailedPreview({ preview, error });
							}}
						/>
					</Card>
				)}
				<Text as="p" color="secondary">
					Enter your board's measured sizes, and check that the preview matches it before saving.
				</Text>
				<HStack>
					<Button type="submit" variant="primary" label="Save board" isDisabled={save.isPending} />
				</HStack>
				<ErrorText error={save.error} />
			</VStack>
		</form>
	);
}

/** Captured corners, one per small patch of the image, marked by whether their area is covered. */
function capturedDots(session: Session, width: number, height: number) {
	const { cells } = session.coverage;
	const dots = new Map<string, { x: number; y: number; covered: boolean }>();
	for (const [x, y] of session.frames.flatMap((f) => f.corners)) {
		const key = `${Math.floor((x / width) * 96)},${Math.floor((y / height) * 60)}`;
		const row = cells[Math.floor((y / height) * cells.length)] ?? [];
		if (!dots.has(key)) {
			dots.set(key, { x, y, covered: (row[Math.floor((x / width) * row.length)] ?? 0) >= 1 });
		}
	}
	return [...dots.values()];
}

/** Live image with the detected board corners, and captured corners colored by coverage. */
function CalibrationView({ session }: { session: Session }) {
	const image = useImage(session.camera);
	const charuco = useCharuco(session.camera);
	const width = session.width ?? charuco?.width ?? 1280;
	const height = session.height ?? charuco?.height ?? 800;
	return (
		<MediaFrame ratio={width / height} rounded={false}>
			{image ? <img src={image} alt="" /> : null}
			<svg viewBox={`0 0 ${width} ${height}`} {...stylex.props(feed.overlay)}>
				{capturedDots(session, width, height).map(({ x, y, covered }) => (
					<circle
						key={`${x},${y}`}
						cx={x}
						cy={y}
						r={width / 250}
						fill={covered ? 'var(--color-icon-success)' : 'var(--color-icon-warning)'}
					/>
				))}
				{charuco?.corners.map(([x, y], i) => (
					<circle
						key={charuco.ids[i]}
						cx={x}
						cy={y}
						r={width / 120}
						fill="none"
						stroke="var(--color-icon-info)"
						strokeWidth={3}
						vectorEffect="non-scaling-stroke"
					/>
				))}
			</svg>
		</MediaFrame>
	);
}

function SessionPanel({ session }: { session: Session }) {
	const capturing = $api.useMutation('put', '/api/calibration/{camera}/capturing', { onSuccess: setSession });
	const solve = $api.useMutation('post', '/api/calibration/{camera}/solve', { onSuccess: setSession });
	const stop = $api.useMutation('delete', '/api/calibration/{camera}', {
		onSuccess: () => {
			void queryClient.cancelQueries({ queryKey: sessionKey(session.camera) });
			queryClient.removeQueries({ queryKey: sessionKey(session.camera) });
		},
	});
	const busy = capturing.isPending || solve.isPending || stop.isPending;
	const { solution } = session;
	const progress = Math.round(session.coverage.progress * 100);
	return (
		<VStack gap={4}>
			<Text as="p" role="status" size="2xl" weight="medium">
				{session.capturing ? session.reason || 'Show the board to the camera' : 'Capture paused'}
			</Text>
			<Panel variant="card" padding={0}>
				<CalibrationView session={session} />
			</Panel>
			<VStack gap={2}>
				<ProgressBar label="Coverage" isLabelHidden value={progress} variant="success" />
				<Text as="p" color="secondary">
					Coverage: {progress}% · Captured views: {session.frames.length} of at least {session.min_frames}. Views are
					captured as you move the board. Dots turn from yellow to green once an area has views at varied distances and
					tilts; keep filling yellow and empty areas, especially the edges and corners.
				</Text>
			</VStack>
			<HStack wrap="wrap" gap={3}>
				<Button
					label={session.capturing ? 'Pause capture' : 'Resume capture'}
					variant={session.capturing ? 'secondary' : 'primary'}
					isDisabled={busy}
					onClick={() => {
						capturing.mutate({ ...cameraParams(session.camera), body: !session.capturing });
					}}
				/>
				<Button
					label={solve.isPending ? 'Solving…' : 'Solve'}
					isDisabled={session.frames.length < session.min_frames || busy}
					tooltip={
						session.frames.length < session.min_frames
							? `Capture at least ${session.min_frames} views to solve.`
							: undefined
					}
					onClick={() => {
						solve.mutate(cameraParams(session.camera));
					}}
				/>
				<Button
					label="End session"
					variant="ghost"
					isDisabled={busy}
					onClick={() => {
						stop.mutate(cameraParams(session.camera));
					}}
				/>
			</HStack>
			<ErrorText error={capturing.error ?? solve.error ?? stop.error} />
			{solution ? (
				<SolutionPanel
					session={session}
					solution={solution}
					onApplied={() => {
						stop.mutate(cameraParams(session.camera));
					}}
				/>
			) : null}
		</VStack>
	);
}

function SolutionPanel({
	session,
	solution,
	onApplied,
}: {
	session: Session;
	solution: NonNullable<Session['solution']>;
	onApplied: () => void;
}) {
	const overrides = useEditOverrides();
	const camera = useConfig().data?.config?.cameras?.[session.camera];
	const resolution = `${session.width}x${session.height}`;
	return (
		<Panel title={solution.accepted ? 'Calibration ready' : 'Calibration error is too high'}>
			<DataList
				values={{
					'RMS error': `${fmt(solution.calibration.rms, 3)} px (limit ${session.max_rms} px)`,
					'fx, fy': `${fmt(solution.calibration.fx, 2)}, ${fmt(solution.calibration.fy, 2)}`,
					'cx, cy': `${fmt(solution.calibration.cx, 2)}, ${fmt(solution.calibration.cy, 2)}`,
					Distortion: solution.calibration.distortion.map((k) => k.toFixed(5)).join(', '),
					'Views used': solution.used.length,
					'Outlier views': solution.rejected.length > 0 ? solution.rejected.map((i) => i + 1).join(', ') : 'None',
				}}
			/>
			{solution.accepted ? (
				<HStack>
					<Button
						label={`Apply to ${session.camera} at ${resolution}`}
						variant="primary"
						isDisabled={overrides.isPending || !camera}
						onClick={() => {
							if (!camera) {
								return;
							}
							// Calibrations belong to the lens, so they follow the device between camera names.
							overrides.set([[[...calibrationsPath(camera), resolution], solution.calibration]], {
								onSuccess: () => {
									onApplied();
								},
							});
						}}
					/>
				</HStack>
			) : (
				<Text as="p" color="secondary">
					Resume capture for sharper views at more distances and tilts, then solve again.
				</Text>
			)}
			<ErrorText error={overrides.error} />
		</Panel>
	);
}

function StartPanel({ camera }: { camera: string }) {
	const start = $api.useMutation('post', '/api/calibration/{camera}', { onSuccess: setSession });
	return (
		<>
			<Text as="p" size="lg">
				Calibrate at the mode the camera will run in. Once started, views are captured automatically as you move the
				board, so keep it flat and move it slowly.
			</Text>
			<HStack>
				<Button
					label={`Start calibrating ${camera}`}
					variant="primary"
					isDisabled={start.isPending}
					onClick={() => {
						start.mutate(cameraParams(camera));
					}}
				/>
			</HStack>
			<ErrorText error={start.error} />
		</>
	);
}

/** The Camera panel's content: loading and error states, or the selected camera's calibration. */
function CameraPanelBody({ camera }: { camera: string }) {
	const status = useStatus();
	if (status.isError) {
		return <ErrorText error={status.error} />;
	}
	if (status.isPending) {
		return <Text color="secondary">Loading cameras…</Text>;
	}
	if (!camera) {
		return (
			<Text as="p" color="secondary">
				Name a camera before calibrating it.
			</Text>
		);
	}
	return <CameraSession key={camera} camera={camera} />;
}

/** The camera's active calibration session, or the form to start one. */
function CameraSession({ camera }: { camera: string }) {
	const session = $api.useQuery('get', '/api/calibration/{camera}', cameraParams(camera), {
		refetchInterval: 500,
	});
	// The API client throws Error with the 409 response text, although the endpoint types it as a string.
	const sessionError: unknown = session.error;
	const sessionMessage = sessionError instanceof Error ? sessionError.message : session.error;
	if (session.isPending) {
		return <Text color="secondary">Checking for a calibration session…</Text>;
	}
	if (sessionMessage === 'This camera is not being calibrated') {
		return <StartPanel camera={camera} />;
	}
	if (session.isError) {
		return <ErrorText error={`Couldn't load the calibration session: ${sessionMessage}`} />;
	}
	return <SessionPanel key={session.data.camera} session={session.data} />;
}

export default function Calibration() {
	const [mode, setMode] = useState('lens');
	return (
		<Page
			title="Calibration"
			action={
				<SegmentedControl label="Calibration type" value={mode} onChange={setMode}>
					<SegmentedControlItem value="lens" label="Lens" />
					<SegmentedControlItem value="mounts" label="Mounts" />
				</SegmentedControl>
			}
		>
			{mode === 'lens' ? <LensCalibration /> : <MountCalibration />}
		</Page>
	);
}

function LensCalibration() {
	const status = useStatus();
	const settings = useSettings();
	const cameras = status.data?.cameras ?? [];
	const [camera, setCamera] = useState('');
	const selected = cameras.some((c) => c.name === camera) ? camera : (cameras[0]?.name ?? '');
	return (
		<HStack wrap="wrap" gap={5} vAlign="start">
			<Panel
				title="Camera"
				xstyle={styles.camera}
				action={
					<Selector
						label="Camera"
						isLabelHidden
						value={selected || undefined}
						placeholder=""
						options={cameras.map((c) => ({ value: c.name, label: `${c.name} · ${c.mode}` }))}
						onChange={(value) => {
							setCamera(value ?? '');
						}}
					/>
				}
			>
				<CameraPanelBody camera={selected} />
			</Panel>
			<Panel title="Board" xstyle={styles.board}>
				{settings.isError ? (
					<ErrorText error={settings.error} />
				) : settings.isPending ? (
					<Text color="secondary">Loading board settings…</Text>
				) : (
					<BoardForm settings={settings.data} />
				)}
			</Panel>
		</HStack>
	);
}
