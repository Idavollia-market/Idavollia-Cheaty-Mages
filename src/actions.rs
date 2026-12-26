//! 轮流押注、施法、强制弃牌与补牌。按钮、模型动作、服务端校验和兜底共用合法动作列表。

use crate::{
    cards::{Effect, Ruling},
    effects::Choice,
    state::{Board, Held, Stage, Target, private_event, public_event},
};
use alloc::{format, string::String, vec, vec::Vec};
use plugin_sdk::{PluginRng, abi::*};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Move {
    Ticket(u8),
    SealBet,
    UndoBet,
    Prepare(Held, bool),
    Aim(Choice),
    Cancel,
    Pass,
    Discard(Held),
    Draw,
    Continue,
}

/// 一个操作栏动作最多需要点选一个字段。场上的具体目标由同一份选项生成。
pub(crate) struct Menu {
    pub key: &'static str,
    pub label: &'static str,
    pub field: Option<&'static str>,
    pub options: Vec<(Value, Move)>,
}
impl Menu {
    fn button(key: &'static str, label: &'static str, cmd: Move) -> Self {
        Self {
            key,
            label,
            field: None,
            options: vec![(Value::Null, cmd)],
        }
    }
    fn choices(
        key: &'static str,
        label: &'static str,
        field: &'static str,
        options: Vec<(Value, Move)>,
    ) -> Self {
        Self {
            key,
            label,
            field: Some(field),
            options,
        }
    }
    pub fn allowed(&self, board: &Board) -> AllowedAction {
        let schema = if let Some(field) = self.field {
            let values: Vec<_> = self.options.iter().map(|(v, _)| v).collect();
            let ty = if values[0].is_number() {
                "integer"
            } else {
                "string"
            };
            let title = match field {
                "fighter" => "斗士",
                "card_id" => "手牌",
                "target_id" => "玩家",
                "spell" => "在场咒语",
                "swap" => "换票",
                _ => "目标",
            };
            let mut property = json!({"title":title,"type":ty,"enum":values});
            // 面板和原生浮条共用目标名称。暗咒可选，但不公开其牌名。
            property["oneOf"] = Value::Array(self.options.iter().map(|(value, cmd)| {
                let title = match *cmd {
                    Move::Ticket(n) => board.target_label(Target::Fighter(n)),
                    Move::Prepare(card, false) if board.cast_cost(card.spell) == Some(2) => {
                        format!("{} · 付 2 金币", card.spell.def().name)
                    }
                    Move::Prepare(card, _) | Move::Discard(card) => card.spell.def().name.into(),
                    Move::Aim(Choice::At(Target::Fighter(n))) => board.aim_label(n),
                    Move::Aim(Choice::At(Target::Spell(id))) => {
                        let p = board.attachment(id).expect("可选咒语");
                        let name = if p.hidden() && !p.known(board.active) {
                            "暗置赋予"
                        } else {
                            p.spell.def().name
                        };
                        format!("{} · #{id} {name}", board.target_label(p.target))
                    }
                    Move::Aim(choice) => choice.label(board),
                    _ => unreachable!(),
                };
                json!({"const":value,"title":title})
            }).collect());
            json!({"type":"object","properties":{(field):property},"required":[field],"additionalProperties":false})
        } else {
            json!({"type":"object","properties":{},"additionalProperties":false})
        };
        AllowedAction {
            action_type: self.key.into(),
            label: self.label.into(),
            payload_schema: schema,
        }
    }
    fn action(&self, value: &Value) -> GameAction {
        GameAction {
            action_type: self.key.into(),
            payload: self.field.map_or_else(|| json!({}), |f| json!({(f):value})),
            client_req_id: None,
            expected_phase_seq: None,
        }
    }
}

impl Board {
    /// 面板、原生表单和 AI 共用本席的目标提示。未查验的暗咒只按张数提示。
    fn aim_label(&self, n: u8) -> String {
        let target = Target::Fighter(n);
        let label = self.target_label(target);
        let Stage::Aim { card, scout, moving: None } = self.stage else {
            return label;
        };
        let unknown = self.placed.iter().filter(|p| {
            p.target == target && p.hidden() && !p.known(self.active)
        }).count();
        if scout {
            return format!("{label} · 未知暗咒 {unknown} 道");
        }
        if !matches!(card.spell.def().effect, Effect::Power(_) | Effect::Mana | Effect::Prize) {
            return label;
        }
        let line = self.forecast(n, card.spell);
        let mut title = format!("{label} · 预计强度 {} 魔力 {} 奖金 {}", line.strength, line.mana, line.prize);
        if line.ruling != Ruling::None {
            title.push_str(&format!(" · {}", line.ruling.name()));
        }
        if unknown > 0 {
            title.push_str(&format!(" · 未计 {unknown} 道暗咒"));
        }
        title
    }

