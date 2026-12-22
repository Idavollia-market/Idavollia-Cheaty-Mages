/** 竞技场演出。用上帧位置补齐已打出的手牌锚点，素材只取当前演出授权的牌面。 */
const arenaMotion = (() => {
  const board = document.getElementById('board')
  const effects = document.getElementById('effects')
  const skip = document.getElementById('skip')
  const motion = window.AtpSandboxMotion
  let previous, speed = 1
  const running = []
  function clear() {
    for (const animation of running.splice(0)) animation.cancel()
    effects.replaceChildren()
    skip.hidden = true
  }
  const scheduler = motion.createSandboxMotionScheduler({
    root: board, onComplete: clear,
    onGroup({ cues, anchors, mode }) {
      clear()
      skip.hidden = mode !== 'queue'
      for (const cue of cues) {
        const key = motion.anchorKey(cue.to)
        const end = anchors.get(key)
        const startKey = motion.anchorKey(cue.from)
        const start = previous?.get(startKey) || anchors.get(startKey)
        if (start && end && ['move', 'peek'].includes(cue.kind)) {
          const card = document.createElement('img')
          card.src = 'cards/' + (cue.face === 'down' ? 'back' : cue.subject.asset_id) + '.webp'
          card.style.left = end.cx + 'px'
          card.style.top = end.cy + 'px'
          effects.append(card)
          running.push(card.animate([
            { translate: (start.cx - end.cx) + 'px ' + (start.cy - end.cy) + 'px' },
            { translate: '0 0', opacity: 0.2 }
          ], { duration: 320 / speed, fill: 'forwards', easing: 'ease-out' }))
        } else if (end) {
          const node = Array.from(board.querySelectorAll('[data-anchor],[data-instance-id]'))
            .find(el => el.dataset.anchor === key || 'instance:' + el.dataset.instanceId === key)
          if (node) running.push(node.animate([{ filter:'brightness(1.65)' }, { filter:'none' }], { duration:440 / speed }))
        }
      }
    }
  })
  skip.onclick = () => scheduler.skip()
  board.addEventListener('pointerdown', () => scheduler.preempt())
  return {
    before(reset) {
      if (reset) { scheduler.preempt(); scheduler.resetHistory() }
      previous = reset ? null : motion.measureAnchors(board)
    },
    play(data) {
      speed = Number.isFinite(data.speed) && data.speed > 0 ? data.speed : 1
      scheduler.setSpeed(speed)
      scheduler.schedule(data.presentation)
    }
  }
})()
