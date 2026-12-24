<script lang="ts">
	import { Button, PageHeader, StatusMessage, TrackList } from '@lithium/ui'
	import { X } from 'lucide-svelte'
	import { coverUrl } from '../api'
	import { player } from '../stores/player.svelte'

	const rows = $derived(player.queue.items.map(({ uid, track }) => ({ ...track, uid })))
</script>

<PageHeader title="播放佇列" subtitle={rows.length ? `${rows.length} 首歌` : undefined}>
	{#snippet actions()}
		{#if rows.length}
			<Button size="sm" onclick={() => player.clear()}>清空</Button>
		{/if}
	{/snippet}
</PageHeader>
{#if rows.length}
	<TrackList
		tracks={rows}
		getKey={(row) => String(row.uid)}
		getCover={(row) => coverUrl(row.cover, 96)}
		isActive={(row) => row.uid === player.currentUid}
		onplay={(index) => player.playAt(index)}
	>
		{#snippet actions(row)}
			{#if row.uid !== player.currentUid}
				<Button
					variant="ghost"
					size="icon-sm"
					aria-label="從佇列移除「{row.title}」"
					onclick={() => player.remove(row.uid)}
				>
					<X class="h-4 w-4" />
				</Button>
			{/if}
		{/snippet}
	</TrackList>
{:else}
	<StatusMessage title="佇列是空的" message="播放歌曲或專輯後，接下來的內容會顯示在這裡。" />
{/if}
