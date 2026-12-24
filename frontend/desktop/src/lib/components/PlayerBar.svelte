<script lang="ts">
	import { MiniPlayer } from '@lithium/ui'
	import { Repeat, Repeat1, Shuffle } from 'lucide-svelte'
	import { coverUrl } from '../api'
	import { audio } from '../stores/audio.svelte'
	import { player } from '../stores/player.svelte'
	import { prefs } from '../stores/prefs.svelte'
	import SignalBadge from './SignalBadge.svelte'

	let { onExpand }: { onExpand: () => void } = $props()

	const repeatLabel = $derived({ off: '不循環', all: '循環佇列', one: '單曲循環' }[prefs.repeat])
	const button = 'grid h-8 w-8 shrink-0 place-items-center rounded-full hover:text-fg'
</script>

<MiniPlayer
	title={player.current?.title ?? ''}
	artist={player.current?.artist ?? ''}
	cover={coverUrl(player.current?.cover, 160)}
	currentTime={player.position}
	duration={player.duration}
	isPlaying={player.isPlaying}
	volume={prefs.volume}
	volumeDisabled={audio.settings?.bitPerfect}
	onTogglePlay={() => player.toggle()}
	onPrevious={() => player.previous()}
	onNext={() => player.next()}
	onSeek={(time) => player.seek(time)}
	onVolume={(volume) => player.setVolume(volume)}
	{onExpand}
>
	{#snippet extra()}<SignalBadge />{/snippet}
	{#snippet before()}
		<button
			class="{button} {prefs.shuffle ? 'text-accent' : 'text-fg-muted'}"
			aria-label="隨機播放"
			aria-pressed={prefs.shuffle}
			title="隨機播放"
			onclick={() => player.toggleShuffle()}
		>
			<Shuffle class="h-4 w-4" />
		</button>
	{/snippet}
	{#snippet after()}
		<button
			class="{button} {prefs.repeat === 'off' ? 'text-fg-muted' : 'text-accent'}"
			aria-label={repeatLabel}
			title={repeatLabel}
			onclick={() => player.cycleRepeat()}
		>
			{#if prefs.repeat === 'one'}<Repeat1 class="h-4 w-4" />{:else}<Repeat class="h-4 w-4" />{/if}
		</button>
	{/snippet}
</MiniPlayer>
