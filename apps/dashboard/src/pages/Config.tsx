import { AlertDialog } from '@astryxdesign/core/AlertDialog';
import * as stylex from '@stylexjs/stylex';
import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { HStack } from '@astryxdesign/core/HStack';
import { Table, TableBody, TableCell, TableHeader, TableHeaderCell, TableRow } from '@astryxdesign/core/Table';
import { Text } from '@astryxdesign/core/Text';
import { TextArea } from '@astryxdesign/core/TextArea';
import { useRef, useState } from 'react';
import { diffOverrides, overridesFor, parseOverrides } from '../overrides';
import type { Json, Overrides } from '../overrides';
import { useConfig, useEditOverrides } from '../queries';
import { DataList, ErrorText, Page, Panel } from '../components/common';
import { common } from '../components/common.stylex';
import { styles } from './Config.stylex';

const show = (value: Json | undefined) => (
	<Text type="code" size="sm" textWrap="nowrap" color={value == null ? 'secondary' : undefined}>
		{value === undefined ? 'unset' : value === null ? 'removed' : JSON.stringify(value)}
	</Text>
);

function robotConfig(toml: string | null | undefined) {
	try {
		return toml ? parseOverrides(toml) : undefined;
	} catch {
		// The rejection reason is shown with the config error.
		return undefined;
	}
}

function Merged({ toml }: { toml: string }) {
	const area = useRef<HTMLTextAreaElement>(null);
	const [copied, setCopied] = useState('');
	const copy = async () => {
		try {
			await navigator.clipboard.writeText(toml);
			setCopied('Copied');
		} catch {
			// The clipboard API needs a secure context, which Spot's plain HTTP address is not.
			area.current?.select();
			setCopied('Selected, press Ctrl+C to copy');
		}
	};
	return (
		<Panel
			title="Merged config"
			action={
				<HStack vAlign="center" gap={2} wrap="wrap">
					<span role="status">
						<Text type="supporting" color="secondary">
							{copied}
						</Text>
					</span>
					<Button
						label="Copy"
						size="sm"
						onClick={() => void copy()}
						isDisabled={!toml}
						tooltip={toml ? undefined : 'No merged config to copy.'}
					/>
				</HStack>
			}
		>
			<Text as="p" color="secondary">
				The robot config with overrides applied. Copy it into robot code.
			</Text>
			<TextArea
				ref={area}
				label="Merged config"
				isLabelHidden
				isReadOnly
				value={toml}
				onFocus={(e) => {
					e.target.select();
				}}
				rows={16}
				controlClassName={stylex.props(styles.toml).className}
			/>
		</Panel>
	);
}

function Paste({ robot, edit }: { robot: Json | undefined; edit: ReturnType<typeof useEditOverrides> }) {
	const [text, setText] = useState('');
	const [parseError, setParseError] = useState('');
	const [error, setError] = useState<Error | null>(null);
	const disabledReason = edit.isPending
		? 'Wait for the current config update to finish.'
		: text.trim()
			? undefined
			: 'Paste TOML to apply.';
	const apply = () => {
		let target: Overrides;
		setError(null);
		try {
			target = parseOverrides(text);
		} catch (error_) {
			setParseError(error_ instanceof Error ? error_.message : String(error_));
			return;
		}
		setParseError('');
		edit.mutate(() => overridesFor(robot, target), {
			onError: setError,
			onSuccess: () => {
				setText('');
			},
		});
	};
	return (
		<Panel
			title="Paste config"
			action={
				<Button
					label="Apply"
					variant="primary"
					size="sm"
					isDisabled={Boolean(disabledReason)}
					tooltip={disabledReason}
					onClick={apply}
				/>
			}
		>
			<Text as="p" color="secondary">
				Replace the config with TOML. It's saved as overrides, so discarding them returns to the robot config.
			</Text>
			<TextArea
				label="Paste config"
				isLabelHidden
				autoComplete="off"
				data-1p-ignore
				data-bwignore="true"
				data-lpignore="true"
				value={text}
				onChange={(value) => {
					setText(value);
					setParseError('');
				}}
				placeholder="Paste a spot.toml"
				rows={8}
				status={parseError ? { type: 'error', message: parseError } : undefined}
				statusVariant="detached"
				controlClassName={stylex.props(styles.toml).className}
			/>
			<ErrorText error={error} />
		</Panel>
	);
}

export default function Config() {
	const { data: view, error } = useConfig();
	const edit = useEditOverrides();
	const [discarding, setDiscarding] = useState(false);
	const robot = robotConfig(view?.robot_config);
	// oxlint-disable-next-line typescript/no-unsafe-type-assertion -- The backend returns JSON overrides validated against the robot config schema.
	const differences = diffOverrides(robot, (view?.overrides ?? {}) as Overrides);
	const discardDisabledReason = edit.isPending
		? 'Wait for the current config update to finish.'
		: differences.length === 0
			? 'No overrides to discard.'
			: undefined;
	return (
		<Page title="Config">
			<ErrorText error={error} />
			{view?.error ? (
				<Banner
					status="error"
					title="Config rejected"
					description={
						<Text type="inherit" color="inherit" xstyle={common.error}>
							{view.error}
						</Text>
					}
				/>
			) : null}
			<Panel title="Source">
				<DataList
					values={{
						'Robot config': view?.robot_config_live
							? 'Live from the robot'
							: view?.robot_config
								? 'Cached from the last robot connection'
								: 'None received',
						'Field layout': view?.field_layout ? `${view.field_layout.tags.length} tags` : 'None',
					}}
				/>
			</Panel>
			<Panel
				title="Overrides"
				padding={0}
				action={
					<Button
						label="Discard overrides"
						variant="destructive"
						size="sm"
						isDisabled={Boolean(discardDisabledReason)}
						tooltip={discardDisabledReason}
						onClick={() => {
							setDiscarding(true);
						}}
					/>
				}
			>
				{differences.length > 0 ? (
					<Table aria-label="Overrides" density="compact" hasHover>
						<TableHeader>
							<TableRow>
								<TableHeaderCell>Key</TableHeaderCell>
								<TableHeaderCell>Robot config</TableHeaderCell>
								<TableHeaderCell>Override</TableHeaderCell>
							</TableRow>
						</TableHeader>
						<TableBody>
							{differences.map((d) => (
								<TableRow key={d.path}>
									<TableCell>
										<Text type="code" size="sm" textWrap="nowrap">
											{d.path}
										</Text>
									</TableCell>
									<TableCell>{show(d.before)}</TableCell>
									<TableCell>{show(d.after)}</TableCell>
								</TableRow>
							))}
						</TableBody>
					</Table>
				) : (
					<Text as="p" color="secondary">
						No overrides. Spot is using the robot config as is.
					</Text>
				)}
				<ErrorText error={edit.error} />
			</Panel>
			<AlertDialog
				isOpen={discarding}
				onOpenChange={setDiscarding}
				title="Discard all dashboard overrides?"
				description="Spot will go back to using the robot config as is."
				actionLabel="Discard overrides"
				onAction={() => {
					edit.mutate(() => ({}));
					setDiscarding(false);
				}}
			/>
			{view ? <Merged toml={view.merged} /> : null}
			<Paste robot={robot} edit={edit} />
		</Page>
	);
}
