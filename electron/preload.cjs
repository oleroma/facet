const { contextBridge, ipcRenderer, webUtils } = require('electron')
const call = (ch) => (...a) => ipcRenderer.invoke(ch, ...a)
const on = (ch) => (cb) => {
  const f = (_e, ...a) => cb(...a)
  ipcRenderer.on(ch, f)
  return () => ipcRenderer.off(ch, f)
}
contextBridge.exposeInMainWorld('facet', {
  platform: process.platform,
  ready: call('ready'),
  open: call('open'),
  read: call('read'),
  readSibling: call('readSibling'),
  history: call('history'),
  models: call('models'),
  changes: call('changes'),
  blob: call('blob'),
  blobSibling: call('blobSibling'),
  folder: call('folder'),
  cacheGet: call('cacheGet'),
  cachePut: call('cachePut'),
  cacheHas: call('cacheHas'),
  saveImage: call('saveImage'),
  copyImage: call('copyImage'),
  reveal: call('reveal'),
  makeDefault: call('makeDefault'),
  settings: call('settings'),
  setSettings: call('setSettings'),
  newWindow: call('newWindow'),
  titleBar: call('titleBar'),
  fullscreen: call('fullscreen'),
  shown: call('shown'),
  openUrl: call('openUrl'),
  github: call('github'),
  githubSignedIn: call('githubSignedIn'),
  githubSignIn: call('githubSignIn'),
  githubSignOut: call('githubSignOut'),
  githubLfs: call('githubLfs'),
  download: call('download'),
  stopDownload: call('stopDownload'),
  onDownload: on('download'),
  part: call('part'),
  showing: call('showing'),
  pathOf: (f) => webUtils.getPathForFile(f),
  onTouchpad: on('touchpad'),
  onFile: on('file'),
  onChanged: on('changed'),
})