    pub fn menus(&self) -> Vec<Menu> {
        let mage = &self.mages[self.active];
        let hand = |scout: bool| {
            mage.hand
                .iter()
                .copied()
                .filter(|c| scout || self.playable(*c))
                .map(|c| (json!(c.key()), Move::Prepare(c, scout)))
                .collect::<Vec<_>>()
        };
        let discards = || {
            Menu::choices(
                "discard",
                "选择要弃掉的咒语",
                "card_id",
                mage.hand
                    .iter()
                    .map(|&c| (json!(c.key()), Move::Discard(c)))
                    .collect(),
            )
        };
        let mut menus = Vec::new();
        match self.stage {
            Stage::Bet => {
                if !mage.tickets.is_empty() {
                    menus.push(Menu::button("seal_bet", "封存这些押注票", Move::SealBet));
                }
                menus.push(Menu::choices(
                    "ticket",
                    "选择押注的斗士",
                    "fighter",
                    (1..=5)
                        .filter(|n| !mage.tickets.contains(n))
                        .map(|n| (json!(n), Move::Ticket(n)))
                        .collect(),
                ));
                if !mage.tickets.is_empty() {
                    menus.push(Menu::button("undo_ticket", "撤回刚选的一票", Move::UndoBet));
                }
            }
            Stage::Play => {
                let cast = hand(false);
                if !cast.is_empty() {
                    menus.push(Menu::choices("cast", "施放咒语", "card_id", cast));
                }
                menus.push(Menu::button("pass", "放弃本场余下的施法", Move::Pass));
                if !mage.hand.is_empty() {
                    menus.push(Menu::choices(
                        "scout",
                        "弃一张牌并查验暗咒",
                        "card_id",
                        hand(true),
                    ));
                }
            }
            Stage::Aim {
                card,
                scout,
                moving,
            } => {
                let choices = self.targets(card, scout, moving).unwrap_or_default();
                if let Some(first) = choices.first() {
                    let field = match first {
                        Choice::At(Target::Fighter(_)) => "fighter",
                        Choice::At(Target::Player(_)) => "target_id",
                        Choice::At(Target::Spell(_)) => "spell",
                        Choice::Swap(..) => "swap",
                        Choice::At(Target::Judge) => "judge",
                    };
                    let label = if moving.is_some() {
                        "选择移转落点"
                    } else if scout {
                        "选择要查验的斗士"
                    } else {
                        "施法目标"
                    };
                    menus.push(Menu::choices(
                        "aim",
                        label,
                        field,
                        choices
                            .into_iter()
                            .map(|c| (c.wire(self), Move::Aim(c)))
                            .collect(),
                    ));
                }
                menus.push(Menu::button("cancel", "重新选择手牌", Move::Cancel));
            }
            Stage::Forget { .. } => menus.push(discards()),
            Stage::Result => menus.push(Menu::button("continue", "进入补牌", Move::Continue)),
            Stage::Refill => {
                menus.push(Menu::button("draw", "保留余牌并补牌", Move::Draw));
                if !mage.hand.is_empty() {
                    menus.push(discards());
                }
            }
            Stage::Over => {}
        }
        menus
    }

