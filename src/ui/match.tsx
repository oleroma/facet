// Asks which model in a zip is the open one, when no name in it leaves no doubt.
import { useEffect, useState } from 'preact/hooks'
import { signal } from '@preact/signals'
import { Box } from 'lucide-preact'
import * as st from '../store'
import { rootOf } from '../archive'
import { addressIn, nameOf } from '../tree'

/** How many models it suggests before it shows all. */
const SUGGESTED = 3

/** Whether it shows every model in the zip. */
const all = signal(false)
export const closeMatch = () => { st.choosing.value = null; all.value = false }

export function Match() {
  const c = st.choosing.value
  if (!c) return null
  const everything = all.value || !c.close.length, name = nameOf(st.openPath.value ?? '')
  const twins = c.close.some((p) => nameOf(p).toLowerCase() === name.toLowerCase())
  return (
    <div class="veil low" onClick={(e) => { if (e.target === e.currentTarget) closeMatch() }}>
      <section class="sheet" role="dialog" aria-modal="true" aria-labelledby="match">
        <h2 id="match">Which one is {name}?</h2>
        <p>{twins ? `${c.zip.label} has several files with that name.` : `${c.zip.label} has no file with that name.${everything ? '' : ' These are the closest.'}`}</p>
        <div class="picks">{(everything ? c.paths : c.close.slice(0, SUGGESTED)).map((p) => <Pick key={p} address={addressIn(rootOf(c.zip.source), p)} path={p} />)}</div>
        {!everything && <button class="ghosty line" onClick={() => { all.value = true }}>Show all models in the zip</button>}
      </section>
    </div>
  )
}

function Pick({ address, path }: { address: string; path: string }) {
  const [url, setUrl] = useState<string | null>(null)
  useEffect(() => {
    let mine: string | null = null, on = true
    st.zipPicture(address).then((u) => { if (on) { mine = u; setUrl(u) } else if (u) URL.revokeObjectURL(u) }, () => { /* the name has to do */ })
    return () => { on = false; if (mine) URL.revokeObjectURL(mine) }
  }, [address])
  const folder = path.slice(0, path.lastIndexOf('/') + 1)
  return <button class="pickm" onClick={() => { closeMatch(); st.compare(address) }}><i>{url ? <img src={url} alt="" /> : <Box size={20} />}</i><span><strong>{nameOf(path)}</strong>{folder && <small>{folder}</small>}</span></button>
}
