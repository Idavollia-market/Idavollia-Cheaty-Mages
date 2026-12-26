//! 竞技场权威状态、发牌与逐场计分。隐牌、票号和抽牌顺序仅由规则实例持有。

use crate::cards::{Class, Effect, Fighter, Judge, Ruling, Spell};
use alloc::{format, string::String, vec, vec::Vec};
use plugin_sdk::{PluginRng, abi::*};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// 每次进手分配新编号，洗回牌库后无法从旧编号追踪牌面。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Held {
    pub id: u32,
    pub spell: Spell,
}
impl Held {
    pub fn key(self) -> String {
        format!("scroll-{:08x}", self.id)
    }
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub(crate) struct Mage {
    pub hand: Vec<Held>,
    pub tickets: Vec<u8>,
    pub gold: u32,
    pub passed: bool,
}

/// 场上目标；斗士号沿用押注票的 1 到 5，席位则使用排序后的下标。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Target {
    Fighter(u8),
    Player(usize),
    Judge,
    Spell(u32),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Attached {
    pub serial: u32,
    pub spell: Spell,
    pub target: Target,
    /// 记录施法者与已查验此牌的座位。牌转移仍保留已知信息。
    pub known_by: u8,
}
impl Attached {
    pub fn hidden(&self) -> bool {
        self.spell.def().class == Class::Enchant
    }
    pub fn known(&self, seat: usize) -> bool {
        self.known_by & (1 << seat) != 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Stage {
    Bet,
    Play,
    /// 持牌人私下选定牌张，确定最后一个目标时才扣费、移牌并公告。
    Aim {
        card: Held,
        scout: bool,
        moving: Option<u32>,
    },
    Forget {
        caster: usize,
    },
    Result,
    Refill,
    Over,
}
impl Stage {
    pub fn key(self) -> &'static str {
        match self {
            Self::Bet => "bet",
            Self::Play => "play",
            Self::Aim { .. } => "aim",
            Self::Forget { .. } => "forget",
            Self::Result => "result",
            Self::Refill => "refill",
            Self::Over => "over",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct ScoreLine {
    pub number: u8,
    pub fighter: Fighter,
    pub mana: i16,
    pub strength: i16,
    pub prize: u32,
    pub ruling: Ruling,
    /// 翻牌时逐张记录，使裁判解除后仍能查阅该斗士为何得到这一裁定。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub revealed: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Outcome {
    pub winner: Option<u8>,
    pub lines: Vec<ScoreLine>,
    pub tickets: Vec<Vec<u8>>,
    pub gains: Vec<u32>,
}

/// 独立于查看者的完整对局。公开编号来自放置次序，与手牌编号的分配互相独立。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Board {
    pub room: String,
    pub seats: Vec<PlayerSeatView>,
    pub mages: Vec<Mage>,
    pub round: u32,
    pub stage: Stage,
    pub starter: usize,
    pub active: usize,
    pub bribe: bool,
    pub stock: Vec<Spell>,
    pub discard: Vec<Spell>,
    pub fighters: Vec<Fighter>,
    pub bench: Vec<Fighter>,
    pub judges: Vec<Judge>,
    pub former_judges: Vec<Judge>,
    pub judge: Option<Judge>,
    pub sample: Option<Class>,
    pub placed: Vec<Attached>,
    pub next_card: u32,
    pub next_place: u32,
    pub outcome: Option<Outcome>,
    pub note: String,
}

/// 所有规则与演出共用的可见性边界。
pub(crate) fn public_event(kind: &str, actor: Option<&str>, payload: Value) -> NewEvent {
    NewEvent {
        event_type: kind.into(),
        actor_id: actor.map(String::from),
        payload,
        visibility: VisibilityScope::Public,
    }
}
pub(crate) fn private_event(kind: &str, actor: &str, payload: Value) -> NewEvent {
    NewEvent {
        event_type: kind.into(),
        actor_id: Some(actor.into()),
        payload,
        visibility: VisibilityScope::Players {
            targets: vec![actor.into()],
        },
    }
}

impl Board {
    pub fn new(room: String, seats: Vec<PlayerSeatView>) -> Self {
        Self {
            room,
            mages: vec![Mage::default(); seats.len()],
            seats,
            round: 1,
            stage: Stage::Bet,
            starter: 0,
            active: 0,
            bribe: false,
            stock: vec![],
            discard: vec![],
            fighters: vec![],
            bench: vec![],
            judges: vec![],
            former_judges: vec![],
            judge: None,
            sample: None,
            placed: vec![],
            next_card: 1,
            next_place: 1,
            outcome: None,
            note: String::new(),
        }
    }
    pub fn decode(data: Value) -> Result<Self, AbiError> {
        serde_json::from_value(data)
            .map_err(|_| AbiError::new("invalid_state", "无法读取竞技场局面"))
    }
    pub fn encode(&self) -> Result<Value, AbiError> {
        serde_json::to_value(self).map_err(|_| AbiError::new("invalid_state", "无法保存竞技场局面"))
    }
    pub fn phase(&self) -> Phase {
        Phase {
            name: self.stage.key().into(),
            round_num: self.round,
            floor_mode: FloorMode::Sequential,
            active_speaker_id: (self.stage != Stage::Over)
                .then(|| self.seats[self.active].actor_id.clone()),
        }
    }
    pub fn seat_index(&self, id: &str) -> Option<usize> {
        self.seats.iter().position(|s| s.actor_id == id)
    }
    pub fn following(&self, seat: usize) -> usize {
        (seat + 1) % self.seats.len()
    }
    pub fn fighter(&self, number: u8) -> Fighter {
        self.fighters[usize::from(number - 1)]
    }
    pub fn opening_hand(&self) -> usize {
        match self.seats.len() {
            3 | 4 => 8,
            5 => 6,
            _ => 5,
        }
    }
    pub fn refill_limits(&self) -> (usize, usize) {
        if self.seats.len() <= 4 {
            (4, 8)
        } else {
            (3, 6)
        }
    }
    pub fn sample_class(&self) -> Option<Class> {
        self.sample
    }
    pub fn target_label(&self, target: Target) -> String {
        match target {
            Target::Fighter(n) => format!("{n}号 {}", self.fighter(n).def().name),
            Target::Player(i) => self.seats[i].display_name.clone(),
            Target::Judge => "裁判".into(),
            Target::Spell(n) => format!("第 {n} 道咒语"),
        }
    }

    pub fn start(&mut self, bribe: bool, rng: &mut impl PluginRng, events: &mut Vec<NewEvent>) {
        self.bribe = bribe;
        self.stock = Spell::deck();
        rng.shuffle(&mut self.stock);
        self.judges = Judge::ALL.to_vec();
        rng.shuffle(&mut self.judges);
        for i in 0..self.mages.len() {
            self.mages[i].gold = if bribe { 2 } else { 0 };
            self.draw_hand(i, self.opening_hand(), rng, events);
        }
        self.open_round(rng, events);
    }
    fn pop_spell(&mut self, rng: &mut impl PluginRng) -> Option<Spell> {
        if self.stock.is_empty() {
            core::mem::swap(&mut self.stock, &mut self.discard);
            rng.shuffle(&mut self.stock);
        }
        self.stock.pop()
    }
    pub fn draw_hand(
        &mut self,
        seat: usize,
        count: usize,
        rng: &mut impl PluginRng,
        events: &mut Vec<NewEvent>,
    ) {
        for _ in 0..count {
            let Some(spell) = self.pop_spell(rng) else {
                break;
            };
            let held = Held {
                id: self.next_card,
                spell,
            };
            self.next_card += 1;
            self.mages[seat].hand.push(held);
            events.push(private_event(
                "scroll_drawn",
                &self.seats[seat].actor_id,
                json!({"card_id":held.key(),"kind":spell.0}),
            ));
        }
    }
    pub fn take_hand(&mut self, seat: usize, card: Held) {
        let pos = self.mages[seat]
            .hand
            .iter()
            .position(|c| *c == card)
            .expect("手牌已经合法动作校验");
        self.mages[seat].hand.remove(pos);
    }
    pub fn change_judge(&mut self, rng: &mut impl PluginRng) {
        if let Some(old) = self.judge.take() {
            self.former_judges.push(old);
        }
        self.sample = None;
        self.clear_target(Target::Judge);
        if self.judges.is_empty() {
            core::mem::swap(&mut self.former_judges, &mut self.judges);
            rng.shuffle(&mut self.judges);
        }
        self.judge = self.judges.pop();
        if self.judge == Some(Judge::Fickle)
            && let Some(card) = self.pop_spell(rng)
        {
            // 判定牌立即公开弃置。洗回后，裁判仍按首次抽出的类别执法。
            self.sample = Some(card.def().class);
            self.discard.push(card);
        }
    }
    pub fn open_round(&mut self, rng: &mut impl PluginRng, events: &mut Vec<NewEvent>) {
        for placed in self.placed.drain(..) {
            self.discard.push(placed.spell);
        }
        let leaders = self.richest();
        self.starter = leaders[rng.gen_range_usize(0..leaders.len())];
        self.active = self.starter;
        self.bench = (1..=10).map(Fighter).collect();
        rng.shuffle(&mut self.bench);
        self.fighters = self.bench.split_off(5);
        for mage in &mut self.mages {
            mage.tickets.clear();
            mage.passed = false;
        }
        self.change_judge(rng);
        self.outcome = None;
        self.stage = Stage::Bet;
        self.note = format!(
            "第 {} 场开赛，{}先秘密押注。",
            self.round, self.seats[self.starter].display_name
        );
        events.push(public_event(
            "arena_opened",
            None,
            json!({"round":self.round,"starter":self.seats[self.starter].actor_id}),
        ));
    }
    pub fn richest(&self) -> Vec<usize> {
        let max = self.mages.iter().map(|m| m.gold).max().unwrap_or(0);
        (0..self.mages.len())
            .filter(|&i| self.mages[i].gold == max)
            .collect()
    }
    pub fn attach(&mut self, spell: Spell, target: Target) -> u32 {
        let serial = self.next_place;
        self.next_place += 1;
        self.placed.push(Attached {
            serial,
            spell,
            target,
            known_by: 1 << self.active,
        });
        serial
    }
    pub fn attachment(&self, serial: u32) -> Option<&Attached> {
        self.placed.iter().find(|p| p.serial == serial)
    }
    pub fn root_target(&self, p: &Attached) -> Target {
        // 牌组只有一张「复制」。只有它以场上咒语为目标，且不能选自己。
        if let Target::Spell(id) = p.target {
            self.attachment(id).map_or(p.target, |root| root.target)
        } else {
            p.target
        }
    }
    pub fn has_effect(&self, target: Target, effect: Effect) -> bool {
        self.placed
            .iter()
            .any(|p| p.target == target && p.spell.def().effect == effect)
    }
    pub fn remove_spell(&mut self, serial: u32) {
        // 持续咒语的对象离场时，附着于该对象的复制也归入公开弃牌。
        self.placed.retain(|p| {
            let removed = p.serial == serial || p.target == Target::Spell(serial);
            if removed {
                self.discard.push(p.spell);
            }
            !removed
        });
    }
    pub fn clear_target(&mut self, target: Target) {
        let ids: Vec<_> = self
            .placed
            .iter()
            .filter(|p| p.target == target)
            .map(|p| p.serial)
            .collect();
        for id in ids {
            self.remove_spell(id);
        }
    }
    /// 明面预估仅使用公开的修正。翻牌结算时才将暗咒计入强度、奖金和裁定。
    pub fn score_line(&self, number: u8, reveal: bool) -> ScoreLine {
        self.calculate_line(number, reveal, None)
    }

    /// 仅用明牌、本席确知的暗咒及拟施放的牌预估，不修改牌桌或消耗随机数。
    pub fn forecast(&self, number: u8, spell: Spell) -> ScoreLine {
        self.calculate_line(number, false, Some(spell))
    }

    fn calculate_line(&self, number: u8, reveal: bool, pending: Option<Spell>) -> ScoreLine {
        let fighter = self.fighter(number);
        let mut mana = 0;
        let mut bonus = 0;
        let mut prize = fighter.def().prize;
        let mut revealed = Vec::new();
        let placed = self.placed.iter().filter(|p| {
            p.target == Target::Fighter(number)
                && (reveal || !p.hidden() || (pending.is_some() && p.known(self.active)))
        }).map(|p| {
            let copied = self.has_effect(Target::Spell(p.serial), Effect::CopySpell);
            (p.spell, if copied { 2 } else { 1 })
        });
        for (spell, times) in placed.chain(pending.map(|s| (s, 1))) {
            let s = spell.def();
            if reveal {
                revealed.push(if times == 2 {
                    format!("{}（复制）", s.name)
                } else {
                    s.name.into()
                });
            }
            mana += s.mana;
            match s.effect {
                Effect::Power(n) => bonus += n * times,
                Effect::Prize => prize *= 1u32 << times,
                _ => {}
            }
        }
        let ruling = if (reveal || pending.is_some()) && !self.has_effect(Target::Judge, Effect::Confusion) {
            self.judge
                .map_or(Ruling::None, |j| j.rule(self.sample_class(), mana))
        } else {
            Ruling::None
        };
        if ruling == Ruling::Dispel {
            bonus = 0;
            prize = fighter.def().prize;
        }
        ScoreLine {
            number,
            fighter,
            mana,
            strength: i16::from(fighter.0) + if fighter.undead() { -bonus } else { bonus },
            prize,
            ruling,
            revealed,
        }
    }
    pub fn finish_round(&mut self, events: &mut Vec<NewEvent>) {
        let lines: Vec<_> = (1..=5).map(|n| self.score_line(n, true)).collect();
        // 判定时先记录亮牌后的魔力，解除的牌随即进入公开弃牌堆，可在本场补牌时洗回。
        for line in &lines {
            if line.ruling == Ruling::Dispel {
                self.clear_target(Target::Fighter(line.number));
            }
        }
        let winner = lines
            .iter()
            .filter(|l| l.ruling != Ruling::Eject)
            .max_by_key(|l| (l.strength, l.fighter.0));
        let mut gains = vec![0; self.mages.len()];
        if let Some(w) = winner {
            for (i, m) in self.mages.iter_mut().enumerate() {
                if m.tickets.contains(&w.number) {
                    gains[i] = match m.tickets.len() {
                        1 => w.prize * 2,
                        2 => w.prize,
                        3 => w.prize.div_ceil(2),
                        _ => 0,
                    };
                    m.gold += gains[i];
                }
            }
            self.note = format!(
                "{}号{}以强度 {} 胜出，奖金 {}。",
                w.number,
                w.fighter.def().name,
                w.strength,
                w.prize
            );
        } else {
            self.note = "五名斗士全部退场，本场取消，补牌后重赛。".into();
        }
        let result = Outcome {
            winner: winner.map(|w| w.number),
            tickets: self.mages.iter().map(|m| m.tickets.clone()).collect(),
            lines,
            gains,
        };
        self.stage = if self.round == 3 && result.winner.is_some() {
            Stage::Over
        } else {
            Stage::Result
        };
        self.active = self.starter;
        events.push(public_event(
            "arena_result",
            None,
            json!({"result":result,"summary":self.note}),
        ));
        self.outcome = Some(result);
    }
    pub fn advance_play(&mut self, after: usize, events: &mut Vec<NewEvent>) {
        for offset in 1..=self.mages.len() {
            let i = (after + offset) % self.mages.len();
            if self.mages[i].passed {
                continue;
            }
            if self.mages[i].hand.is_empty() {
                self.mages[i].passed = true;
                events.push(public_event(
                    "mage_passed",
                    Some(&self.seats[i].actor_id),
                    json!({"reason":"empty_hand"}),
                ));
                continue;
            }
            self.active = i;
            self.stage = Stage::Play;
            return;
        }
        self.finish_round(events);
    }
    pub fn victory(&self) -> Option<VictoryResult> {
        if self.stage != Stage::Over {
            return None;
        }
        let leaders = self.richest();
        let hand = leaders
            .iter()
            .map(|&i| self.mages[i].hand.len())
            .max()
            .unwrap_or(0);
        let winners: Vec<_> = leaders
            .into_iter()
            .filter(|&i| self.mages[i].hand.len() == hand)
            .collect();
        let names: Vec<_> = winners
            .iter()
            .map(|&i| self.seats[i].display_name.as_str())
            .collect();
        Some(VictoryResult {
            winning_teams: vec![],
            winner_ids: winners
                .iter()
                .map(|&i| self.seats[i].actor_id.clone())
                .collect(),
            reason: "most_gold_then_hand".into(),
            summary: format!(
                "三场结束，{}获胜（{} 金币，剩 {} 张手牌）。",
                names.join("、"),
                self.mages[winners[0]].gold,
                hand
            ),
        })
    }
}
