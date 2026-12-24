<script lang="ts">
	import { FullscreenPlayer, currentLyricIndex, parseLyrics, type Playback } from '@lithium/ui'
	import { coverUrl, fileUrl } from '../api'
	import { audio } from '../stores/audio.svelte'
	import { player } from '../stores/player.svelte'
	import { prefs } from '../stores/prefs.svelte'
	import StageMenu from './StageMenu.svelte'

	let { onClose }: { onClose: () => void } = $props()

	let currentTime = $state(player.now())
	$effect(() => {
		let frame = requestAnimationFrame(function tick() {
			currentTime = player.now()
			frame = requestAnimationFrame(tick)
		})
		return () => cancelAnimationFrame(frame)
	})

	const track = $derived(player.current)
	const lines = $derived(parseLyrics(player.lyrics ?? ''))
	const playback: Playback = $derived({
		track: track && {
			title: track.title,
			artist: track.artist,
			lyrics: player.lyrics === null ? '' : player.lyrics
		},
		lines,
		activeIndex: currentLyricIndex(lines, currentTime),
		currentTime,
		totalTime: player.duration,
		progress: player.duration ? Math.min(currentTime / player.duration, 1) : 0,
		isPlaying: player.isPlaying,
		coverSmall: coverUrl(track?.cover, 300),
		coverLarge: coverUrl(track?.cover, 1600),
		lyricsMessage: player.lyricsFailed ? '線上歌詞服務暫時連不上' : undefined
	})
</script>

<FullscreenPlayer
	{playback}
	display={{
		mode: prefs.mode,
		artLyrics: prefs.artLyrics,
		scene: prefs.scene,
		background: prefs.background && {
			url: fileUrl(prefs.background.path),
			type: prefs.background.type
		},
		brightness: prefs.brightness,
		blur: prefs.background ? prefs.backgroundBlur : undefined
	}}
	volume={audio.settings?.bitPerfect ? 1 : prefs.volume}
	volumeDisabled={audio.settings?.bitPerfect}
	onSeek={(time) => player.seek(time)}
	onTogglePlay={() => player.toggle()}
	onPrevious={() => player.previous()}
	onNext={() => player.next()}
	onVolume={(volume) => player.setVolume(volume)}
	onMode={(mode) => (prefs.mode = mode)}
	{onClose}
>
	{#snippet settingsMenu()}
		<StageMenu />
	{/snippet}
</FullscreenPlayer>
