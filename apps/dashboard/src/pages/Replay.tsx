import { useEffect, useRef, useState } from 'react';
import { Button } from '@astryxdesign/core/Button';
import { Grid } from '@astryxdesign/core/Grid';
import { Heading } from '@astryxdesign/core/Heading';
import { HStack } from '@astryxdesign/core/HStack';
import { Icon } from '@astryxdesign/core/Icon';
import { IconButton } from '@astryxdesign/core/IconButton';
import { Link } from '@astryxdesign/core/Link';
import { Selector } from '@astryxdesign/core/Selector';
import { Slider } from '@astryxdesign/core/Slider';
import { Text } from '@astryxdesign/core/Text';
import { VStack } from '@astryxdesign/core/VStack';
import { useParams } from '@tanstack/react-router';
import { Download, Pause, Play } from 'lucide-react';
import { calibrationsOf } from '../api';
import { detectionsAt, useReplay, useReplayImages, valueAt } from '../replay';
import type { Replay } from '../replay';
import { ErrorText, Page, Panel } from '../components/common';
import { CameraImage } from '../components/LiveView';
import { Field3D } from '../components/Field3D';
import { replayPage } from './Replay.stylex';

const SPEEDS = [0.1, 0.25, 0.5, 1, 2].map((speed) => ({ value: String(speed), label: `${speed}×` }));

function Player({ replay }: { replay: Replay }) {
	const [time, setTime] = useState(replay.initial);
	const [play, setPlay] = useState(false);
	const playing = play && time < replay.end;
	const [speed, setSpeed] = useState(1);
	const { images, error } = useReplayImages(replay, time);
	const config = valueAt(replay.configs, time);
	const seconds = (t: number) => ((t - replay.start) / 1e9).toFixed(2);

	useEffect(() => {
		if (!playing) {
			return undefined;
		}
		const clock = { frame: 0, last: performance.now() };
		const step = (now: number) => {
			const elapsed = (now - clock.last) * 1e6 * speed;
			clock.last = now;
			setTime((t) => Math.min(replay.end, t + elapsed));
			clock.frame = requestAnimationFrame(step);
		};
		clock.frame = requestAnimationFrame(step);
		return () => {
			cancelAnimationFrame(clock.frame);
		};
	}, [playing, speed, replay]);

	const toggle = () => {
		if (!playing && time >= replay.end) {
			setTime(replay.start);
		}
		setPlay(!playing);
	};
	const toggleRef = useRef(toggle);
	useEffect(() => {
		toggleRef.current = toggle;
	});
	useEffect(() => {
		const onKey = (event: KeyboardEvent) => {
			if (
				event.key !== ' ' ||
				(event.target instanceof Element &&
					event.target.closest('input, select, textarea, button, [role="slider"], [role="listbox"]'))
			) {
				return;
			}
			event.preventDefault();
			toggleRef.current();
		};
		addEventListener('keydown', onKey);
		return () => {
			removeEventListener('keydown', onKey);
		};
	}, []);

	return (
		<>
			<Panel>
				<HStack wrap="wrap" vAlign="center" gap={3}>
					<IconButton
						size="sm"
						variant="primary"
						onClick={toggle}
						label={playing ? 'Pause' : 'Play'}
						icon={<Icon icon={playing ? Pause : Play} />}
					/>
					<HStack width="7rem">
						<Text hasTabularNumbers>
							{seconds(time)} / {seconds(replay.end)} s
						</Text>
					</HStack>
					<Slider
						label="Playback position"
						isLabelHidden
						valueDisplay="none"
						containerXstyle={replayPage.slider}
						min={0}
						max={(replay.end - replay.start) / 1e9}
						step={0.01}
						value={(time - replay.start) / 1e9}
						onChange={(next: number) => {
							setTime(replay.start + next * 1e9);
						}}
					/>
					<Selector
						size="sm"
						label="Speed"
						isLabelHidden
						width="auto"
						options={SPEEDS}
						value={String(speed)}
						onChange={(value) => {
							setSpeed(Number(value));
						}}
					/>
				</HStack>
				<ErrorText error={error} />
			</Panel>
			<Panel title="Field" variant="card">
				<Field3D
					field={replay.fields.values.length > 0 ? valueAt(replay.fields, time) : null}
					cameras={replay.cameras.map((name) => {
						const camera = config?.cameras?.[name] ?? { serial: '' };
						return {
							calibrations: calibrationsOf(config, camera),
							config: camera,
							detections: detectionsAt(replay, name, time),
							image: images.get(name)?.bitmap,
							name,
						};
					})}
				/>
			</Panel>
			<Grid gap={6} columns={{ minWidth: 320, max: 2 }}>
				{replay.cameras.map((name) => {
					const frame = images.get(name);
					return (
						<Panel key={name} variant="card" padding={0}>
							<VStack paddingInline={4} paddingBlock={3}>
								<Heading level={4} accessibilityLevel={2}>
									{name}
								</Heading>
							</VStack>
							<CameraImage
								roll={config?.cameras?.[name]?.mount?.roll}
								image={frame?.bitmap}
								detections={frame ? detectionsAt(replay, name, frame.time, true) : undefined}
								rounded={false}
							/>
						</Panel>
					);
				})}
			</Grid>
		</>
	);
}

export default function ReplayPage() {
	const { name } = useParams({ from: '/downloads_/$name' });
	const url = `/recordings/${encodeURIComponent(name)}`;
	const { data: replay, error } = useReplay(url);
	return (
		<Page
			title={name}
			action={
				// oxlint-disable-next-line react/jsx-props-no-spreading -- Button forwards native anchor attributes in link mode but only types button attributes.
				<Button as="a" href={url} label="Download" icon={<Icon icon={Download} />} {...{ download: true }} />
			}
		>
			<Text as="p">
				<Link href="/downloads" type="inherit">
					All recordings
				</Link>
			</Text>
			<ErrorText error={error} />
			{replay ? (
				replay.cameras.length > 0 ? (
					<Player key={name} replay={replay} />
				) : (
					<Text as="p" color="secondary">
						This recording has no camera data.
					</Text>
				)
			) : error ? null : (
				<Text as="p" color="secondary">
					Loading recording…
				</Text>
			)}
		</Page>
	);
}
