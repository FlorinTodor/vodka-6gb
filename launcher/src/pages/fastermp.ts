// FasterMP, a multiplayer mod by other authors. Nothing is downloaded until
// the player turns it on and agrees. src-tauri/src/mods/fastermp.rs checks it.
import { invoke } from '@tauri-apps/api/core'
import { confirmAction } from '../confirm'
import { flashSaved, setNotice } from '../feedback'
import { t } from '../i18n'
import { profileEditBlocked, tx } from '../render'
import { state } from '../state'
import { views } from '../views'

let changing = false

const question = () => `<p>${tx('FasterMP adds multiplayer. It is a mod by other authors and not part of Vodka Continued. The launcher downloads it from fastermp.app (48 MB) and checks that its authors signed it.')}</p>
  <p>${tx('Servers you check or join see your internet address, and can change your game while you play on them. FasterMP updates itself and sends crash reports to the servers you join. To stop those, enter reports off in its own console in the game.')}</p>`

export async function setFasterMp(enabled: boolean): Promise<void> {
  const now = state.mods?.fasterMp
  if (!now || changing) return
  if (profileEditBlocked()) {
    setNotice(t('Stop the current operation before changing mods.'), true)
    return views.renderPane('Multiplayer', 'Mods')
  }
  if (now.enabled === enabled) return views.renderPane('Multiplayer', 'Mods')
  if (enabled && !now.installed && (!await confirmAction(t('Download FasterMP?'), question(), t('Download')) || profileEditBlocked())) {
    return views.renderPane('Multiplayer', 'Mods')
  }
  changing = true
  state.modsBusy = true
  // Shown until the folder is read again.
  state.mods!.fasterMp = { ...now, enabled, changing: true }
  views.renderPane('Multiplayer', 'Mods')
  try {
    await invoke('set_faster_mp', { config: state.config, enabled })
    flashSaved(t('Saved'))
  } catch (error) {
    setNotice(error, true)
  } finally {
    changing = false
    state.modsBusy = false
    if (state.mods) state.mods.fasterMp = now
    state.runtimeAuto?.settled()
    await views.refreshMods()
  }
}
