import type { DisplaySettings, SceneName } from '@lithium/ui'
import type { Repeat } from '../queue'
import type { Background } from '../types'

const KEY = 'lithium.prefs'

const defaults = {
	volume: 1,
	repeat: 'off' as Repeat,
	shuffle: false,
	/** 歌曲、專輯與播放清單頁目前瀏覽的來源 */
	source: 'local',
	mode: 'stage' as DisplaySettings['mode'],
	artLyrics: true,
	brightness: 0.8,
	scene: 'flame' as SceneName,
	/** null 代表用專輯封面 */
	background: null as Background | null,
	backgroundBlur: 0,
	onlineLyrics: true
}

function load(): typeof defaults {
	try {
		return { ...defaults, ...JSON.parse(localStorage.getItem(KEY) ?? '{}') }
	} catch {
		return defaults
	}
}

export const prefs = $state(load())

$effect.root(() => {
	$effect(() => localStorage.setItem(KEY, JSON.stringify(prefs)))
})
