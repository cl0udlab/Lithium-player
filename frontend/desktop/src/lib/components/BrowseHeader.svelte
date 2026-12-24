<script lang="ts">
	import { Input, PageHeader, Select } from '@lithium/ui'
	import { Search } from 'lucide-svelte'
	import { prefs } from '../stores/prefs.svelte'
	import { sources } from '../stores/sources.svelte'

	let {
		title,
		total,
		unit = '',
		query = $bindable(),
		choices = sources.all
	}: {
		title: string
		total?: number
		unit?: string
		query?: string
		choices?: typeof sources.all
	} = $props()

	let timer: ReturnType<typeof setTimeout>
	function onInput(event: Event) {
		const value = (event.currentTarget as HTMLInputElement).value.trim()
		clearTimeout(timer)
		timer = setTimeout(() => (query = value), 300)
	}
</script>

<PageHeader
	{title}
	subtitle={total === undefined ? undefined : `${total.toLocaleString()} ${unit}`}
>
	{#snippet actions()}
		{#if query !== undefined}
			<Input
				icon={Search}
				class="w-56"
				placeholder="篩選"
				aria-label="篩選{title}"
				oninput={onInput}
			/>
		{/if}
		<Select
			class="w-48"
			label="音樂來源"
			value={prefs.source}
			options={choices.map((s) => ({ value: s.id, label: s.name }))}
			onchange={(id) => (prefs.source = id)}
		/>
	{/snippet}
</PageHeader>
