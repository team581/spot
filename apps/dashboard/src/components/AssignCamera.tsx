import { Button } from '@astryxdesign/core/Button';
import { HStack } from '@astryxdesign/core/HStack';
import { TextInput } from '@astryxdesign/core/TextInput';
import { useForm, useSelector } from '@tanstack/react-form';
import type { CameraConfig, DeviceStatus } from '../api';
import type { Json } from '../overrides';
import type { useEditOverrides } from '../queries';

export function sharedSerials(devices: DeviceStatus[]) {
	const serials = devices.map((d) => d.serial).filter(Boolean);
	return new Set(serials.filter((s, i) => serials.indexOf(s) !== i));
}

const defaultMode = '1280x800@120';

export function AssignCamera({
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
