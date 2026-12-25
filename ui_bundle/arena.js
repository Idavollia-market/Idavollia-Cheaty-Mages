/** 诈赌巫师竞技场。视角、牌面、可行动作均来自宿主，点选只更新原生浮条草稿。 */
const board = document.getElementById('board')
const dialog = document.getElementById('inspection')
const phases = { bet:'秘密押注', play:'轮流施法', aim:'选择目标', forget:'记忆丧失', result:'本场结算', refill:'整理与补牌', over:'终局' }
let view, scope, latest, notice, mode
let draft = {}, readOnly = true

function node(tag, cls, ...parts) {
  const el = document.createElement(tag)
  el.className = cls
  el.append(...parts)
  return el
}
const box = (cls, ...parts) => node('div', cls, ...parts)
const text = (cls, value) => node('span', cls, String(value))
function button(cls, label, click) {
  const el = node('button', cls, label)
  el.onclick = click
  return el
}
function picture(card) {
  const img = node('img', '')
  img.src = 'cards/' + (card.face_down ? 'back' : card.asset_id) + '.webp'
  img.alt = card.alt
  return img
}
function inspect(card, extra = '') {
  const content = dialog.querySelector('section')
  content.replaceChildren(node('h2', '', card.alt), picture(card), node('p', '', card.detail || ''), node('p', '', extra))
  dialog.showModal()
}
document.getElementById('close').onclick = () => dialog.close()
dialog.onclick = e => { if (e.target === dialog) dialog.close() }

// 单击作选择，右键或长按用于检视，绝不在长按结束时误选牌。
function face(card, select, extra = '') {
  const show = () => inspect(card, extra)
  let timer, held = false
  const el = button('face', picture(card), () => {
    if (!held) (select || show)()
    held = false
  })
  if (card.instance_id) el.dataset.instanceId = card.instance_id
  el.title = [card.alt, card.detail, extra, '右键或长按放大'].filter(Boolean).join(' · ')
  el.oncontextmenu = e => { e.preventDefault(); clearTimeout(timer); show() }
  el.onpointerdown = e => {
    held = false
    if (e.button === 0) timer = setTimeout(() => { held = true; show() }, 520)
  }
  el.onpointerleave = el.onpointerup = el.onpointercancel = () => clearTimeout(timer)
  el.onkeydown = e => { if (e.key === 'F2') show() }
  return el
}
function offer(type) {
  return !readOnly && view.allowed_actions.find(a => a.action_type === type)
}
function legal(type, field, value) {
  const prop = offer(type)?.payload_schema?.properties?.[field]
  return Boolean(prop?.enum?.includes(value) || prop?.oneOf?.some(option => option.const === value))
}
function choose(type, field, value) {
  if (draft.busy || !legal(type, field, value)) return
  notice = ''
  latest = actions.update(type, { [field]: value })
}
// 目标值和文案来自本席合法动作，旁观和只读视角没有可选项。
function aimOptions() {
  const props = offer('aim')?.payload_schema?.properties
  const field = props?.spell ? 'spell' : 'swap'
  return (props?.[field]?.oneOf || []).map(option => ({
    field, value: option.const, label: option.title
  }))
}
function playerName(id) {
  return view.players.find(p => p.actor_id === id)?.display_name || ''
}
function playerSeat(mage) {
  const id = mage.actor_id
  const player = view.players.find(p => p.actor_id === id)
  const seat = button('seat', node('em','', String(player.seat_no)), () => choose('aim','target_id',id))
  seat.dataset.anchor = 'seat:' + id
  seat.title = player.display_name
  seat.append(text('name',player.display_name), text('coin',mage.gold), text('',mage.hand_count+' 张牌'))
  if (mage.ticket_count) seat.append(text('', mage.ticket_count+' 票'))
  if (mage.passed) seat.append('已放弃')
  seat.disabled = !legal('aim','target_id',id)
  if (!seat.disabled) seat.classList.add('eligible')
  if (view.active_speaker_id === id) seat.classList.add('active')
  if (draft.payload?.target_id === id) seat.classList.add('selected')
  return seat
}
function roster(pub, me) {
  const players = box('players')
  for (const m of pub.mages) if (m !== me) players.append(playerSeat(m))
  const pile = button('pile', '弃牌 '+(pub.discards?.length || 0)+' 张', () => {
    dialog.querySelector('section').replaceChildren(node('h2','','公开弃牌'), node('p','',pub.discards?.join('、') || '暂无弃牌'))
    dialog.showModal()
  })
  pile.dataset.anchor = 'pile:discard'
  return node('header','',node('h1','','第 '+view.round_num+' 场 / 3　'+phases[view.phase]),players,
    box('tools', '牌库 '+pub.deck_count+' 张',pile))
}
function fighter(f, tickets, pub) {
  const n = f.number
  const chosen = draft.payload?.fighter === n
  const result = pub.round_result
  const line = result?.lines.find(x => x.number === n)
  const spells = (pub.spells || []).filter(s => s.fighter === n)
  const labels = line?.revealed || spells.map(s => s.down ? '暗咒 #'+s.place : s.name)
  const item = box('fighter')
  const title = box('label',node('em','',String(n)), text('name',f.name))
  const card = {
    asset_id: f.asset_id, instance_id: 'fighter-'+n,
    alt: n+'号 '+f.name+' · 强度 '+f.visible_strength,
    detail: '印刷强度 '+f.base+'，魔力 '+f.visible_mana+'，奖金 '+f.visible_prize+
      (f.undead ? '。不死族反转强度修正。' : '')+(result ? ' · '+f.ruling : '')
  }
  const action = view.phase === 'bet' ? 'ticket' : 'aim'
  const pick = legal(action,'fighter',n) ? () => choose(action,'fighter',n) : null
  const img = face(card, pick, labels.join('、'))
  if (labels.length) {
    const badge = button('attached','附咒 '+labels.length,() => inspect(card,labels.join('、')))
    const wrapper = box('art', img, badge)
    item.append(title,wrapper)
  } else item.append(title,img)
  const markers = box('markers')
  if (tickets.includes(n)) {
    item.classList.add('bet')
    markers.append(text('stamp','✓ 已押'))
  }
  if (chosen) {
    item.classList.add('wait')
    markers.append(text('pending',view.phase === 'bet' ? '◎ 待确认' : '◎ 目标'))
  }
  if (result?.winner === n) {
    item.classList.add('winner')
    markers.append(text('win','胜出'))
  } else if (result && f.ruling !== '无裁定') markers.append(text('win',f.ruling))
  const stat = (label,num) => node('span','',label[0],text('suffix',label[1]),' ',node('b','',String(num)))
  item.append(box('numbers',stat('强度',f.visible_strength),stat('魔力',f.visible_mana),node('b','coin',String(f.visible_prize))),markers)
  return item
}

