<script lang="ts">
	import {
		AudioLines,
		Disc3,
		House,
		Library,
		ListMusic,
		ListOrdered,
		Music,
		Search
	} from 'lucide-svelte'

	let { page }: { page: string } = $props()

	const sections = [
		{
			title: '音樂',
			items: [
				{ page: '', label: '首頁', icon: House },
				{ page: 'search', label: '搜尋', icon: Search },
				{ page: 'songs', label: '歌曲', icon: Music },
				{ page: 'albums', label: '專輯', icon: Disc3, also: 'album' },
				{ page: 'playlists', label: '播放清單', icon: ListMusic, also: 'playlist' },
				{ page: 'queue', label: '播放佇列', icon: ListOrdered }
			]
		},
		{
			title: '設定',
			items: [
				{ page: 'sources', label: '音樂來源', icon: Library },
				{ page: 'audio', label: '音訊輸出', icon: AudioLines }
			]
		}
	]
</script>

<aside
	class="fixed inset-y-0 left-0 z-40 flex w-60 flex-col border-r border-line/5 bg-bg px-3 pb-4"
	aria-label="側邊欄"
>
	<a href="#/" class="flex h-16 items-center gap-2.5 pl-2">
		<img src="/Lithium.png" alt="" class="h-7 w-7" />
		<span class="text-lg font-bold tracking-tight">Lithium</span>
	</a>
	<nav class="mt-2 no-scrollbar flex flex-1 flex-col gap-6 overflow-y-auto">
		{#each sections as section (section.title)}
			<div class="flex flex-col gap-1">
				<p class="mb-1 px-3 text-[11px] font-semibold text-fg-subtle">{section.title}</p>
				{#each section.items as item (item.page)}
					{@const active = page === item.page || ('also' in item && page === item.also)}
					<a
						href="#/{item.page}"
						aria-current={active ? 'page' : undefined}
						class="relative flex h-10 items-center gap-3 rounded-lg px-3 text-sm font-medium transition-colors {active
							? 'bg-line/8 text-fg'
							: 'text-fg-muted hover:bg-line/5 hover:text-fg'}"
					>
						{#if active}
							<span class="absolute top-2 bottom-2 -left-3 w-1 rounded-r-full bg-accent"></span>
						{/if}
						<item.icon class="h-[18px] w-[18px] shrink-0 {active ? 'text-accent' : ''}" />
						{item.label}
					</a>
				{/each}
			</div>
		{/each}
	</nav>
</aside>
