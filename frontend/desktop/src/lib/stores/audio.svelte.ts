import { toast } from '@lithium/ui'
import { invoke, message } from '../api'
import type { AudioDevice, AudioSettings } from '../types'
import { player } from './player.svelte'

/** 拖動滑桿時不要每一格都重開裝置 */
const APPLY_DELAY = 250

class Audio {
	settings = $state<AudioSettings>()
	devices = $state.raw<AudioDevice[]>([])
	#timer: ReturnType<typeof setTimeout> | undefined

	async load() {
		this.settings = await invoke<AudioSettings>('audio_settings')
	}
	async loadDevices() {
		this.devices = await invoke<AudioDevice[]>('audio_devices')
	}
	patch(change: Partial<AudioSettings>) {
		if (!this.settings) return
		const streamChanged = 'maxBitrate' in change || 'transcodeFormat' in change
		Object.assign(this.settings, change)
		clearTimeout(this.#timer)
		this.#timer = setTimeout(() => void this.#apply(), APPLY_DELAY)
		if (streamChanged) this.#restream = true
	}
	#restream = false
	async #apply() {
		try {
			await invoke('set_audio_settings', { settings: $state.snapshot(this.settings) })
			// 已經預先載入的下一首用的是舊音質
			if (this.#restream) player.syncNext(true)
			this.#restream = false
		} catch (e) {
			toast.error('無法套用音訊設定', message(e))
		}
	}
}

export const audio = new Audio()
