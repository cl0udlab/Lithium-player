<script lang="ts">
	import {
		FullscreenPlayer,
		currentLyricIndex,
		parseLyrics,
		type DisplaySettings,
		type Playback
	} from '@lithium/ui'
	import { playerState } from '$lib/stores/player'
	import { playerSettings, resolveBackgroundUrl } from '$lib/stores/playerSettings'
	import { coverUrl } from '$lib/api'
	import type { PlayableTrack } from '$lib/types'
	import SettingsMenu from './player/SettingsMenu.svelte'

	let { player, onClose }: { player: HTMLAudioElement | null; onClose: () => void } = $props()

	let currentTime = $state(0)
	let duration = $state(0)
	let isPlaying = $state(false)

	const track = $derived($playerState.currentTrack as PlayableTrack | null)
	const lines = $derived(parseLyrics(track?.lyrics ?? ''))
	const totalTime = $derived(duration || (track && 'duration' in track ? track.duration : 0) || 0)
	const coverLarge = $derived(coverUrl(track?.cover_art, 1600))

	const playback: Playback = $derived({
		track,
		lines,
		activeIndex: currentLyricIndex(lines, currentTime),
		currentTime,
		totalTime,
		progress: totalTime ? Math.min(currentTime / totalTime, 1) : 0,
		isPlaying,
		coverSmall: coverUrl(track?.cover_art, 300),
		coverLarge
	})

	const display: DisplaySettings = $derived({
		mode: $playerSettings.mode,
		artLyrics: $playerSettings.artLyrics,
		brightness: $playerSettings.brightness,
		background:
			$playerSettings.background.source === 'custom' && $playerSettings.background.url
				? {
						url: resolveBackgroundUrl($playerSettings.background.url),
						type: $playerSettings.background.type
					}
				: null
	})

	$effect(() => {
		if (!player) return
		const audio = player
		let frame = 0
		const sync = () => {
			currentTime = audio.currentTime || 0
			duration = Number.isFinite(audio.duration) ? audio.duration : 0
			isPlaying = !audio.paused
		}
		const loop = () => {
			sync()
			frame = requestAnimationFrame(loop)
		}
		const onPlay = () => {
			sync()
			cancelAnimationFrame(frame)
			frame = requestAnimationFrame(loop)
		}
		const onPause = () => {
			cancelAnimationFrame(frame)
			sync()
		}
		sync()
		if (!audio.paused) onPlay()
		const events = ['durationchange', 'loadedmetadata', 'seeked', 'timeupdate'] as const
		events.forEach((e) => audio.addEventListener(e, sync))
		audio.addEventListener('play', onPlay)
		audio.addEventListener('pause', onPause)
		return () => {
			cancelAnimationFrame(frame)
			events.forEach((e) => audio.removeEventListener(e, sync))
			audio.removeEventListener('play', onPlay)
			audio.removeEventListener('pause', onPause)
		}
	})

	function seekTo(time: number) {
		if (!player) return
		player.currentTime = time
		currentTime = player.currentTime
	}
</script>

<FullscreenPlayer
	{playback}
	{display}
	volume={$playerSettings.volume}
	onSeek={seekTo}
	onTogglePlay={() => void playerState.togglePlayback()}
	onPrevious={() => void playerState.playPrevious()}
	onNext={() => void playerState.playNext()}
	onVolume={(volume) => playerSettings.patch({ volume })}
	onMode={(mode) => mode !== 'stage' && playerSettings.patch({ mode })}
	{onClose}
>
	{#snippet settingsMenu()}
		<SettingsMenu />
	{/snippet}
</FullscreenPlayer>
