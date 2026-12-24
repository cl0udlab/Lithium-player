<script lang="ts">
	import { MediaCard, PageHeader, StatusMessage } from '@lithium/ui'
	import { ListMusic } from 'lucide-svelte'
	import { coverUrl } from '../api'
	import Load from '../components/Load.svelte'
	import { link } from '../router.svelte'
	import { sources } from '../stores/sources.svelte'

	const supported = $derived(sources.all.filter((s) => s.playlists))
</script>

<PageHeader title="播放清單" />
{#each supported as source (source.id)}
	<section class="mb-10">
		<h2 class="mb-4 text-lg font-bold">{source.name}</h2>
		<Load load={() => source.playlists!()}>
			{#snippet children(playlists)}
				<div class="grid grid-cols-[repeat(auto-fill,minmax(10rem,1fr))] gap-x-5 gap-y-7">
					{#each playlists as playlist (playlist.id)}
						<MediaCard
							title={playlist.name}
							subtitle={playlist.trackCount === undefined ? null : `${playlist.trackCount} 首歌`}
							cover={coverUrl(playlist.cover, 400)}
							href={link('playlist', source.id, playlist.id)}
							placeholder={ListMusic}
						/>
					{:else}
						<p class="text-sm text-fg-muted">這個來源沒有播放清單。</p>
					{/each}
				</div>
			{/snippet}
		</Load>
	</section>
{:else}
	<StatusMessage
		title="沒有播放清單"
		message="連接 Subsonic 或 Lithium 後，伺服器上的播放清單會顯示在這裡。"
	/>
{/each}
