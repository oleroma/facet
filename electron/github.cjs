// Requests to GitHub for the page, which never sees the token. Only reads: GET, and GraphQL queries.
const { createHash } = require('node:crypto')

const LFS_TYPE = 'application/vnd.git-lfs+json'
const NAME = /^[\w.-]+\/[\w.-]+$/

/**
 * `store` keeps the token: get() returns it or null, set(token) replaces it. `fetchOnce` is a fetch that answers with a
 * redirect instead of following it.
 */
module.exports = function github({ fetch, fetchOnce, store }) {
  async function request(path, accept, query, token = store.get()) {
    if (typeof path !== 'string' || !path.startsWith('/')) throw new Error('Bad address')
    if (query && path !== '/graphql') throw new Error('Not allowed')
    // Public repositories can be read without a sign-in, but GraphQL can't.
    if (query && !token) throw new Error('401 Sign in to GitHub first')
    const r = await fetch('https://api.github.com' + path, { method: query ? 'POST' : 'GET', body: query || undefined, headers: headersOf(accept, token) })
    await check(r)
    return new Uint8Array(await r.arrayBuffer())
  }

  const headersOf = (accept, token) => ({ ...(token ? { Authorization: `Bearer ${token}` } : {}), Accept: accept || 'application/vnd.github+json', 'X-GitHub-Api-Version': '2022-11-28' })
  async function check(r) { if (!r.ok) throw new Error(`${r.status} ${await r.text()}`) }

  /** A file of a release or a build. GitHub sends it from another server, which must not get the token: Electron's own fetch would pass it on. */
  async function file(path, signal) {
    let r = await fetchOnce('https://api.github.com' + path, { headers: headersOf(path.includes('/releases/') ? 'application/octet-stream' : null, store.get()), signal })
    const to = r.headers.get('location')
    if (to) {
      if (!to.startsWith('https:')) throw new Error("The download's address is not https")
      r = await fetch(to, { signal })
    }
    await check(r)
    return r
  }

  /** Keeps the token only if GitHub accepts it. */
  async function signIn(token) {
    const t = (token ?? '').trim()
    if (!t) throw new Error('Paste a token first')
    if (!/^\w{20,300}$/.test(t)) throw new Error('That does not look like a GitHub token')
    await request('/user', null, null, t)
    store.set(t)
  }

  async function lfs(name, oid, size) {
    if (!NAME.test(name) || !/^[0-9a-f]{64}$/.test(oid)) throw new Error('Bad address')
    const fail = (why) => { throw new Error('This version is stored in Git LFS and could not be downloaded. ' + why) }
    const token = store.get()
    const r = await fetch(`https://github.com/${name}.git/info/lfs/objects/batch`, {
      method: 'POST', body: JSON.stringify({ operation: 'download', transfers: ['basic'], objects: [{ oid, size }] }),
      headers: { Accept: LFS_TYPE, 'Content-Type': LFS_TYPE, ...(token ? { Authorization: 'Basic ' + Buffer.from('x-access-token:' + token).toString('base64') } : {}) },
    })
    if (!r.ok) fail(`GitHub answered ${r.status}.`)
    const file = (await r.json()).objects?.[0], from = file?.actions?.download
    if (!from) fail(file?.error?.message ?? 'GitHub does not have it.')
    if (!from.href.startsWith('https:')) fail('The address is not https.')
    const d = await fetch(from.href, { headers: from.header ?? {} })
    if (!d.ok) fail(`The download answered ${d.status}.`)
    const data = new Uint8Array(await d.arrayBuffer())
    if (createHash('sha256').update(data).digest('hex') !== oid) fail('The download is damaged.')
    return data
  }

  return { request, signIn, lfs, file }
}
