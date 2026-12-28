import type { StyleXStyles } from '@stylexjs/stylex';
import { useId } from 'react';
import { useDetections, useImage } from '../live';
import type { Detections } from '../detections';
import { useConfig } from '../queries';
import { MediaFrame } from './MediaFrame';

/** The camera's live image with tag outlines, green where the tag contributed to the pose. */
export function LiveView({ camera, rounded, xstyle }: { camera: string; rounded?: boolean; xstyle?: StyleXStyles }) {
	const roll = useConfig().data?.config?.cameras?.[camera]?.mount?.roll;
	return (
		<CameraImage
			roll={roll}
			image={useImage(camera)}
			detections={useDetections(camera)}
			rounded={rounded}
			xstyle={xstyle}
		/>
	);
}

/** A camera image with tag outlines, green where the tag contributed to the pose. */
export function CameraImage({
	image,
	roll = 0,
	detections: d,
	rounded,
	xstyle,
}: {
	roll?: number;
	image: string | ImageBitmap | undefined;
	detections: Detections | undefined;
	rounded?: boolean;
	xstyle?: StyleXStyles;
}) {
	// Positive WPILib roll turns the camera's up axis clockwise as seen from behind it.
	const rotation = roll % 90 === 0 ? roll % 360 : 0;
	const sideways = rotation % 180 !== 0;
	const { width, height } = d ?? { width: 16, height: 10 };
	const [viewWidth, viewHeight] = sideways ? [height, width] : [width, height];
	const clipPrefix = useId();
	return (
		<MediaFrame
			ratio={viewWidth / viewHeight}
			rounded={rounded}
			xstyle={xstyle}
			message={image ? undefined : 'Waiting for image'}
		>
			<svg viewBox={`0 0 ${viewWidth} ${viewHeight}`} aria-hidden="true">
				<g
					transform={`translate(${viewWidth / 2} ${viewHeight / 2}) rotate(${rotation}) translate(${-width / 2} ${-height / 2})`}
				>
					{typeof image === 'string' ? (
						<image href={image} width={width} height={height} />
					) : image ? (
						<foreignObject width={width} height={height}>
							<canvas
								width={width}
								height={height}
								ref={(canvas) => {
									canvas?.getContext('2d')?.drawImage(image, 0, 0, width, height);
								}}
							/>
						</foreignObject>
					) : null}
					{d?.tags.map((tag, index) => {
						const points = tag.corners.join(' ');
						const clipId = `${clipPrefix}-${index}`;
						const [x, y] = tag.corners[3] ?? [0, 0];
						const color = tag.used ? 'var(--color-icon-success)' : 'var(--color-icon-warning)';
						return (
							<g key={`${tag.id}:${points}`}>
								{/* Cut the tag out of the clip area so only the outer half of the stroke is visible. */}
								<clipPath id={clipId}>
									<path clipRule="evenodd" d={`M0 0H${d.width}V${d.height}H0Z M${points}Z`} />
								</clipPath>
								<polygon
									points={points}
									fill="none"
									stroke={color}
									strokeWidth={4}
									vectorEffect="non-scaling-stroke"
									clipPath={`url(#${clipId})`}
								/>
								<text
									transform={`translate(${x} ${y}) rotate(${-rotation})`}
									y={-8}
									fill={color}
									fontSize={d.height / 25}
									fontWeight={600}
								>
									{tag.id}
								</text>
							</g>
						);
					})}
				</g>
			</svg>
		</MediaFrame>
	);
}
