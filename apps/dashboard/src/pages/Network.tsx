import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { FormLayout } from '@astryxdesign/core/FormLayout';
import { Grid } from '@astryxdesign/core/Grid';
import { HStack } from '@astryxdesign/core/HStack';
import { Selector } from '@astryxdesign/core/Selector';
import { TextInput } from '@astryxdesign/core/TextInput';
import { useForm, useSelector } from '@tanstack/react-form';
import { z } from 'zod';
import type { AddressMode, NetworkStatus, Settings } from '../api';
import { $api, queryClient, useNetwork, useSaveSettings, useSettings } from '../queries';
import { DataList, ErrorText, Page, Panel } from '../components/common';

const settingsSchema = z.object({
	team: z
		.string()
		.trim()
		.regex(/^\d*$/, 'Enter a team number, or leave it blank.')
		.transform((team) => (team ? Number(team) : null)),
	server: z
		.string()
		.trim()
		.transform((server) => server || null),
});

function SettingsForm({ settings }: { settings: Settings }) {
	const save = useSaveSettings();
	const form = useForm({
		defaultValues: { team: settings.team?.toString() ?? '', server: settings.nt_server ?? '' },
		validators: { onSubmit: settingsSchema },
		onSubmit: ({ value }) => {
			const { team, server } = settingsSchema.parse(value);
			save.mutate({ body: { ...settings, nt_server: server, team } });
		},
	});
	return (
		<form
			aria-label="Robot settings"
			onSubmit={(e) => {
				e.preventDefault();
				void form.handleSubmit();
			}}
		>
			<FormLayout>
				<form.Field name="team">
					{(field) => {
						const isInvalid = field.state.meta.isTouched && !field.state.meta.isValid;
						return (
							<TextInput
								label="Team number"
								htmlName={field.name}
								autoComplete="off"
								data-1p-ignore
								data-bwignore="true"
								data-lpignore="true"
								inputMode="numeric"
								value={field.state.value}
								onBlur={field.handleBlur}
								onChange={field.handleChange}
								status={isInvalid ? { type: 'error', message: field.state.meta.errors[0]?.message } : undefined}
							/>
						);
					}}
				</form.Field>
				<form.Field name="server">
					{(field) => (
						<TextInput
							label="NetworkTables server"
							htmlName={field.name}
							autoComplete="off"
							data-1p-ignore
							data-bwignore="true"
							data-lpignore="true"
							placeholder="Robot address from the team number"
							value={field.state.value}
							onBlur={field.handleBlur}
							onChange={field.handleChange}
						/>
					)}
				</form.Field>
				<HStack vAlign="center" gap={2} wrap="wrap">
					<Button
						label="Save"
						variant="primary"
						type="submit"
						isDisabled={save.isPending}
						tooltip={save.isPending ? 'Wait for the current save to finish.' : undefined}
					/>
					<ErrorText error={save.error} />
				</HStack>
			</FormLayout>
		</form>
	);
}

const ethernetSchema = z
	.object({ mode: z.enum(['automatic', 'static']), address: z.string().trim() })
	.refine(({ mode, address }) => mode === 'automatic' || z.ipv4().safeParse(address).success, {
		message: 'Enter an IPv4 address, like 10.5.81.12.',
		path: ['address'],
	});

function EthernetForm({
	network,
	apply,
}: {
	network: NetworkStatus;
	apply: (mode: AddressMode, address: string) => void;
}) {
	const form = useForm({
		defaultValues: { mode: network.mode, address: network.address },
		validators: { onSubmit: ethernetSchema },
		onSubmit: ({ value }) => {
			const { mode, address } = ethernetSchema.parse(value);
			apply(mode, address);
		},
	});
	const mode = useSelector(form.store, (state) => state.values.mode);
	return (
		<form
			aria-label="Ethernet settings"
			onSubmit={(e) => {
				e.preventDefault();
				void form.handleSubmit();
			}}
		>
			<FormLayout>
				<form.Field name="mode">
					{(field) => (
						<Selector
							label="Addressing"
							htmlName={field.name}
							width="100%"
							options={[
								{ value: 'automatic', label: 'Automatic (DHCP)' },
								{ value: 'static', label: 'Static' },
							]}
							value={field.state.value}
							onChange={(value) => {
								if (value === 'automatic' || value === 'static') {
									field.handleChange(value);
								}
							}}
						/>
					)}
				</form.Field>
				{mode === 'static' ? (
					<form.Field name="address">
						{(field) => {
							const isInvalid = field.state.meta.isTouched && !field.state.meta.isValid;
							return (
								<TextInput
									label="Static address"
									htmlName={field.name}
									autoComplete="off"
									data-1p-ignore
									data-bwignore="true"
									data-lpignore="true"
									placeholder="10.5.81.12"
									value={field.state.value}
									onBlur={field.handleBlur}
									onChange={field.handleChange}
									status={isInvalid ? { type: 'error', message: field.state.meta.errors[0]?.message } : undefined}
								/>
							);
						}}
					</form.Field>
				) : null}
				<HStack vAlign="center" gap={2} wrap="wrap">
					<Button label="Try change" variant="primary" type="submit" />
				</HStack>
			</FormLayout>
		</form>
	);
}

const onSuccess = (data: NetworkStatus) =>
	queryClient.setQueryData($api.queryOptions('get', '/api/network').queryKey, data);

function Ethernet() {
	const { data: network, error } = useNetwork();
	const apply = $api.useMutation('post', '/api/network', { onSuccess });
	const confirm = $api.useMutation('post', '/api/network/confirm', { onSuccess });
	const revert = $api.useMutation('post', '/api/network/revert', { onSuccess });
	if (!network) {
		return <Panel title="Ethernet">{error ? <ErrorText error={error} /> : 'Loading…'}</Panel>;
	}
	const { pending } = network;
	return (
		<Panel title="Ethernet">
			<DataList
				values={{
					Link: network.connected ? 'Connected' : 'No cable',
					Addressing: network.mode === 'static' ? `Static ${network.address}` : 'Automatic',
					Addresses: network.addresses.join(', ') || '—',
					'Maintenance address': network.maintenance_address,
				}}
			/>
			{pending ? (
				<Banner
					status="info"
					title={`Trying ${pending.mode === 'static' ? `static ${pending.address}` : 'automatic addressing'}`}
					description={`Rolls back in ${pending.remaining_s} s unless confirmed. If this page stops responding, reconnect at ${network.maintenance_address}.`}
					collapsible={false}
				>
					<HStack vAlign="center" gap={2} wrap="wrap">
						<Button
							label="Confirm"
							variant="primary"
							size="sm"
							onClick={() => {
								confirm.mutate({});
							}}
						/>
						<Button
							label="Revert"
							size="sm"
							onClick={() => {
								revert.mutate({});
							}}
						/>
					</HStack>
				</Banner>
			) : (
				<EthernetForm
					key={network.mode + network.address}
					network={network}
					apply={(mode, address) => {
						apply.mutate({ body: mode === 'static' ? { address, mode } : { mode } });
					}}
				/>
			)}
			<ErrorText error={apply.error ?? confirm.error ?? revert.error} />
		</Panel>
	);
}

export default function Network() {
	const { data: settings, error } = useSettings();
	return (
		<Page title="Network">
			<Grid columns={{ minWidth: 280, max: 2 }} gap={6} align="start">
				<Panel title="Robot">
					<ErrorText error={error} />
					{settings ? <SettingsForm key={JSON.stringify(settings)} settings={settings} /> : null}
				</Panel>
				<Ethernet />
			</Grid>
		</Page>
	);
}
