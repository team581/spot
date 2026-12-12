import createClient from 'openapi-fetch';
import type { components, paths } from './api.gen';

type Schemas = components['schemas'];
export type CameraState = Schemas['CameraState'];
export type DeviceStatus = Schemas['DeviceStatus'];
export type CameraConfig = Schemas['CameraConfig'];
export type Calibration = Schemas['Calibration'];
export type RobotConfig = Schemas['RobotConfig'];
export type FieldView = Schemas['FieldView'];
export type ControlRange = Schemas['ControlRange'];
export type NetworkStatus = Schemas['NetworkStatus'];
export type AddressMode = Schemas['AddressMode'];
export type Settings = Schemas['Settings'];

/** Where a camera's calibrations live: under its device's serial, and its port when it has one. */
export const calibrationsPath = ({ serial, port }: CameraConfig) =>
	port ? ['devices', serial, 'ports', port, 'calibrations'] : ['devices', serial, 'calibrations'];

/** A camera's calibrations keyed by resolution, read from its device's entry. */
export function calibrationsOf(config: RobotConfig | null | undefined, { serial, port }: CameraConfig) {
	const device = config?.devices?.[serial];
	return (port ? device?.ports?.[port] : device)?.calibrations ?? {};
}

export const client = createClient<paths>();
// Failed requests reject with the service's error text, including ones with an empty body.
client.use({
	async onResponse({ response }) {
		if (!response.ok) {
			throw new Error((await response.text()) || `HTTP ${response.status}`);
		}
	},
});
