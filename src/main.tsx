import '@fontsource-variable/geist'
import '@fontsource-variable/geist-mono'
import './ui/style.css'
import { render } from 'preact'
import { App } from './ui/app'

render(<App />, document.getElementById('app')!)
