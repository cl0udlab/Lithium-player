import type { TrackInfo } from '../types'
import type { SceneName } from '../stage/renderer'
import type { LyricLine } from '../utils/lyrics'

export interface Playback {
	track: TrackInfo | null
	lines: LyricLine[]
	activeIndex: number
	currentTime: number
	totalTime: number
	progress: number
	isPlaying: boolean
	coverSmall: string | null
	coverLarge: string | null
	/** 沒有歌詞可以顯示時的說明，省略時依載入狀態決定 */
	lyricsMessage?: string
}

export interface DisplaySettings {
	mode: 'lyrics' | 'art' | 'stage'
	/** 有給才能使用 stage 模式 */
	scene?: SceneName
	artLyrics: boolean
	/** null 表示使用專輯封面 */
	background: { url: string; type: 'image' | 'video' } | null
	brightness: number
	/** 背景模糊 (px)，省略時依顯示模式決定 */
	blur?: number
}
