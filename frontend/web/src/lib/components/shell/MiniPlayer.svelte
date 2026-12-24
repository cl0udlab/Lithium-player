<script lang="ts">
	import { MiniPlayer } from '@lithium/ui'
	import { playerState } from '$lib/stores/player'
	import { playerSettings } from '$lib/stores/playerSettings'
	import { coverUrl } from '$lib/api'
	import type { PlayableTrack } from '$lib/types'

	let { player, onExpand }: { player: HTMLAudioElement | null; onExpand: () => void } = $props()

	let currentTime = $state(0)
	let duration = $state(0)
	let isPlaying = $state(false)

	const track = $derived($playerState.currentTrack as PlayableTrack | null)

	$effect(() => {
		if (!player) return
		const audio = player
		const sync = () => {
			currentTime = audio.currentTime || 0
			duration = Number.isFinite(audio.duration) ? audio.duration : 0
			isPlaying = !audio.paused
		}
		sync()
		const events = ['timeupdate', 'durationchange', 'loadedmetadata', 'play', 'pause', 'seeked']
		events.forEach((e) => audio.addEventListener(e, sync))
		return () => events.forEach((e) => audio.removeEventListener(e, sync))
	})
</script>

<MiniPlayer
	title={track?.title ?? ''}
	artist={track?.artist ?? ''}
	cover={coverUrl(track?.cover_art, 160)}
	{currentTime}
	{duration}
	{isPlaying}
	volume={$playerSettings.volume}
	onTogglePlay={() => void playerState.togglePlayback()}
	onPrevious={() => void playerState.playPrevious()}
	onNext={() => void playerState.playNext()}
	onSeek={(time) => player && (player.currentTime = time)}
	onVolume={(volume) => playerSettings.patch({ volume })}
	{onExpand}
/>
