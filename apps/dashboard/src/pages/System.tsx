import { Link } from '@astryxdesign/core/Link';
import { Grid, GridSpan } from '@astryxdesign/core/Grid';
import { Table, pixel, proportional } from '@astryxdesign/core/Table';
import type { TableColumn } from '@astryxdesign/core/Table';
import { Text } from '@astryxdesign/core/Text';
import type { components } from '../api.gen';
import { useDevices, useStatus, useSystem } from '../queries';
import { BuildVersion, DataList, ErrorText, Page, Panel, StateBadge } from '../components/common';
import { commitDate, fmt } from '../format';

const percent = (value: number | null | undefined) => (value == null ? '—' : `${fmt(value, 0)}%`);

interface CameraRow extends Record<string, unknown> {
	id: string;
	name: string;
	status?: components['schemas']['CameraStatus'];
}

const CAMERA_COLUMNS: TableColumn<CameraRow>[] = [
	{ key: 'name', header: 'Camera', width: proportional(1, { minWidth: 80 }) },
	{
		key: 'state',
		header: 'State',
		width: proportional(1.5, { minWidth: 120 }),
		renderCell: (c) => (c.status ? <StateBadge state={c.status.state} /> : <Link href="/">Unassigned</Link>),
	},
	{ key: 'fps', header: 'FPS', width: pixel(60), align: 'end', renderCell: (c) => fmt(c.status?.fps) },
	{
		key: 'capture_fps',
		header: 'Capture FPS',
		width: pixel(100),
		align: 'end',
		renderCell: (c) => fmt(c.status?.capture_fps),
	},
	{
		key: 'dropped_frames',
		header: 'Dropped frames',
		width: pixel(136),
		align: 'end',
		renderCell: (c) => c.status?.dropped_frames ?? '—',
	},
];

function uptime(seconds: number | null | undefined) {
	if (seconds == null) {
		return '—';
	}
	const h = Math.floor(seconds / 3600);
	const m = Math.floor((seconds % 3600) / 60);
	return h ? `${h} h ${m} min` : `${m} min`;
}

export default function System() {
	const { data: system, error } = useSystem();
	const status = useStatus().data;
	const devices = useDevices();
	const cameras: CameraRow[] = [
		...(status?.cameras ?? []).map((c) => ({ id: `camera:${c.name}`, name: c.name, status: c })),
		...(devices.data ?? [])
			.filter((d) => !d.camera)
			.map((d) => ({
				id: d.path,
				name: d.serial ? `Serial ${d.serial} · ${d.port ?? d.path}` : d.path,
			})),
	];
	return (
		<Page title="System">
			<ErrorText error={error} />
			<Grid gap={6} columns={{ minWidth: 320, max: 2 }}>
				<Panel title="Jetson">
					<DataList
						values={{
							CPU: percent(system?.cpu_percent),
							GPU: percent(system?.gpu_percent),
							Memory: percent(system?.memory_percent),
							Disk: percent(system?.disk_percent),
							Fan: system?.fan_rpm == null ? '—' : `${fmt(system.fan_rpm, 0)} RPM`,
							Uptime: uptime(system?.uptime_s),
							Version:
								status?.version || status?.revision ? (
									<BuildVersion version={status.version} revision={status.revision} />
								) : (
									'—'
								),
							'Commit date': status?.commit_time == null ? '—' : commitDate(status.commit_time),
						}}
					/>
				</Panel>
				<Panel title="Temperatures">
					{system?.temperatures.length ? (
						<DataList values={Object.fromEntries(system.temperatures.map((t) => [t.name, `${fmt(t.celsius)} °C`]))} />
					) : (
						<Text as="p" color="secondary">
							No temperature sensors
						</Text>
					)}
				</Panel>
				{system?.power.length ? (
					<Panel title="Power">
						<DataList
							values={Object.fromEntries(system.power.map((r) => [r.name, `${fmt(r.volts, 2)} V · ${fmt(r.watts)} W`]))}
						/>
					</Panel>
				) : null}
				<GridSpan columns="full">
					<Panel title="Cameras" padding={0}>
						<ErrorText error={devices.error} />
						<Table
							aria-label="Cameras"
							data={cameras}
							idKey="id"
							density="compact"
							hasHover
							emptyState={false}
							columns={CAMERA_COLUMNS}
						/>
					</Panel>
				</GridSpan>
			</Grid>
		</Page>
	);
}
