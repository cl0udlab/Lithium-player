<script lang="ts">
	import { Button, Shelf, StatusMessage } from '@lithium/ui'
	import AlbumCard from '../components/AlbumCard.svelte'
	import Load from '../components/Load.svelte'
	import { scan } from '../stores/scan.svelte'
	import { sources } from '../stores/sources.svelte'

	const visible = $derived(sources.all.filter((s) => s.kind !== 'local' || scan.folders.length))
</script>

{#if visible.length}
	<div class="flex flex-col gap-10">
		{#each visible as source (source.id)}
			{#key scan.version}
				<Load load={() => source.recentAlbums()}>
					{#snippet children(albums)}
						{#if albums.length}
							<Shelf title={source.kind === 'lithium' ? source.name : `${source.name}：最近加入`}>
								{#snippet children(itemClass)}
									{#each albums as album (album.id)}
										<AlbumCard {album} class={itemClass} />
									{/each}
								{/snippet}
							</Shelf>
						{:else}
							<h2 class="text-lg font-bold">{source.name}</h2>
							<p class="-mt-8 text-sm text-fg-muted">還沒有專輯。</p>
						{/if}
					{/snippet}
				</Load>
			{/key}
		{/each}
	</div>
{:else}
	<StatusMessage
		title="先加入音樂來源"
		message="選擇電腦上的音樂資料夾，或連接 Subsonic 與 Lithium 伺服器。"
	/>
	<div class="mt-4 flex justify-center">
		<Button variant="primary" href="#/sources">加入音樂來源</Button>
	</div>
{/if}
