import http from 'node:http'
import { pipeline } from 'node:stream'

const bind = process.env.LITHIUM_BIND || '0.0.0.0'
const backend = {
	host: { '0.0.0.0': '127.0.0.1', '::': '::1' }[bind] ?? bind,
	port: Number(process.env.LITHIUM_PORT || 8000)
}

const host = backend.host.includes(':') ? `[${backend.host}]` : backend.host
process.env.API_INTERNAL_URL = `http://${host}:${backend.port}`
process.env.PROTOCOL_HEADER = 'x-forwarded-proto'
const { handler } = await import('./build/handler.js')

const agent = new http.Agent({ keepAlive: true })

function proxy(req, res) {
	const forwarded = req.headers['x-forwarded-for']
	const client = req.socket.remoteAddress
	const upstream = http.request({
		...backend,
		agent,
		method: req.method,
		path: req.url.slice('/api'.length),
		headers: {
			...req.headers,
			'x-forwarded-for': forwarded ? `${forwarded}, ${client}` : client
		}
	})
	upstream.on('response', (reply) => {
		res.writeHead(reply.statusCode, reply.statusMessage, reply.headers)
		pipeline(reply, res, () => {})
	})
	upstream.on('error', (error) => {
		if (res.destroyed) return
		if (res.headersSent) return res.destroy()
		console.error(`無法連線到後端: ${error.message}`)
		res.writeHead(502, { 'content-type': 'application/json' })
		res.end('{"detail":"Backend unavailable"}')
	})

	res.on('close', () => upstream.destroy())
	req.pipe(upstream)
}

const server = http.createServer((req, res) => {
	if (req.url.startsWith('/api/')) return proxy(req, res)
	req.headers['x-forwarded-proto'] ??= 'http'
	handler(req, res)
})
server.requestTimeout = 0
server.listen(Number(process.env.LITHIUM_WEB_PORT || 3000), bind)
