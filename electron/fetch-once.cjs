// Electron's fetch either follows a redirect, and takes every header along, or fails on it. This one hands it back.
const { Readable } = require('node:stream')
const { net } = require('electron')

/** Reads `url`. A redirect is an answer too, with where it leads in its `location` header. */
module.exports = (url, { headers, signal }) => new Promise((done, failed) => {
  const request = net.request({ url, redirect: 'manual' })
  for (const [name, value] of Object.entries(headers)) request.setHeader(name, value)
  let body
  // Once an answer has begun, only its body can still tell that something went wrong.
  const fail = (e) => { failed(e); body?.destroy(e) }
  const stop = () => { fail(new Error('Stopped')); request.abort() }
  signal.addEventListener('abort', stop, { once: true })
  request.on('redirect', (status, _method, location) => { done(new Response(null, { status, headers: { location } })); request.abort() })
  request.on('response', (r) => { body = r; done(new Response(Readable.toWeb(r), { status: r.statusCode })) })
  request.on('error', fail)
  request.end()
})
