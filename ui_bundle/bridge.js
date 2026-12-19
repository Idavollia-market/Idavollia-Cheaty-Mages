/** 竞技场面板宿主桥。按席位投影更新页面，校验可用动作并等待权威回执。 */
function connectPanel(render) {
  const feedback = document.getElementById('feedback')
  let view
  let readOnly = true
  const draft = window.connectDraft((state, message) => {
    feedback.textContent = message
    const pick = document.getElementById(state.action_type === 'aim' ? 'fighter' : 'ticket')
    if (pick && state.payload?.fighter != null) pick.value = String(state.payload.fighter)
    bridge.refresh()
  })
  let height = 0

  const bridge = {
    get busy() { return draft.busy },
    action(type) {
      return readOnly ? undefined : view?.allowed_actions.find(action => action.action_type === type)
    },
    fighters(type) {
      return bridge.action(type)?.payload_schema.properties?.fighter?.enum ?? []
    },
    refresh() {
      if (view) render(view, bridge, false)
    },
    submit(type, fighter) {
      if (draft.busy || !bridge.action(type) || !Number.isSafeInteger(view.phase_seq)) return
      if (fighter !== undefined && !bridge.fighters(type).includes(fighter)) return
      draft.update(type, fighter === undefined ? {} : { fighter })
    },
  }

  function reportHeight() {
    const next = Math.ceil(document.body.getBoundingClientRect().height)
    if (next !== height) {
      height = next
      parent.postMessage({ type: 'resize', height }, '*')
    }
  }

  window.addEventListener('message', ({ source, data }) => {
    if (source !== parent) return
    if (data?.type === 'view_sync') {
      const next = data.view
      const reset = !view || next.viewer_id !== view.viewer_id || next.room_id !== view.room_id || next.round_num !== view.round_num
      if (reset || next.phase_seq !== view.phase_seq || readOnly !== (data.read_only === true)) {
        feedback.textContent = ''
      }
      view = next
      readOnly = data.read_only === true
      render(view, bridge, reset)
      reportHeight()
    }
  })
  new ResizeObserver(reportHeight).observe(document.body)
  parent.postMessage({ type: 'ready' }, '*')
  return bridge
}

/** 同一场内按位置保留斗士选择；仅当候选或牌名变化时重建下拉选项。 */
function syncFighters(select, fighters, reset) {
  const previous = reset ? '' : select.value
  const options = fighters.map(f => [String(f.number), f.number + '号 ' + f.name])
  if (options.length !== select.length || options.some(([value, label], i) =>
    select.options[i].value !== value || select.options[i].text !== label)) {
    select.replaceChildren(...options.map(([value, label]) => new Option(label, value)))
  }
  if (previous && options.some(([value]) => value === previous)) select.value = previous
  else if (options.length) select.selectedIndex = 0
}
