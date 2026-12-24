<script lang="ts">
	import '../app.css'
	import { Toaster } from '@lithium/ui'

	let { children } = $props()
</script>

{@render children()}
<Toaster />