function handCards(priv, hand) {
  const row = box('hand')
  row.dataset.anchor = 'zone:hand'
  for (const c of hand) {
    const id = c.instance_id
    const type = view.phase === 'play' ? mode : 'discard'
    const fee = c.fee
    const selectable = legal(type,'card_id',id)
    const el = face(c,selectable ? () => choose(type,'card_id',id) : null,
      fee ? '施放需付 '+fee+' 金币' : offer('scout') && !selectable ? '不能施放，可切换弃牌查验' : '')
    if (draft.payload?.card_id === id || priv.selected === id) el.classList.add('selected')
    if (offer('scout') && !selectable) el.classList.add('blocked')
    if (fee && type !== 'scout') el.append(text('fee','施放 −'+fee+' 金币'))
    row.append(el)
  }
  return row
}
// 暗咒可能改变最终奖金，预览只使用本席当前可见的奖值。
function payoutPreview(arena, picks) {
  return '按当前奖值命中可得 ' + picks.map(number => {
    const value = arena.find(f => f.number === number)?.visible_prize
    const gold = picks.length === 1 ? value * 2 : picks.length === 2 ? value : Math.ceil(value / 2)
    return number + '号 ' + (Number.isFinite(gold) ? gold : '—') + ' 金'
  }).join(' / ')
}
function instructions(pub,priv,hand) {
  const id = draft.payload?.card_id || priv.selected
  const card = hand.find(c => c.instance_id === id)
  const fee = card?.fee
  const fighter = pub.arena.find(f => f.number === draft.payload?.fighter)
  const target = fighter ? fighter.number+' 号'+fighter.name : ''
  const tickets = priv.tickets || []
  const action = draft.action_type
  if (notice) return [notice,'请检查底部浮条']
  if (view.phase === 'over' || view.phase === 'result') return [pub.summary,offer('continue') ? '在底部确认进入补牌' : '']
  if (readOnly || !view.allowed_actions.length) return [readOnly ? '只读视角' : '等待'+playerName(view.active_speaker_id),pub.summary]
  if (action === 'ticket' && target) {
    const title = (tickets.length ? '已押 '+tickets.join('、')+' 号，准备加押 ' : '拟押 ')+target
    const note = ['独押双倍','双押原奖','三押半奖向上取整，确认即封存'][tickets.length]
    return [title, note + ' · ' + payoutPreview(pub.arena, [...tickets, fighter.number])]
  }
  if (action && !['cast','aim','discard','scout'].includes(action)) return [offer(action)?.label || '请核对草稿','请在底部确认或取消']
  if (view.phase === 'bet') return tickets.length
    ? ['已押 '+tickets.join('、')+' 号 · 尚未封存',payoutPreview(pub.arena, tickets) + '。可加押、封存或撤回。']
    : ['点选一名斗士，再到底部确认','独押得双倍，双押得原奖，三押得半奖，向上取整。']
  if (view.phase === 'aim') {
    const label = offer('aim')?.label || '选择目标'
    const scout = label.includes('查验')
    const who = target || playerName(draft.payload?.target_id) || aimOptions().find(o => draft.payload?.[o.field] === o.value)?.label
    const details = scout ? '弃掉此牌，私看目标全部暗咒' : (card?.detail || '')
    return [(scout ? '弃牌查验' : card?.alt || label)+' → '+(who || label), details+(!scout && fee ? ' · 需付 '+fee+' 金币' : '')]
  }
  if (card) return [card.alt+' · '+(offer(action)?.label || '等待确认'),action === 'scout' ? '确认后选择查验对象，不支付金币。' : card.detail+(fee ? ' · 施放需付 '+fee+' 金币' : '')]
  if (view.phase === 'play') return mode === 'scout'
    ? ['点手牌预填弃牌查验','确认后选一名斗士，私看全部暗咒。']
    : ['点手牌预填施法，再到底部确认','灰色牌不能施放。可切换弃牌查验，或在底部放弃本场余下施法。']
  return [view.phase === 'forget' ? '请选择一张手牌弃掉' : '可先弃牌，再在底部补牌',pub.summary]
}

