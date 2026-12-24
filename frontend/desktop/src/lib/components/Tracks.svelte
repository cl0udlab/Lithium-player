<script lang="ts">
	import { ActionMenu, TrackList, type ActionItem } from '@lithium/ui'
	import { Disc3, ListEnd, ListStart } from 'lucide-svelte'
	import { coverUrl } from '../api'
	import { link } from '../router.svelte'
	import { player } from '../stores/player.svelte'
	import type { Track } from '../types'

	let {
		tracks,
		showCover = true,
		showAlbum = true
	}: { tracks: Track[]; showCover?: boolean; showAlbum?: boolean } = $props()

	function trackActions(track: Track): ActionItem[] {
		const items: ActionItem[] = [
			{ label: '接著播放', icon: ListStart, onselect: () => player.add([track], 'next') },
			{ label: '加入佇列', icon: ListEnd, onselect: () => player.add([track], 'end') }
		]
		if (showAlbum && track.albumId) {
			const href = link('album', track.source, track.albumId)
			items.push({ label: '前往專輯', icon: Disc3, onselect: () => (location.hash = href) })
		}
		return items
	}
</script>

<!-- 播放清單可以重複放同一首歌，所以 key 要加上位置 -->
<TrackList
	{tracks}
	getKey={(track, i) => `${track.key}@${i}`}
	getCover={(track) => coverUrl(track.cover, 96)}
	isActive={(track) => track.key === player.current?.key}
	onplay={(index) => player.playList(tracks, index)}
	{showCover}
	{showAlbum}
>
	{#snippet actions(track)}
		<ActionMenu items={trackActions(track)} label="「{track.title}」的操作" />
	{/snippet}
</TrackList>
