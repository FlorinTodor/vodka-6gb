import assert from 'node:assert/strict'
import test from 'node:test'
import ts from 'typescript'
import { runInNewContext } from 'node:vm'
import { launcherScript, modules } from './launcher-source.mjs'

const file = modules.find(module => module.fileName === 'pages/fastermp.ts')
const source = file.statements.filter(node => !ts.isImportDeclaration(node)).map(node => node.getText().replace(/^export /, '')).join('\n')

function fixture(fasterMp) {
  const calls = []
  const s = {
    calls, mods: { fasterMp }, config: { language: 'en' }, modsBusy: false, t: text => text, tx: text => text,
    profileEditBlocked: () => s.modsBusy || !!s.playing,
    renderPane: () => calls.push(`draw ${s.mods.fasterMp.enabled ? 'on' : 'off'}${s.modsBusy ? ' locked' : ''}`),
    confirmAction: async (_heading, body) => { s.asked = body; return s.answer ?? true },
    flashSaved: () => calls.push('saved'), setNotice: text => calls.push(String(text)),
    invoke: async (command, { enabled }) => { calls.push(`${command} ${enabled}`); if (s.fails) throw s.fails; s.next = { installed: true, enabled } },
    refreshMods: async () => { s.mods = { fasterMp: s.next ?? s.mods.fasterMp }; s.renderPane() },
  }
  runInNewContext(launcherScript(source), s)
  return s
}

test('FasterMP downloads nothing without a clear yes, and says whose it is', async () => {
  const s = fixture({ installed: false, enabled: false })
  s.answer = false
  await s.setFasterMp(true)
  assert.match(s.asked, /other authors[^]*fastermp\.app[^]*internet address[^]*crash reports/)
  assert.deepEqual(s.calls, ['draw off'], 'the switch goes back')
  s.answer = true
  await s.setFasterMp(true)
  assert.deepEqual(s.calls.slice(1), ['draw on locked', 'set_faster_mp true', 'saved', 'draw on'])
})

test('turning it off, and on again, needs no question', async () => {
  const s = fixture({ installed: true, enabled: true })
  await s.setFasterMp(false)
  await s.setFasterMp(true)
  assert.equal(s.asked, undefined)
  assert.deepEqual(s.calls.filter(call => call.startsWith('set_')), ['set_faster_mp false', 'set_faster_mp true'])
})

test('a failed download turns the switch back and says why', async () => {
  const s = fixture({ installed: false, enabled: false })
  s.fails = 'Downloading FasterMP: offline'
  await s.setFasterMp(true)
  assert.deepEqual(s.calls.slice(-2), ['Downloading FasterMP: offline', 'draw off'])
  assert.equal(s.modsBusy, false)
})

test('it waits for the game to end, and is missing where it is not offered', async () => {
  const s = fixture({ installed: true, enabled: false })
  s.playing = true
  await s.setFasterMp(true)
  assert.deepEqual(s.calls, ['Stop the current operation before changing mods.', 'draw off'])
  const none = fixture(null)
  await none.setFasterMp(true)
  assert.deepEqual(none.calls, [])
})
