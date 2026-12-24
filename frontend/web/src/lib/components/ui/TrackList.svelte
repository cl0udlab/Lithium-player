<script lang="ts">
	import type { Snippet } from 'svelte'
	import { TrackList } from '@lithium/ui'
	import { coverUrl } from '$lib/api'
	import { playerState } from '$lib/stores/player'
	import { trackKey, type PlayableTrack } from '$lib/types'

	let props: {
		tracks: PlayableTrack[]
		onplay: (index: number) => void
		showCover?: boolean
		showAlbum?: boolean
		numbered?: boolean
		actions?: Snippet<[PlayableTrack, number]>
	} = $props()

	const currentKey = $derived(
		$playerState.currentTrack && 'artist' in $playerState.currentTrack
			? trackKey($playerState.currentTrack as PlayableTrack)
			: null
	)
</script>

<TrackList
	{...props}
	isActive={(track) => trackKey(track) === currentKey}
	getKey={trackKey}
	getCover={(track) => coverUrl(track.cover_art, 96)}
/>