function options(pub, me) {
  const row = box('options')
  if (offer('scout')) {
    row.classList.add('modes')
    for (const [type, label] of [['cast','施法'],['scout','弃牌查验']]) {
      if (!offer(type)) continue
      const btn = button('switch',label,() => {
        if (draft.busy) return
        if (draft.action_type && draft.action_type !== type) actions.cancel()
        mode = type
        render()
      })
      btn.setAttribute('aria-pressed', String(type === mode))
      if (type === mode) btn.classList.add('selected')
      row.append(btn)
    }
  }
  if (me && legal('aim','target_id',me.actor_id)) {
    row.append(button('option','选择自己',() => choose('aim','target_id',me.actor_id)))
  }
  for (const {field,value,label} of aimOptions()) {
    const selected = draft.payload?.[field] === value
    row.append(button('option'+(selected?' selected':''),label,() => choose('aim',field,value)))
  }
  const spells = (pub.spells || []).filter(s => !s.fighter)
  if (spells.length) {
    const list = spells.map(s => s.on+' · '+s.name).join('、')
    row.append(button('option','持续咒语 '+spells.length,() => {
      dialog.querySelector('section').replaceChildren(node('p','',list))
      dialog.showModal()
    }))
  }
  return row
}
function render() {
  if (!view) return
  const pub = view.public_state
  const priv = view.private_state || {}
  const me = pub.mages.find(m => m.actor_id === view.viewer_id)
  const tickets = priv.tickets || []
  // 仅本席有手牌实例。抽屉开头按同一顺序提供牌面，不读取后续押注和查验记录。
  const entries = view.ui_directives.find(d => d.component === 'secret_drawer')?.entries || []
  const hand = (priv.hand || []).map((c,i) => ({
    instance_id:c.card_id, fee:c.fee, asset_id:entries[i].asset_id,
    alt:entries[i].label, detail:entries[i].content
  }))
  const judge = { asset_id:pub.judge.asset_id, alt:pub.judge.name, instance_id:'arena-judge' }
  const rule = pub.judge.confused ? '混乱 · 不作魔力裁定，施法禁令仍有效' : pub.judge.rule
  const judgeBar = button('judge',picture(judge),() => inspect(judge,rule))
  judgeBar.dataset.instanceId = judge.instance_id
  judgeBar.append(node('strong','','裁判 · '+pub.judge.name),text('',rule))
  const arena = box('arena')
  arena.dataset.anchor = 'zone:arena'
  pub.arena.forEach(f => arena.append(fighter(f,tickets,pub)))
  const [title,detail] = instructions(pub,priv,hand)
  const info = box('hint'+(draft.action_type ? ' drafting':''),node('b','',title),text('',detail))
  info.setAttribute('role','status')
  const identity = box('identity')
  if (me) {
    identity.dataset.anchor = 'seat:'+me.actor_id
    identity.append(text('name',playerName(me.actor_id)),text('coin',me.gold),'手牌 '+me.hand_count+' 张')
  }
  const mine = box('mine',me ? (view.phase === 'bet' ? '我的押票 '+tickets.length+' 张' : '我的押注 '+tickets.join('、')) : '')
  mine.dataset.anchor = 'slot:secret_drawer'
  const tools = options(pub,me)
  const ledger = box('ledger')
  if (pub.round_result) {
    pub.mages.forEach((m,i) => ledger.append(box('score',text('name',playerName(m.actor_id)),
      '押 '+pub.round_result.tickets[i].join('、')+' 号',text('coin','+'+pub.round_result.gains[i]))))
  }
  const guide = box('guide',identity,info,mine)
  board.dataset.phase = view.phase
  const content = [roster(pub,me),judgeBar]
  if (view.phase === 'bet') content.push(guide,arena)
  else content.push(arena,guide)
  if (ledger.childElementCount) content.push(ledger)
  if (tools.classList.contains('modes')) mine.prepend(tools)
  else if (tools.childElementCount) content.push(tools)
  if (hand.length) content.push(handCards(priv,hand))
  board.replaceChildren(...content)
}

