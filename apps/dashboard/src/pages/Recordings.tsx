import { Link } from '@astryxdesign/core/Link';
import { Table } from '@astryxdesign/core/Table';
import type { TableColumn } from '@astryxdesign/core/Table';
import { Text } from '@astryxdesign/core/Text';
import { useRouter } from '@tanstack/react-router';
import type { components } from '../api.gen';
import { useRecordings } from '../queries';
import { ErrorText, Page, Panel } from '../components/common';

export default function Recordings() {
	const { data: recordings, error } = useRecordings();
	const router = useRouter();
	return (
		<Page title="Recordings">
			<ErrorText error={error} />
			{recordings?.length ? (
				<Panel padding={0}>
					<Table
						aria-label="Recordings"
						data={recordings}
						idKey="name"
						density="compact"
						hasHover
						columns={
							[
								{
									key: 'name',
									header: 'Name',
									renderCell: (r) => (
										<Link as="a" href={`/recordings/${encodeURIComponent(r.name)}`} download type="inherit">
											{r.name}
										</Link>
									),
								},
								{ key: 'bytes', header: 'Size', align: 'end', renderCell: (r) => `${(r.bytes / 1e6).toFixed(1)} MB` },
								{
									key: 'modified',
									header: 'Finished',
									renderCell: (r) => new Date(r.modified * 1000).toLocaleString(),
								},
								{
									key: 'replay',
									header: '',
									align: 'end',
									renderCell: (r) => (
										<Link
											href={router.buildLocation({ to: '/downloads/$name', params: { name: r.name } }).href}
											type="inherit"
										>
											Replay
										</Link>
									),
								},
							] satisfies TableColumn<components['schemas']['Recording']>[]
						}
					/>
				</Panel>
			) : error ? null : (
				<Panel>
					<Text as="p" color="secondary">
						{recordings ? 'No recordings yet. Spot records matches and robot enables.' : 'Loading…'}
					</Text>
				</Panel>
			)}
		</Page>
	);
}
