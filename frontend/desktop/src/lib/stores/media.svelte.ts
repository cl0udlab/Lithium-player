import { listen } from '@tauri-apps/api/event'
import { invoke } from '../api'
import type { MediaAction } from '../types'
import { player } from './player.svelte'

/** 系統面板會自己推算進度，偶爾校正即可 */
const RESYNC_SECONDS = 5

function handle(event: MediaAction) {
	switch (event.action) {
		case 'play':
			if (!player.isPlaying) player.toggle()
			break
		case 'pause':
			if (player.isPlaying) player.toggle()
			break
		case 'toggle':
			player.toggle()
			break
		case 'next':
			player.next()
			break
		case 'previous':
			player.previous()
			break
		case 'seekBy':
			seek(player.now() + event.seconds)
			break
		case 'seekTo':
			seek(event.seconds)
	}
}

function seek(seconds: number) {
	player.seek(Math.max(0, player.duration ? Math.min(seconds, player.duration) : seconds))
}

/** 媒體鍵只是輔助，失敗時不打擾使用者 */
const send = (command: string, args: Record<string, unknown>) =>
	void invoke(command, args).catch(console.error)

/** 把播放狀態同步到系統的媒體控制，並接收媒體鍵 */
export async function initMedia() {
	await listen<MediaAction>('media', ({ payload }) => handle(payload))
	let last = { playing: false, position: 0, duration: 0, at: 0 }

	$effect.root(() => {
		$effect(() => {
			const track = player.current
			send('media_track', {
				track: track && {
					title: track.title,
					artist: track.artist,
					album: track.album,
					cover: track.cover
				}
			})
		})
		$effect(() => {
			const { isPlaying: playing, position, duration } = player
			const at = performance.now()
			const elapsed = (at - last.at) / 1000
			const expected = last.position + (last.playing ? elapsed : 0)
			const steady =
				playing === last.playing &&
				duration === last.duration &&
				Math.abs(position - expected) < 1 &&
				(!playing || elapsed < RESYNC_SECONDS)
			if (steady) return
			last = { playing, position, duration, at }
			send('media_state', { playing, position, duration })
		})
	})
}
