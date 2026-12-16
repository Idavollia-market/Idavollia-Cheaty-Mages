/** 竞技场面板宿主桥。按席位投影更新页面，校验可用动作并等待权威回执。 */
function connectPanel(render) {
  const feedback = document.getElementById('feedback')
  let view
  let readOnly = true
  let pending = null
  let serial = 0
  let height = 0

  const bridge = {
    get busy() { return pending !== null },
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
      if (pending || !bridge.action(type) || !Number.isSafeInteger(view.phase_seq)) return
      if (fighter !== undefined && !bridge.fighters(type).includes(fighter)) return
      pending = 'mage-' + (++serial)
      feedback.textContent = '正在提交…'
      parent.postMessage({
        type: 'action_submit', action_type: type, request_id: pending,
        payload: fighter === undefined ? {} : { fighter },
        expected_phase_seq: view.phase_seq,
      }, '*')
      bridge.refresh()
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
        pending = null
        feedback.textContent = ''
      }
      view = next
      readOnly = data.read_only === true
      render(view, bridge, reset)
      reportHeight()
    } else if (data?.type === 'action_result' && pending && data.request_id === pending) {
      // 成功回执可能先于新投影到达，保留提交锁至新阶段序号，防止重复押票。
      if (data.ok) {
        feedback.textContent = '等待牌桌更新…'
      } else {
        pending = null
        feedback.textContent = data.error || '动作未获接受'
        bridge.refresh()
      }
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
