/** 押注簿。赛中显示封票数量，裁判结算后按公开赛果列出各席押号与奖金。 */
const bet = document.getElementById('bet')
const ticket = document.getElementById('ticket')
const undo = document.getElementById('undo')
const seal = document.getElementById('seal')
const choose = document.getElementById('choose')
const ledger = connectPanel((view, panel, reset) => {
  const state = view.public_state
  const result = state.round_result
  document.getElementById('round').textContent = '第 ' + view.round_num + ' 场'
  document.getElementById('ticket-heading').textContent = result ? '押号' : '封票'
  document.getElementById('gain-heading').hidden = !result
  const rows = state.mages.map((mage, i) => {
    const row = document.createElement('tr')
    const name = document.createElement('th')
    name.scope = 'row'
    name.textContent = view.players.find(p => p.actor_id === mage.actor_id)?.display_name ?? mage.actor_id
    row.append(name)
    row.insertCell().textContent = result ? result.tickets[i].join('、') : mage.ticket_count + ' 张'
    if (result) row.insertCell().textContent = '+' + result.gains[i]
    row.insertCell().textContent = mage.gold
    return row
  })
  document.getElementById('accounts').replaceChildren(...rows)

  const numbers = panel.fighters('ticket')
  syncFighters(ticket, state.arena.filter(f => numbers.includes(f.number)), reset)
  bet.hidden = numbers.length === 0
  choose.disabled = panel.busy || !numbers.length
  const ownTickets = view.private_state.tickets ?? []
  const selected = document.getElementById('selected')
  selected.hidden = !numbers.length || !ownTickets.length
  selected.textContent = selected.hidden ? '' : '已选：' + ownTickets.map(n => n + '号').join('、')
  choose.textContent = ownTickets.length === 2 ? '选第三票并封存' : '选票'
  undo.hidden = !panel.action('undo_ticket')
  seal.hidden = !panel.action('seal_bet')
  undo.disabled = seal.disabled = panel.busy
})
choose.addEventListener('click', () => ledger.submit('ticket', Number(ticket.value)))
undo.addEventListener('click', () => ledger.submit('undo_ticket'))
seal.addEventListener('click', () => ledger.submit('seal_bet'))
