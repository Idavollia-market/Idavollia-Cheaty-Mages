/** 诈赌巫师竞技场。视角、牌面、可行动作均来自宿主，点选只更新原生浮条草稿。 */
const board = document.getElementById('board')
const dialog = document.getElementById('inspection')
const phases = { bet:'秘密押注', play:'轮流施法', aim:'选择目标', forget:'记忆丧失', result:'本场结算', refill:'整理与补牌', over:'终局' }
let view, scope, latest, notice, mode
let draft = {}, readOnly = true
let hand = [], known = new Map()
const sections = new Map()

// 未变的分区保留原节点、焦点和图片。草稿回执只更新提示与选中状态。
function section(key, inputs, build) {
  const token = JSON.stringify(inputs)
  const old = sections.get(key)
  if (old?.token === token) return old.el
  const el = build()
  sections.set(key, { token, el })
  old?.el.replaceWith(el)
  return el
}
function arrange(parent, elements) {
  elements.forEach((el, i) => {
    if (parent.children[i] !== el) parent.insertBefore(el, parent.children[i] || null)
  })
  while (parent.childElementCount > elements.length) parent.lastElementChild.remove()
}
function aimHint(n) {
  return offer('aim')?.payload_schema?.properties?.fighter?.oneOf?.find(o => o.const === n)?.title
}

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
  const show = () => { if (el.isConnected) inspect(card, extra) }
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
  if (!readOnly) return view.allowed_actions.find(a => a.action_type === type)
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
  if (mage.passed) seat.append(text('passed','已放弃'))
  seat.disabled = !legal('aim','target_id',id)
  if (!seat.disabled) seat.classList.add('eligible')
  if (view.active_speaker_id === id) seat.classList.add('active')
  seat.dataset.actor = id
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
function fighter(f, pub) {
  const n = f.number
  const result = pub.round_result
  const line = result?.lines.find(x => x.number === n)
  const spells = (pub.spells || []).filter(s => s.fighter === n)
  const labels = line?.revealed || spells.map(s => {
    if (!s.down) return '#'+s.place+' '+s.name
    const secret = known.get(s.place)
    return '#'+s.place+' '+(secret ? '已知暗咒 · '+secret : '未知暗咒')
  })
  const item = box('fighter')
  const title = box('label',node('em','',String(n)), text('name',f.name))
  if (f.undead) title.append(text('reverse','反转'))
  const card = {
    asset_id: f.asset_id, instance_id: 'fighter-'+n,
    alt: n+'号 '+f.name+' · 强度 '+f.visible_strength,
    detail: '印刷强度 '+f.base+'，魔力 '+f.visible_mana+'，奖金 '+f.visible_prize+
      (f.undead ? '。不死族反转强度修正。' : '')+(result ? ' · '+f.ruling : '')
  }
  const detail = labels.join('\n')
  const img = face(card, () => {
    const action = view.phase === 'bet' ? 'ticket' : 'aim'
    if (legal(action,'fighter',n)) choose(action,'fighter',n)
    else inspect(card,detail)
  }, detail)
  img.dataset.tip = img.title
  const wrapper = box('art',img)
  if (labels.length) {
    const seen = !line && spells.some(s => s.down && known.has(s.place))
    const badge = button('attached'+(seen?' seen':''), (seen?'◆ ':'')+'附咒 '+labels.length, () => inspect(card,detail))
    badge.title = detail
    wrapper.append(badge)
  }
  item.append(title,wrapper)
  // 手机上整行都可选，附咒按钮仍只打开详情。
  item.onclick = e => { if (!e.target.closest('button')) img.click() }
  const markers = box('markers')
  markers.append(text('stamp','✓ 已押'))
  markers.append(text('pending',''))
  if (result?.winner === n) {
    item.classList.add('winner')
    markers.append(text('win','胜出'))
  } else if (result && f.ruling !== '无裁定') markers.append(text('win',f.ruling))
  const stat = (label,num) => node('span','',label[0],text('suffix',label[1]),' ',node('b','',String(num)))
  item.append(box('numbers',stat('强度',f.visible_strength),stat('魔力',f.visible_mana),node('b','coin',String(f.visible_prize))),markers)
  return item
}

