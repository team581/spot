import { useState } from 'react';
import { useForm, useSelector } from '@tanstack/react-form';
import { z } from 'zod';
import type { Settings } from '../api';
import { $api, queryClient, useEditOverrides, useSaveSettings, useSettings, useStatus } from '../queries';
import { useCharuco, useImage } from '../live';
import { DataList, ErrorText, PageTitle, Panel } from '../components/common';
import { fmt } from '../format';
import { Button } from '@/components/ui/button';
import { Field, FieldError, FieldGroup, FieldLabel } from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { NativeSelect, NativeSelectOption } from '@/components/ui/native-select';
import type { components } from '../api.gen';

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
				const isInvalid = field.state.meta.isTouched && !field.state.meta.isValid;
				return (
					<Field data-invalid={isInvalid}>
						<FieldLabel htmlFor={field.name}>{label}</FieldLabel>
						<Input
							id={field.name}
							name={field.name}
							inputMode={inputMode}
							value={field.state.value}
							onBlur={field.handleBlur}
							onChange={(e) => {
								field.handleChange(e.target.value);
							}}
							aria-invalid={isInvalid}
						/>
						{isInvalid ? <FieldError errors={field.state.meta.errors} /> : null}
					</Field>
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
			<FieldGroup>
				<div className="grid grid-cols-2 gap-3">
					{numberField('squares_x', 'Squares across', 'numeric')}
					{numberField('squares_y', 'Squares down', 'numeric')}
					{numberField('square_size', 'Square size (mm)', 'decimal')}
					{numberField('marker_size', 'Marker size (mm)', 'decimal')}
				</div>
				<form.Field name="dictionary">
					{(field) => (
						<Field>
							<FieldLabel htmlFor={field.name}>Dictionary</FieldLabel>
							<NativeSelect
								id={field.name}
								name={field.name}
								value={field.state.value}
								onBlur={field.handleBlur}
								onChange={(e) => {
									const dictionary = dictionaries.find((d) => d === e.target.value);
									if (dictionary) {
										field.handleChange(dictionary);
									}
								}}
							>
								{dictionaries.map((d) => (
									<NativeSelectOption key={d} value={d}>
										{d.toUpperCase()}
									</NativeSelectOption>
								))}
							</NativeSelect>
						</Field>
					)}
				</form.Field>
				{preview === undefined ? null : failedPreview.preview === preview ? (
					<ErrorText error={failedPreview.error} />
				) : (
					<img
						src={preview}
						alt="Board preview"
						className="w-full rounded-md bg-white p-2"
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
				)}
				<p className="text-sm text-muted-foreground">
					Enter your board's measured sizes, and check that the preview matches it before saving.
				</p>
				<Button type="submit" className="self-start" disabled={save.isPending}>
					Save board
				</Button>
				<ErrorText error={save.error} />
			</FieldGroup>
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
		<div className="relative overflow-hidden rounded-md bg-feed" style={{ aspectRatio: `${width} / ${height}` }}>
			{image ? <img src={image} alt="" className="absolute inset-0 size-full object-contain" /> : null}
			<svg viewBox={`0 0 ${width} ${height}`} className="absolute inset-0 size-full">
				{capturedDots(session, width, height).map(({ x, y, covered }) => (
					<circle key={`${x},${y}`} cx={x} cy={y} r={width / 250} fill={covered ? '#79d6a5' : '#edc06c'} />
				))}
				{charuco?.corners.map(([x, y], i) => (
					<circle
						key={charuco.ids[i]}
						cx={x}
						cy={y}
						r={width / 120}
						fill="none"
						stroke="#8ab4f8"
						strokeWidth={3}
						vectorEffect="non-scaling-stroke"
					/>
				))}
			</svg>
		</div>
	);
}

