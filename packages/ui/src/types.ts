export interface TrackInfo {
	title: string
	artist: string
	/** null / undefined 表示歌詞還在載入 */
	lyrics?: string | null
}

export interface TrackRow {
	title: string
	artist: string
	album?: string | null
	duration?: number | null
}

export type IconComponent = typeof import('lucide-svelte').Music
