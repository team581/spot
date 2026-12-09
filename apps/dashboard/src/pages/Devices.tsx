import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { HStack } from '@astryxdesign/core/HStack';
import { Icon } from '@astryxdesign/core/Icon';
import { Section } from '@astryxdesign/core/Section';
import { Table, TableBody, TableCell, TableHeader, TableHeaderCell, TableRow } from '@astryxdesign/core/Table';
import { Text } from '@astryxdesign/core/Text';
import { TextInput } from '@astryxdesign/core/TextInput';
import { VStack } from '@astryxdesign/core/VStack';
import { useForm, useSelector } from '@tanstack/react-form';
import { TriangleAlert } from 'lucide-react';
import { useState } from 'react';
import type { CameraConfig, DeviceStatus } from '../api';
import type { Json } from '../overrides';
import { $api, useConfig, useDevices, useEditOverrides } from '../queries';
import { ErrorText, Page, Panel } from '../components/common';
import { common } from '../components/common.stylex';

const defaultMode = '1280x800@120';

function Assign({
	device: d,
	cameras,
	shared,
	edit,
}: {
	device: DeviceStatus;
	cameras: Record<string, CameraConfig>;
	shared: boolean;
	edit: ReturnType<typeof useEditOverrides>;
}) {
	const form = useForm({
		defaultValues: { name: d.camera ?? '' },
		onSubmit: ({ value }) => {
			// Enter submits even while the button only looks disabled, so it can show why in a tooltip.
			if (disabledReason) {
				return;
			}
			assign(value.name.trim());
		},
	});
	const name = useSelector(form.store, (state) => state.values.name).trim();
	const disabledReason = edit.isPending
		? 'Wait for the current assignment to finish.'
		: d.serial
			? shared && !d.port
				? 'A shared serial needs a USB port to tell devices apart.'
				: name
					? undefined
					: 'Enter a camera name to assign.'
			: 'Set a device serial before assigning it.';
	const assign = (camera: string) => {
		const changes: [string[], Json][] = [];
		const select = (key: string, current: CameraConfig | undefined, serial: string, port: string | null) => {
			changes.push([['cameras', key, 'serial'], serial]);
			if (port != null || current?.port != null) {
				changes.push([['cameras', key, 'port'], port]);
			}
		};
		const target = cameras[camera];
		// The device's current camera must let go of it, or two names would claim one device.
		const old = d.camera === camera ? undefined : d.camera;
		const previous = old ? cameras[old] : undefined;
		if (old && previous && target) {
			// Swap, so fixing two cameras assigned to each other's names takes one assignment.
			select(old, previous, target.serial, target.port ?? null);
		} else if (old && previous) {
			// Rename, keeping the camera's settings.
			changes.push([['cameras', camera], previous], [['cameras', old], null]);
		} else if (!target && !d.modes.includes(defaultMode) && d.modes[0]) {
			// New cameras default to a mode this device may not support.
			changes.push([['cameras', camera, 'mode'], d.modes[0]]);
		}
		// The port only tells apart cameras that share a serial.
		select(camera, target ?? previous, d.serial!, shared ? d.port! : null);
		edit.set(changes);
	};
	return (
		<form
			onSubmit={(e) => {
				e.preventDefault();
				void form.handleSubmit();
			}}
		>
			<HStack vAlign="center" gap={2} width="max-content">
				<form.Field name="name">
					{(field) => (
						<TextInput
							size="sm"
							width="10rem"
							htmlName={field.name}
							label="Camera name"
							isLabelHidden
							placeholder="Camera name"
							autoComplete="off"
							data-1p-ignore
							data-bwignore="true"
							data-lpignore="true"
							value={field.state.value}
							onBlur={field.handleBlur}
							onChange={field.handleChange}
							// TextInput forwards native input attributes but doesn't type `list`, which links the camera-name suggestions.
							// oxlint-disable-next-line react/jsx-props-no-spreading -- See above
							{...{ list: 'camera-names' }}
						/>
					)}
				</form.Field>
				<Button label="Assign" size="sm" type="submit" isDisabled={Boolean(disabledReason)} tooltip={disabledReason} />
			</HStack>
		</form>
	);
}

const serialPattern = /^[A-Za-z0-9]{1,48}$/;