function handType() {
  return view.phase === 'play' ? mode : 'discard'
}
function handCard(c) {
  const id = c.instance_id
  const extra = c.fee ? '施放需付 '+c.fee+' 金币' : c.reason
  const el = face(c, () => {
    const type = handType()
    if (legal(type,'card_id',id)) choose(type,'card_id',id)
    else inspect(c,extra)
  },extra)
  el.append(text('caption',c.alt))
  if (extra) el.append(text('fee',c.fee ? '施放 −'+c.fee+' 金币' : c.reason))
  return el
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
  if (view.phase === 'refill' && priv.refill) {
    const {draw,cap} = priv.refill
    const kept = hand.length - (card && action === 'discard' ? 1 : 0)
    const count = Math.min(draw, Math.max(0,cap-kept))
    return [card ? '准备弃掉「'+card.alt+'」' : '整理手牌 · 可继续弃牌或补牌',
      '保留 '+kept+' 张，最多补 '+count+' 张 · 手牌上限 '+cap+' 张']
  }
  if (action === 'ticket' && target) {
    const title = (tickets.length ? '已押 '+tickets.join('、')+' 号，准备加押 ' : '拟押 ')+target
    const note = ['独押双倍','双押原奖','三押半奖向上取整，确认即封存'][tickets.length]
    return [title, note + ' · ' + payoutPreview(pub.arena, [...tickets, fighter.number])]
  }
  if (action === 'seal_bet') return ['准备封存 '+tickets.join('、')+' 号票',payoutPreview(pub.arena,tickets)]
  if (action && !['cast','aim','discard','scout'].includes(action)) return [offer(action)?.label || '请核对草稿','请在底部确认或取消']
  if (view.phase === 'bet') return tickets.length
    ? ['已押 '+tickets.join('、')+' 号 · 尚未封存',payoutPreview(pub.arena, tickets) + '。可加押、封存或撤回。']
    : ['点选一名斗士，再到底部确认','独押得双倍，双押得原奖，三押得半奖，向上取整。']
  if (view.phase === 'aim') {
    const label = offer('aim')?.label || '选择目标'
    const scout = label.includes('查验')
    const who = (fighter && aimHint(fighter.number)) || target || playerName(draft.payload?.target_id) || aimOptions().find(o => draft.payload?.[o.field] === o.value)?.label
    const details = scout ? '弃掉此牌，私看目标全部暗咒' : (card?.detail || '')
    return [(scout ? '弃牌查验' : card?.alt || label)+' → '+(who || label), details+(!scout && fee ? ' · 需付 '+fee+' 金币' : '')]
  }
  if (card) return [card.alt+' · '+(offer(action)?.label || '等待确认'),action === 'scout' ? '确认后选择查验对象，不支付金币。' : card.detail+(fee ? ' · 施放需付 '+fee+' 金币' : '')]
  if (view.phase === 'play') return mode === 'scout'
    ? ['点手牌预填弃牌查验','确认后选一名斗士，私看全部暗咒。']
    : ['点手牌选择咒语，再到底部确认','灰色牌仍可弃掉查验。放弃后，本场不能再施法。']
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
        if (draft.action_type && draft.action_type !== type) {
          actions.cancel()
          draft = {}
        }
        mode = type
        refreshDraft()
      })
      btn.dataset.mode = type
      if (type === mode) btn.classList.add('selected')
      row.append(btn)
    }
  }
  if (me && legal('aim','target_id',me.actor_id)) {
    const self = button('option','选择自己',() => choose('aim','target_id',me.actor_id))
    self.dataset.field = 'target_id'
    self.dataset.choice = JSON.stringify(me.actor_id)
    row.append(self)
  }
  for (const {field,value,label} of aimOptions()) {
    const option = button('option',label,() => choose('aim',field,value))
    option.dataset.choice = JSON.stringify(value)
    option.dataset.field = field
    row.append(option)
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
function refreshDraft() {
  const data = draft.payload || {}
  const pub = view.public_state
  const priv = view.private_state || {}
  const [title,detail] = instructions(pub,priv,hand)
  const info = board.querySelector('.hint')
  info.classList.toggle('drafting',!!draft.action_type)
  if (info.firstChild.textContent !== title) info.firstChild.textContent = title
  if (info.lastChild.textContent !== detail) info.lastChild.textContent = detail
  for (const el of board.querySelectorAll('.seat')) el.classList.toggle('selected',data.target_id === el.dataset.actor)
  for (const el of board.querySelectorAll('[data-choice]')) {
    el.classList.toggle('selected',JSON.stringify(data[el.dataset.field]) === el.dataset.choice)
  }
  for (const el of board.querySelectorAll('.switch')) {
    const on = mode === el.dataset.mode
    el.classList.toggle('selected',on)
    el.setAttribute('aria-pressed',String(on))
  }
  board.querySelectorAll('.fighter').forEach((el,i) => {
    const n = pub.arena[i].number
    const chosen = data.fighter === n
    const pick = legal(view.phase === 'bet' ? 'ticket' : 'aim','fighter',n)
    el.classList.toggle('wait',chosen)
    el.classList.toggle('available',pick)
    const tag = el.querySelector('.pending')
    const label = chosen ? (view.phase === 'bet' ? '待确认' : '目标') : ''
    if (tag.textContent !== label) tag.textContent = label
    const img = el.querySelector('.face')
    img.setAttribute('aria-pressed',String(chosen))
    const hint = aimHint(n)
    const tip = hint ? hint+' · 右键或长按放大' : img.dataset.tip
    if (img.title !== tip) img.title = tip
    el.classList.toggle('excluded', !!offer('aim')?.payload_schema?.properties?.fighter && !pick)
  })
  board.querySelectorAll('.hand .face').forEach((el,i) => {
    const c = hand[i]
    const selected = (data.card_id || priv.selected) === c.instance_id
    const cast = handType() === 'cast' && offer('scout')
    el.classList.toggle('selected',selected)
    el.setAttribute('aria-pressed',String(selected))
    el.classList.toggle('blocked',!!cast && !legal('cast','card_id',c.instance_id))
    const badge = el.querySelector('.fee')
    if (badge) badge.hidden = !cast
  })
}

function render() {
  const pub = view.public_state
  const priv = view.private_state || {}
  const me = pub.mages.find(m => m.actor_id === view.viewer_id)
  const tickets = priv.tickets || []
  const entries = view.ui_directives.find(d => d.component === 'secret_drawer')?.entries || []
  known = new Map((priv.known_spells || []).map(s => [s.place,entries[s.drawer_index]?.content]))
  hand = (priv.hand || []).map((c,i) => ({
    instance_id:c.card_id, fee:c.fee, asset_id:entries[i]?.asset_id || 'back',
    alt:entries[i]?.label || '手牌', detail:entries[i]?.content || '',
    reason:c.forbidden ? (pub.bribe_rule ? '金币不足' : '裁判禁止') : c.no_target ? '无合法目标' : ''
  }))
  const header = section('roster',[view.players,view.active_speaker_id,view.round_num,view.phase,
    pub.mages,pub.deck_count,pub.discards,offer('aim')?.payload_schema?.properties?.target_id],() => roster(pub,me))
  const judgeBar = section('judge',pub.judge,() => {
    const judge = { asset_id:pub.judge.asset_id, alt:pub.judge.name, instance_id:'arena-judge' }
    const rule = pub.judge.confused ? '混乱 · 不作魔力裁定，施法禁令仍有效' : pub.judge.rule
    const bar = button('judge',picture(judge),() => inspect(judge,rule))
    bar.dataset.instanceId = judge.instance_id
    bar.append(node('strong','','裁判 · '+pub.judge.name),text('',rule))
    return bar
  })
  const arena = section('arena',[],() => box('arena'))
  arena.dataset.anchor = 'zone:arena'
  arrange(arena,pub.arena.map(f => {
    const attached = (pub.spells || []).filter(s => s.fighter === f.number).map(s => [s,known.get(s.place)])
    return section('fighter-'+f.number,[f,attached,pub.round_result],() => fighter(f,pub))
  }))
  for (const [i,el] of Array.from(arena.children).entries()) {
    el.classList.toggle('bet',tickets.includes(pub.arena[i].number))
  }
  const guide = section('guide',[me,view.players,view.phase,tickets,view.allowed_actions,pub.spells,readOnly],() => {
    const identity = box('identity')
    if (me) {
      identity.dataset.anchor = 'seat:'+me.actor_id
      identity.append(text('name',playerName(me.actor_id)),text('coin',me.gold),'手牌 '+me.hand_count+' 张')
    }
    const mine = box('mine',me ? (tickets.length ? '我的押票 '+tickets.join('、')+' 号' : '尚未押注') : '')
    mine.dataset.anchor = 'slot:secret_drawer'
    const info = box('hint',node('b','',''),text('',''))
    info.setAttribute('role','status')
    const tools = options(pub,me)
    const row = box('guide',identity,info,mine)
    if (tools.classList.contains('modes')) mine.prepend(tools)
    else if (tools.childElementCount) row.append(tools)
    return row
  })
  const content = [header,judgeBar,arena,guide]
  if (pub.round_result) content.push(section('ledger',[view.players,pub.round_result],() => {
    const ledger = box('ledger')
    pub.mages.forEach((m,i) => ledger.append(box('score',text('name',playerName(m.actor_id)),
      '押 '+pub.round_result.tickets[i].join('、')+' 号',text('coin','+'+pub.round_result.gains[i]))))
    return ledger
  }))
  const row = section('hand',[],() => box('hand'))
  row.dataset.anchor = 'zone:hand'
  arrange(row,hand.map(c => section(c.instance_id,c,() => handCard(c))))
  if (hand.length) content.push(row)
  board.dataset.phase = view.phase
  arrange(board,content)
  for (const [key,{el}] of sections) if (!el.isConnected) sections.delete(key)
  refreshDraft()
}

const actions = window.AtpActions.connect({
  onState(next) {
    if (!view || readOnly) return
    draft = next
    if (['scout','cast'].includes(next.action_type)) mode = next.action_type
    notice = ''
    refreshDraft()
  },
  onResult(result) {
    if (!latest || result.request_id !== latest) return
    latest = undefined
    if (!result.ok && !['已取消','草稿已替换','当前行动已失效'].includes(result.error)) {
      notice = result.error || '无法预填草稿'
      refreshDraft()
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
  const rewind = next.phase_seq < view?.phase_seq || next.round_num < view?.round_num ||
    (view?.public_state.round_result && !next.public_state.round_result)
  const clear = reset || rewind || readOnly !== (data.read_only !== false)
  arenaMotion.before(clear)
  if (clear) {
    sections.clear()
    board.replaceChildren()
  }
  readOnly = data.read_only !== false
  const key = JSON.stringify([next.room_id,next.viewer_id,next.phase_seq,next.phase,next.round_num,next.active_speaker_id,readOnly])
  view = next
  if (clear || scope !== key) {
    scope = key
    dialog.close()
    dialog.querySelector('section').replaceChildren()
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
