<script lang="ts">
	import { MediaCard, toast } from '@lithium/ui'
	import { coverUrl, message } from '../api'
	import { link } from '../router.svelte'
	import { player } from '../stores/player.svelte'
	import { sources } from '../stores/sources.svelte'
	import type { Album } from '../types'

	let {
		album,
		badge,
		class: className = ''
	}: { album: Album; badge?: string; class?: string } = $props()

	async function play() {
		try {
			const detail = await sources.get(album.source)!.album(album.id)
			if (detail.tracks.length) player.playList(detail.tracks)
			else toast.info('這張專輯沒有歌曲')
		} catch (e) {
			toast.error('無法播放專輯', message(e))
		}
	}
</script>

<MediaCard
	class={className}
	title={album.title}
	subtitle={album.artist}
	meta={album.year}
	cover={coverUrl(album.cover, 400)}
	href={link('album', album.source, album.id)}
	onplay={play}
	{badge}
/>