/** Writes a new serial to a SWYFT camera's flash. It applies once the camera is replugged. */
function SetSerial({ device: d }: { device: DeviceStatus }) {
	const [open, setOpen] = useState(false);
	const [written, setWritten] = useState<string>();
	const write = $api.useMutation('post', '/api/devices/serial', {
		onSuccess: (_, { body }) => {
			setWritten(body.serial);
			setOpen(false);
		},
	});
	const form = useForm({
		defaultValues: { serial: '' },
		onSubmit: ({ value }) => {
			// Enter submits even while the button only looks disabled, so it can show why in a tooltip.
			if (disabledReason) {
				return;
			}
			write.mutate({ body: { path: d.path, serial: value.serial } });
		},
	});
	const serial = useSelector(form.store, (state) => state.values.serial);
	const serialError = serial && !serialPattern.test(serial) ? 'Use only letters and digits.' : undefined;
	const disabledReason = write.isPending
		? 'Wait for the serial write to finish.'
		: serial
			? serialError
			: 'Enter a new serial.';
	return (
		<>
			<Button
				label="Set serial"
				variant="ghost"
				size="sm"
				onClick={() => {
					form.reset();
					write.reset();
					setOpen(true);
				}}
			/>
			<Dialog isOpen={open} onOpenChange={setOpen} purpose="form" padding={4}>
				<form
					onSubmit={(e) => {
						e.preventDefault();
						void form.handleSubmit();
					}}
				>
					<VStack gap={4}>
						<DialogHeader
							title={
								<Text type="inherit" color="inherit" xstyle={common.wrap}>
									Set {d.path} serial
								</Text>
							}
							subtitle="Pauses capture. Replug to apply, then reassign."
							hasDivider={false}
						/>
						<form.Field name="serial">
							{(field) => (
								<TextInput
									htmlName={field.name}
									label="New serial"
									isLabelHidden
									placeholder="FRONT"
									autoComplete="off"
									data-1p-ignore
									data-bwignore="true"
									data-lpignore="true"
									// TextInput forwards native input attributes but doesn't type `maxLength`.
									// oxlint-disable-next-line react/jsx-props-no-spreading -- See above
									{...{ maxLength: 48 }}
									value={field.state.value}
									onBlur={field.handleBlur}
									onChange={field.handleChange}
									status={serialError ? { type: 'error', message: serialError } : undefined}
									statusVariant="detached"
								/>
							)}
						</form.Field>
						{serialError ? null : <ErrorText error={write.error} />}
						<HStack hAlign="end" gap={2}>
							<Button
								label="Cancel"
								variant="ghost"
								isDisabled={write.isPending}
								tooltip={write.isPending ? 'Wait for the serial write to finish.' : undefined}
								onClick={() => {
									setOpen(false);
								}}
							/>
							<Button
								label={write.isPending ? 'Writing…' : 'Write'}
								variant="destructive"
								type="submit"
								isDisabled={Boolean(disabledReason)}
								tooltip={disabledReason}
							/>
						</HStack>
					</VStack>
				</form>
			</Dialog>
			{written && written !== d.serial ? (
				<Text as="p" type="supporting" color="secondary">
					Replug to use {written}
				</Text>
			) : null}
		</>
	);
}

export default function Devices() {
	const { data, error, isPending } = useDevices();
	const devices = data ?? [];
	const cameras = useConfig().data?.config?.cameras ?? {};
	const edit = useEditOverrides();
	const serials = devices.map((d) => d.serial).filter(Boolean);
	const shared = new Set(serials.filter((s, i) => serials.indexOf(s) !== i));
	return (
		<Page title="Devices" contentWidth="full">
			<Section maxWidth="48rem" padding={0} variant="transparent">
				<Text as="p" color="secondary">
					Assign each connected camera to a camera name from the robot config, or a new one. Cameras are found by
					serial; cameras that share a serial are also told apart by USB port, so keep those in the same ports.
					Assignments are saved as overrides until the robot config matches.
				</Text>
			</Section>
			<ErrorText error={error} />
			{shared.size > 0 ? (
				<Banner
					status="warning"
					title={`Serial ${[...shared].join(', ')} is shared by several devices, so those cameras are also matched by USB port.`}
					description="Give them unique serials to move them between ports freely."
				/>
			) : null}
			{devices.length > 0 ? (
				<Panel padding={0}>
					<Table aria-label="Camera devices" density="compact" hasHover>
						<TableHeader>
							<TableRow>
								<TableHeaderCell>Device</TableHeaderCell>
								<TableHeaderCell>Product</TableHeaderCell>
								<TableHeaderCell>Serial</TableHeaderCell>
								<TableHeaderCell>Port</TableHeaderCell>
								<TableHeaderCell>Camera</TableHeaderCell>
								<TableHeaderCell>Assign</TableHeaderCell>
							</TableRow>
						</TableHeader>
						<TableBody>
							{devices.map((d) => {
								const isShared = d.serial != null && shared.has(d.serial);
								return (
									<TableRow key={d.path}>
										<TableCell>
											<Text type="inherit" textWrap="nowrap">
												{d.path}
											</Text>
										</TableCell>
										<TableCell>{d.product}</TableCell>
										<TableCell>
											<HStack vAlign="center" gap={2}>
												{isShared ? (
													<Icon icon={TriangleAlert} color="warning" size="sm" label="Shared serial" />
												) : null}
												<Text type="inherit" textWrap="nowrap">
													{d.serial ?? '—'}
												</Text>
												{d.serial_writable ? <SetSerial device={d} /> : null}
											</HStack>
										</TableCell>
										<TableCell>{d.port ?? '—'}</TableCell>
										<TableCell>
											{d.camera ?? (
												<Text type="inherit" color="secondary">
													Unassigned
												</Text>
											)}
										</TableCell>
										<TableCell>
											<Assign device={d} cameras={cameras} shared={isShared} edit={edit} />
										</TableCell>
									</TableRow>
								);
							})}
						</TableBody>
					</Table>
				</Panel>
			) : error ? null : (
				<Panel>
					<Text as="p">{isPending ? 'Loading camera devices…' : 'No cameras connected.'}</Text>
				</Panel>
			)}
			<ErrorText error={edit.error} />
			<datalist id="camera-names">
				{Object.keys(cameras).map((n) => (
					<option key={n} value={n} />
				))}
			</datalist>
		</Page>
	);
}