const actions = window.AtpActions.connect({
  onState(next) {
    if (!view || readOnly) return
    draft = next
    if (['scout','cast'].includes(next.action_type)) mode = next.action_type
    notice = ''
    render()
  },
  onResult(result) {
    if (!latest || result.request_id !== latest) return
    latest = undefined
    if (!result.ok && !['已取消','草稿已替换','当前行动已失效'].includes(result.error)) {
      notice = result.error || '无法预填草稿'
      render()
    }
  }
})
let autoHeight = false
function reportHeight() {
  if (!autoHeight) return
  const height = Math.ceil(board.getBoundingClientRect().height) + 2
  if (Number.isFinite(height) && height > 0) {
    parent.postMessage({ type: 'resize', height }, '*')
  }
}
window.addEventListener('message', ({source,data}) => {
  if (source !== parent || !data) return
  if (data.type === 'layout_mode') {
    autoHeight = data.height === 'auto'
    document.documentElement.classList.toggle('allocated', !autoHeight)
    if (autoHeight) reportHeight()
    return
  }
  if (data.type !== 'view_sync' || !data.view) return
  const next = data.view
  const reset = view?.room_id !== next.room_id || view?.viewer_id !== next.viewer_id
  arenaMotion.before(reset)
  readOnly = data.read_only !== false
  const key = JSON.stringify([next.room_id,next.viewer_id,next.phase_seq,next.phase,next.round_num,readOnly])
  view = next
  if (scope !== key) {
    scope = key
    dialog.close()
    draft = {}
    latest = undefined
    notice = ''
    mode = offer('cast') ? 'cast' : 'scout'
  }
  render()
  reportHeight()
  arenaMotion.play(data)
})
new ResizeObserver(reportHeight).observe(board)
parent.postMessage({ type:'ready' }, '*')
