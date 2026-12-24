<script lang="ts" generics="T extends string | number | null">
	import { ChevronDown } from 'lucide-svelte'

	let {
		value,
		options,
		label,
		disabled = false,
		onchange,
		class: className = ''
	}: {
		value: T
		options: { value: T; label: string }[]
		label: string
		disabled?: boolean
		onchange: (value: T) => void
		class?: string
	} = $props()

	const index = $derived(options.findIndex((option) => option.value === value))
</script>

<div class="relative {className}">
	<select
		aria-label={label}
		{disabled}
		value={index}
		onchange={(event) => onchange(options[Number(event.currentTarget.value)].value)}
		class="h-10 w-full appearance-none truncate rounded-lg border border-line/10 bg-surface-2 pr-9 pl-3 text-sm text-fg outline-hidden transition-colors hover:border-line/20 focus:border-accent/60 focus:ring-2 focus:ring-accent/20 disabled:opacity-50"
	>
		{#each options as option, i (i)}
			<option value={i}>{option.label}</option>
		{/each}
	</select>
	<ChevronDown
		class="pointer-events-none absolute top-1/2 right-3 h-4 w-4 -translate-y-1/2 text-fg-subtle"
	/>
</div>
