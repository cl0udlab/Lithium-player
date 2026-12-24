export function formatRate(hz: number): string {
	return `${Number((hz / 1000).toFixed(1))} kHz`
}

export function formatQuality(info: {
	codec?: string | null
	bits?: number | null
	sampleRate?: number | null
	bitrate?: number | null
}): string {
	return [
		info.codec?.toUpperCase(),
		info.bits ? `${info.bits} bit` : null,
		info.sampleRate ? formatRate(info.sampleRate) : null,
		info.bitrate ? `${info.bitrate} kbps` : null
	]
		.filter(Boolean)
		.join(' · ')
}
