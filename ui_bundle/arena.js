/** 裁判席。比较已公开的斗士强度和附咒，直接向规则提供的合法斗士目标施法或查验。 */
const fighterSelect = document.getElementById('fighter')
const aim = document.getElementById('aim')
const text = (id, value) => { document.getElementById(id).textContent = value }
const arena = connectPanel((view, panel, reset) => {
  const state = view.public_state
  const fighters = state.arena
  syncFighters(fighterSelect, fighters, reset)
  const fighter = fighters.find(f => f.number === Number(fighterSelect.value))
  if (!fighter) return

  text('judge', state.judge.name)
  text('ruling', state.judge.rule + (state.judge.confused ? ' · 混乱，本场不作魔力裁定' : ''))
  text('strength', fighter.visible_strength)
  text('mana', fighter.visible_mana)
  text('prize', fighter.visible_prize)
  // 结算记录保留亮出的附咒，包括已经被裁判解除的牌。
  const result = state.round_result
  const line = result?.lines.find(l => l.number === fighter.number)
  const spells = result ? (line?.revealed ?? []) : (state.spells ?? [])
    .filter(spell => spell.fighter === fighter.number)
    .map(spell => spell.down ? '暗置赋予 #' + spell.place : spell.name)
  const verdict = result ? (result.winner === fighter.number ? '胜出 · ' : '') + fighter.ruling + '。' : ''
  text('attached', verdict + (spells.length ? spells.join('、') : '无附咒'))

  const legal = panel.fighters('aim')
  aim.hidden = legal.length === 0
  aim.disabled = panel.busy || !legal.includes(fighter.number)
})
fighterSelect.addEventListener('change', () => arena.refresh())
aim.addEventListener('click', () => arena.submit('aim', Number(fighterSelect.value)))
