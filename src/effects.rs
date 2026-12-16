//! 施法目标、裁判禁令与持续效果。选牌与选目标分开，只有确认时才移动实物牌。

use crate::{
    cards::{Effect, Spell},
    state::{Attached, Board, Held, Stage, Target, private_event, public_event},
};
use alloc::{format, string::String, vec, vec::Vec};
use plugin_sdk::{PluginRng, abi::*};
use serde_json::{Value, json};

/// 合法目标可以是公开位置或施法者自己的一对押注票。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Choice {
    At(Target),
    Swap(u8, u8),
}

impl Choice {
    pub fn wire(self, board: &Board) -> Value {
        match self {
            Self::At(Target::Fighter(n)) => json!(n),
            Self::At(Target::Spell(n)) => json!(n),
            Self::At(Target::Player(i)) => json!(board.seats[i].actor_id),
            Self::At(Target::Judge) => json!("judge"),
            Self::Swap(a, b) => json!(format!("{a}>{b}")),
        }
    }
    pub fn label(self, board: &Board) -> String {
        match self {
            Self::At(t) => board.target_label(t),
            Self::Swap(a, b) => format!("撤回 {a} 号票，改押 {b} 号"),
        }
    }
}

impl Board {
    pub fn cast_cost(&self, spell: Spell) -> Option<u32> {
        let s = spell.def();
        if s.effect == Effect::Invisible
            || self.has_effect(Target::Player(self.active), Effect::Invisible)
            || !self.judge.is_some_and(|j| j.forbids(s))
        {
            Some(0)
        } else if self.bribe && self.mages[self.active].gold >= 2 {
            Some(2)
        } else {
            None
        }
    }
    fn protected(&self, target: Target) -> bool {
        self.has_effect(target, Effect::Reflect)
    }
    fn can_touch(&self, p: &Attached) -> bool {
        p.spell.def().effect == Effect::Reflect || !self.protected(self.root_target(p))
    }
    fn destinations(&self, p: &Attached) -> Vec<Choice> {
        let possible: Vec<Target> = match p.target {
            Target::Fighter(_) => (1..=5)
                .map(Target::Fighter)
                .filter(|&t| !self.protected(t))
                .collect(),
            Target::Player(_) => (0..self.seats.len()).map(Target::Player).collect(),
            Target::Spell(_) => self
                .placed
                .iter()
                .filter(|s| s.serial != p.serial && self.can_touch(s))
                .map(|s| Target::Spell(s.serial))
                .collect(),
            Target::Judge => vec![],
        };
        possible
            .into_iter()
            .filter(|&t| t != p.target)
            .map(Choice::At)
            .collect()
    }
    /// 空选项表示眼下无合法目标；无需目标的咒语直接结算。
    pub fn targets(&self, card: Held, scout: bool, moving: Option<u32>) -> Option<Vec<Choice>> {
        if scout {
            return Some((1..=5).map(|n| Choice::At(Target::Fighter(n))).collect());
        }
        if let Some(id) = moving {
            return Some(
                self.attachment(id)
                    .map(|p| self.destinations(p))
                    .unwrap_or_default(),
            );
        }
        let effect = card.spell.def().effect;
        match effect {
            Effect::Power(_)
            | Effect::Mana
            | Effect::Prize
            | Effect::Reflect
            | Effect::Morph
            | Effect::Ward => {
                let slots = (1..=5)
                    .map(Target::Fighter)
                    .filter(|&t| !self.protected(t))
                    .filter(|&t| {
                        effect != Effect::Ward
                            || self
                                .placed
                                .iter()
                                .filter(|p| self.root_target(p) == t)
                                .count()
                                <= 5
                    });
                Some(slots.map(Choice::At).collect())
            }
            Effect::Dispel | Effect::CopySpell | Effect::Transfer => Some(
                self.placed
                    .iter()
                    .filter(|p| self.can_touch(p))
                    .filter(|p| effect != Effect::Transfer || !self.destinations(p).is_empty())
                    .map(|p| Choice::At(Target::Spell(p.serial)))
                    .collect(),
            ),
            Effect::Amnesia => Some(
                self.mages
                    .iter()
                    .enumerate()
                    .filter(|(i, m)| m.hand.len() > usize::from(*i == self.active))
                    .map(|(i, _)| Choice::At(Target::Player(i)))
                    .collect(),
            ),
            Effect::Forgery => {
                let tickets = &self.mages[self.active].tickets;
                Some(
                    tickets
                        .iter()
                        .flat_map(|&old| {
                            (1..=5)
                                .filter(|n| !tickets.contains(n))
                                .map(move |new| Choice::Swap(old, new))
                        })
                        .collect(),
                )
            }
            Effect::Invisible | Effect::Gate | Effect::Confusion | Effect::Recall => None,
        }
    }
    pub fn playable(&self, c: Held) -> bool {
        self.cast_cost(c.spell).is_some()
            && self.targets(c, false, None).is_none_or(|t| !t.is_empty())
    }