    pub fn parse(&self, actor: &str, action: &GameAction) -> Result<Move, &'static str> {
        if self.stage == Stage::Over {
            return Err("对局已经结束");
        }
        if self.seats[self.active].actor_id != actor {
            return Err("当前未轮到该席位");
        }
        let menu = self
            .menus()
            .into_iter()
            .find(|m| m.key == action.action_type)
            .ok_or("当前阶段不能使用此动作")?;
        let object = action.payload.as_object().ok_or("动作载荷必须是对象")?;
        if let Some(field) = menu.field {
            if object.len() != 1 {
                return Err("请仅提交当前动作要求的字段");
            }
            let value = object.get(field).ok_or("缺少该动作要求的字段")?;
            menu.options
                .iter()
                .find(|(v, _)| v == value)
                .map(|(_, m)| *m)
                .ok_or("这张牌、号码或目标不在本席当前的合法选项中")
        } else if object.is_empty() {
            Ok(menu.options[0].1)
        } else {
            Err("该动作不接受额外字段")
        }
    }

    pub fn fallback(&self, actor: &str) -> Option<GameAction> {
        if self.stage == Stage::Over || self.seats[self.active].actor_id != actor {
            return None;
        }
        let menus = self.menus();
        let menu = if self.stage == Stage::Play {
            menus.iter().find(|m| m.key == "pass")?
        } else {
            menus.first()?
        };
        let option = if menu.key == "ticket" {
            menu.options.iter().max_by_key(|(_, m)| match m {
                Move::Ticket(n) => self.fighter(*n).0,
                _ => 0,
            })?
        } else {
            menu.options.first()?
        };
        Some(menu.action(&option.0))
    }

    fn seal_bet(&mut self, events: &mut Vec<NewEvent>) {
        let seat = self.active;
        self.mages[seat].tickets.sort_unstable();
        let n = self.mages[seat].tickets.len();
        self.note = format!("{}已盖下 {} 张押注票。", self.seats[seat].display_name, n);
        events.push(public_event(
            "bet_sealed",
            Some(&self.seats[seat].actor_id),
            json!({"count":n}),
        ));
        self.active = self.following(seat);
        if self.active == self.starter {
            self.stage = Stage::Play;
        }
    }

    pub fn apply(&mut self, cmd: Move, rng: &mut impl PluginRng, events: &mut Vec<NewEvent>) {
        let seat = self.active;
        let actor = self.seats[seat].actor_id.clone();
        match cmd {
            Move::Ticket(n) => {
                self.mages[seat].tickets.push(n);
                events.push(private_event(
                    "ticket_selected",
                    &actor,
                    json!({"number":n}),
                ));
                if self.mages[seat].tickets.len() == 3 {
                    self.seal_bet(events);
                }
            }
            Move::SealBet => self.seal_bet(events),
            Move::UndoBet => {
                self.mages[seat].tickets.pop();
                events.push(private_event("ticket_withdrawn", &actor, json!({})));
            }
            Move::Pass => {
                self.mages[seat].passed = true;
                self.note = format!("{}放弃本场余下的施法。", self.seats[seat].display_name);
                events.push(public_event("mage_passed", Some(&actor), json!({})));
                self.advance_play(seat, events);
            }
            Move::Prepare(card, scout) => {
                if self.targets(card, scout, None).is_none() {
                    self.resolve_spell(card, scout, None, None, rng, events);
                } else {
                    self.stage = Stage::Aim {
                        card,
                        scout,
                        moving: None,
                    };
                    events.push(private_event(
                        "scroll_selected",
                        &actor,
                        json!({"card_id":card.key()}),
                    ));
                }
            }
            Move::Aim(choice) => {
                let Stage::Aim {
                    card,
                    scout,
                    moving,
                } = self.stage
                else {
                    unreachable!()
                };
                if !scout && moving.is_none() && card.spell.def().effect == Effect::Transfer {
                    let Choice::At(Target::Spell(id)) = choice else {
                        unreachable!()
                    };
                    self.stage = Stage::Aim {
                        card,
                        scout,
                        moving: Some(id),
                    };
                    events.push(private_event(
                        "transfer_selected",
                        &actor,
                        json!({"place":id}),
                    ));
                } else {
                    self.resolve_spell(card, scout, moving, Some(choice), rng, events);
                }
            }
            Move::Cancel => {
                self.stage = Stage::Play;
                events.push(private_event("selection_cancelled", &actor, json!({})));
            }
            Move::Discard(card) => {
                self.take_hand(seat, card);
                self.discard.push(card.spell);
                self.note = format!(
                    "{}弃掉了{}。",
                    self.seats[seat].display_name,
                    card.spell.def().name
                );
                events.push(private_event(
                    "scroll_spent",
                    &actor,
                    json!({"card_id":card.key()}),
                ));
                events.push(public_event(
                    "scroll_discarded",
                    Some(&actor),
                    json!({"asset":card.spell.def().key,"name":card.spell.def().name}),
                ));
                if let Stage::Forget { caster } = self.stage {
                    self.advance_play(caster, events);
                }
            }
            Move::Continue => {
                self.active = self.starter;
                self.stage = Stage::Refill;
                events.push(public_event("refill_started", None, json!({})));
            }
            Move::Draw => {
                let (draw, cap) = self.refill_limits();
                let count = draw.min(cap.saturating_sub(self.mages[seat].hand.len()));
                let before = self.mages[seat].hand.len();
                self.draw_hand(seat, count, rng, events);
                events.push(public_event(
                    "hand_refilled",
                    Some(&actor),
                    json!({"count":self.mages[seat].hand.len()-before}),
                ));
                self.active = self.following(seat);
                if self.active == self.starter {
                    if self.outcome.as_ref().is_some_and(|o| o.winner.is_some()) {
                        self.round += 1;
                    }
                    self.open_round(rng, events);
                }
            }
        }
    }
}