function SessionPanel({ session }: { session: Session }) {
	const overrides = useEditOverrides();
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
	const resolution = `${session.width}x${session.height}`;
	const progress = Math.round(session.coverage.progress * 100);
	return (
		<div className="flex flex-col gap-4">
			<CalibrationView session={session} />
			<div className="flex flex-col gap-2">
				<p role="status" className="text-sm font-medium">
					{session.capturing ? session.reason || 'Show the board to the camera' : 'Capture paused'}
				</p>
				<div className="h-2 overflow-hidden rounded-full bg-muted">
					<div className="h-full bg-success" style={{ width: `${progress}%` }} />
				</div>
				<p className="text-sm text-muted-foreground">
					Coverage: {progress}% · Captured views: {session.frames.length} of at least {session.min_frames}. Views are
					captured as you move the board. Dots turn from yellow to green once an area has views at varied distances and
					tilts; keep filling yellow and empty areas, especially the edges and corners.
				</p>
			</div>
			<div className="flex flex-wrap gap-3">
				<Button
					variant={session.capturing ? 'outline' : 'default'}
					disabled={busy}
					onClick={() => {
						capturing.mutate({ ...cameraParams(session.camera), body: !session.capturing });
					}}
				>
					{session.capturing ? 'Pause capture' : 'Resume capture'}
				</Button>
				<Button
					variant="outline"
					disabled={session.frames.length < session.min_frames || busy}
					onClick={() => {
						solve.mutate(cameraParams(session.camera));
					}}
				>
					{solve.isPending ? 'Solving…' : 'Solve'}
				</Button>
				<Button
					variant="ghost"
					disabled={busy}
					onClick={() => {
						stop.mutate(cameraParams(session.camera));
					}}
				>
					End session
				</Button>
			</div>
			<ErrorText error={capturing.error ?? solve.error ?? stop.error} />
			{solution ? (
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
						<Button
							className="self-start"
							disabled={overrides.isPending}
							onClick={() => {
								overrides.set([[['cameras', session.camera, 'calibrations', resolution], solution.calibration]], {
									onSuccess: () => {
										stop.mutate(cameraParams(session.camera));
									},
								});
							}}
						>
							Apply to {session.camera} at {resolution}
						</Button>
					) : (
						<p className="text-sm text-muted-foreground">
							Resume capture for sharper views at more distances and tilts, then solve again.
						</p>
					)}
					<ErrorText error={overrides.error} />
				</Panel>
			) : null}
		</div>
	);
}

function StartPanel({ camera }: { camera: string }) {
	const start = $api.useMutation('post', '/api/calibration/{camera}', { onSuccess: setSession });
	return (
		<>
			<p className="text-sm text-muted-foreground">
				Calibrate at the mode the camera will run in. Once started, views are captured automatically as you move the
				board, so keep it flat and move it slowly.
			</p>
			<Button
				className="self-start"
				disabled={start.isPending}
				onClick={() => {
					start.mutate(cameraParams(camera));
				}}
			>
				Start calibrating {camera}
			</Button>
			<ErrorText error={start.error} />
		</>
	);
}

export default function Calibration() {
	const status = useStatus();
	const settings = useSettings();
	const cameras = status.data?.cameras ?? [];
	const [camera, setCamera] = useState('');
	const selected = cameras.some((c) => c.name === camera) ? camera : (cameras[0]?.name ?? '');
	const session = $api.useQuery('get', '/api/calibration/{camera}', cameraParams(selected), {
		enabled: Boolean(selected),
		refetchInterval: 500,
	});
	return (
		<>
			<PageTitle>Calibration</PageTitle>
			<div className="grid gap-5 lg:grid-cols-[minmax(0,2fr)_minmax(0,1fr)]">
				<Panel
					title="Camera"
					action={
						<NativeSelect
							value={selected}
							onChange={(e) => {
								setCamera(e.target.value);
							}}
						>
							{cameras.map((c) => (
								<NativeSelectOption key={c.name} value={c.name}>
									{c.name} · {c.mode}
								</NativeSelectOption>
							))}
						</NativeSelect>
					}
				>
					{selected ? (
						session.data && !session.isError ? (
							// No session is a normal state (the service answers 409), not an error.
							<SessionPanel key={session.data.camera} session={session.data} />
						) : (
							<StartPanel key={selected} camera={selected} />
						)
					) : (
						<p className="text-sm text-muted-foreground">Name a camera before calibrating it.</p>
					)}
				</Panel>
				<Panel title="Board">{settings.data ? <BoardForm settings={settings.data} /> : null}</Panel>
			</div>
		</>
	);
}