    /// 宣告可见牌面与桌面落点。只有定向事件携带原手牌实例。
    pub fn landing_anchor(&self, target: Target) -> BoardAnchor {
        match target {
            Target::Fighter(n) => BoardAnchor::instance(format!("fighter-{n}")),
            Target::Player(i) => BoardAnchor::seat(self.seats[i].actor_id.clone()),
            Target::Judge => BoardAnchor::instance("arena-judge"),
            Target::Spell(id) => self.attachment(id).map_or_else(
                || BoardAnchor::pile("field"),
                |p| self.landing_anchor(p.target),
            ),
        }
    }
    fn land(&mut self, card: Held, target: Target, events: &mut Vec<NewEvent>) {
        let serial = self.attach(card.spell, target);
        let p = self.attachment(serial).expect("刚放置的咒语");
        let hidden = p.hidden();
        let (asset, label) = if hidden {
            ("back", "暗置赋予")
        } else {
            (card.spell.def().key, card.spell.def().name)
        };
        self.note = format!(
            "{}向{}施放了{}。",
            self.seats[self.active].display_name,
            self.target_label(target),
            label
        );
        events.push(public_event("spell_landed",Some(&self.seats[self.active].actor_id),json!({
            "place":serial,"to":self.landing_anchor(target),"asset":asset,"label":label,"down":hidden
        })));
    }

    pub fn resolve_spell(
        &mut self,
        card: Held,
        scout: bool,
        moving: Option<u32>,
        choice: Option<Choice>,
        rng: &mut impl PluginRng,
        events: &mut Vec<NewEvent>,
    ) {
        let caster = self.active;
        let actor = self.seats[caster].actor_id.clone();
        self.take_hand(caster, card);
        events.push(private_event(
            "scroll_spent",
            &actor,
            json!({"card_id":card.key()}),
        ));
        if scout {
            let Some(Choice::At(Target::Fighter(n))) = choice else {
                unreachable!("查验必须指定斗士")
            };
            self.discard.push(card.spell);
            let mut seen = Vec::new();
            for p in &mut self.placed {
                if p.target == Target::Fighter(n) && p.hidden() {
                    p.known_by |= 1 << caster;
                    seen.push(json!({"place":p.serial,"kind":p.spell.0}));
                }
            }
            self.note = format!(
                "{}弃掉{}，查验 {} 号斗士的暗咒。",
                self.seats[caster].display_name,
                card.spell.def().name,
                n
            );
            events.push(public_event(
                "scout",
                Some(&actor),
                json!({"fighter":n,"discard":card.spell.def().key}),
            ));
            events.push(private_event(
                "scout_result",
                &actor,
                json!({"fighter":n,"seen":seen}),
            ));
            self.advance_play(caster, events);
            return;
        }
        let cost = self.cast_cost(card.spell).expect("施法费用已经校验");
        self.mages[caster].gold -= cost;
        if cost > 0 {
            events.push(public_event("fee_paid", Some(&actor), json!({"gold":cost})));
        }
        let effect = card.spell.def().effect;
        let target = match choice {
            Some(Choice::At(t)) => Some(t),
            _ => None,
        };
        let mut instant = true;
        self.note = format!(
            "{}施放了{}。",
            self.seats[caster].display_name,
            card.spell.def().name
        );
        match effect {
            Effect::Power(_)
            | Effect::Prize
            | Effect::Mana
            | Effect::Reflect
            | Effect::CopySpell => {
                self.land(card, target.expect("附咒必须有目标"), events);
                instant = false;
            }
            Effect::Confusion | Effect::Invisible => {
                let location = if effect == Effect::Confusion {
                    Target::Judge
                } else {
                    Target::Player(caster)
                };
                self.land(card, location, events);
                instant = false;
            }
            Effect::Recall => self.draw_hand(caster, 1, rng, events),
            Effect::Gate => self.change_judge(rng),
            Effect::Dispel => {
                let Some(Target::Spell(id)) = target else {
                    unreachable!()
                };
                self.remove_spell(id);
            }
            Effect::Ward => self.clear_target(target.expect("结界必须指定斗士")),
            Effect::Morph => {
                let Some(Target::Fighter(n)) = target else {
                    unreachable!()
                };
                // 替换此位置的基础斗士卡；押注号码与已经放在该位置的魔法修正继续生效。
                let replacement = self.bench.pop().expect("五名候场斗士中至少有一张");
                let original =
                    core::mem::replace(&mut self.fighters[usize::from(n - 1)], replacement);
                self.bench.insert(0, original);
                self.note = format!("{}号斗士变身为{}。", n, replacement.def().name);
            }
            Effect::Forgery => {
                let Some(Choice::Swap(old, new)) = choice else {
                    unreachable!()
                };
                let tickets = &mut self.mages[caster].tickets;
                *tickets.iter_mut().find(|n| **n == old).expect("已押号码") = new;
                tickets.sort_unstable();
                events.push(private_event(
                    "ticket_swapped",
                    &actor,
                    json!({"old":old,"new":new}),
                ));
            }
            Effect::Transfer => {
                let serial = moving.expect("移转必须先选场上咒语");
                let dest = target.expect("移转必须指定新位置");
                let p = self
                    .placed
                    .iter_mut()
                    .find(|p| p.serial == serial)
                    .expect("合法在场目标");
                p.target = dest;
                self.note = format!("第 {serial} 道咒语移至{}。", self.target_label(dest));
                events.push(public_event(
                    "spell_moved",
                    Some(&actor),
                    json!({"place":serial,"to":self.landing_anchor(dest)}),
                ));
            }
            Effect::Amnesia => {
                let Some(Target::Player(i)) = target else {
                    unreachable!()
                };
                self.active = i;
                self.stage = Stage::Forget { caster };
                self.note = format!("{}须自行弃掉一张手牌。", self.seats[i].display_name);
            }
        }
        if instant {
            self.discard.push(card.spell);
            // 伪造只公告咒名；换出的票与换入的票均保留在施法者私有域。
            events.push(public_event("support_played",Some(&actor),json!({"name":card.spell.def().name,"asset":card.spell.def().key,"summary":self.note})));
        }
        if effect != Effect::Amnesia {
            self.advance_play(caster, events);
        }
    }
}
