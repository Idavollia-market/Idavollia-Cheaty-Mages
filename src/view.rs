//! 各席位的竞技场、手牌与秘密抽屉。公开投影只使用已亮牌面和独立的桌面位置号。

use crate::{
    cards::Effect,
    state::{Board, Stage, Target},
};
use alloc::{format, string::String, vec, vec::Vec};
use plugin_sdk::abi::*;
use serde_json::{Value, json};

fn ticket_text(tickets: &[u8]) -> String {
    tickets
        .iter()
        .map(|n| format!("{n}号"))
        .collect::<Vec<_>>()
        .join("、")
}

impl Board {
    fn display_line(&self, n: u8) -> crate::state::ScoreLine {
        self.outcome.as_ref().map_or_else(
            || self.score_line(n, false),
            |o| o.lines[usize::from(n - 1)].clone(),
        )
    }
    fn viewer_seat(&self, v: &ViewerContext) -> Option<usize> {
        (v.access == ViewerAccess::Player)
            .then(|| self.seat_index(&v.viewer_id))
            .flatten()
    }
    fn privileged(v: &ViewerContext) -> bool {
        matches!(
            v.access,
            ViewerAccess::GameMaster
                | ViewerAccess::AuthorizedSpectator
                | ViewerAccess::AuthorizedReplay
        )
    }
    fn ticket_count(&self, i: usize) -> usize {
        if self.stage == Stage::Bet {
            let n = self.seats.len();
            let offset = |s: usize| (s + n - self.starter) % n;
            if offset(i) >= offset(self.active) {
                return 0;
            }
        }
        self.mages[i].tickets.len()
    }
    fn summary(&self) -> String {
        let actor = &self.seats[self.active].display_name;
        match self.stage {
            Stage::Bet => {
                format!("{actor}秘密选择 1 至 3 张票。独押双奖，双押原奖，三押半奖进位。")
            }
            Stage::Play => format!("{} 轮到{actor}施法、弃牌查验或放弃。", self.note),
            Stage::Aim { .. } => format!("{actor}正在选择目标。"),
            Stage::Forget { .. } => self.note.clone(),
            Stage::Result => format!("{} 可进入补牌。", self.note),
            Stage::Refill => format!("{actor}可先弃任意张，再补牌。"),
            Stage::Over => format!(
                "{} {}",
                self.note,
                self.victory().map_or_else(String::new, |v| v.summary)
            ),
        }
    }
    fn public_state(&self) -> Value {
        let revealed = self.outcome.is_some();
        let arena:Vec<_>=self.fighters.iter().enumerate().map(|(i,f)|{
            let n=(i+1) as u8;let line=self.display_line(n);
            json!({"number":n,"asset_id":f.def().key,"name":f.def().name,"base":f.0,"undead":f.undead(),"visible_strength":line.strength,"visible_mana":line.mana,"visible_prize":line.prize,"ruling":line.ruling.name()})
        }).collect();
        let placed: Vec<_> = self
            .placed
            .iter()
            .map(|p| {
                let visible = revealed || !p.hidden();
                // 面板按公开位置归组，复制咒随原咒显示；席位昵称和斗士名称无需参与匹配。
                let fighter = match self.root_target(p) {
                    Target::Fighter(number) => Some(number),
                    _ => None,
                };
                let mut data = json!({"place":p.serial,"on":self.target_label(p.target),"fighter":fighter,
                "name":visible.then(||p.spell.def().name),"down":!visible});
                data.as_object_mut().unwrap().retain(|key, value| {
                    !value.is_null()
                && !(matches!(key.as_str(), "down") && value == false)
                });
                data
            })
            .collect();
        let mages:Vec<_>=self.mages.iter().enumerate().map(|(i,m)|json!({"actor_id":self.seats[i].actor_id,
            "gold":m.gold,"hand_count":m.hand.len(),"ticket_count":self.ticket_count(i),"passed":m.passed})).collect();
        let judge=self.judge.map(|j|json!({"asset_id":j.card().0,"name":j.card().1,"rule":j.detail(self.sample_class()),"sample_class":self.sample_class().map(|c|c.name()),
            "confused":self.has_effect(Target::Judge,Effect::Confusion)}));
        let mut data = json!({"summary":self.summary(),"bribe_rule":self.bribe,"judge":judge,"arena":arena,"spells":placed,"mages":mages,
            "deck_count":self.stock.len(),"discards":self.discard.iter().map(|c|c.def().name).collect::<Vec<_>>(),
            "round_result":self.outcome,"victory":self.victory()});
        data.as_object_mut().unwrap().retain(|key, value| {
            !value.is_null()
                && !(matches!(key.as_str(), "spells" | "discards") && value.as_array().is_some_and(|a| a.is_empty()))
        });
        data
    }
    fn secrets(&self, seat: usize) -> Value {
        let m = &self.mages[seat];
        let known: Vec<_> = self
            .placed
            .iter()
            .filter(|p| p.hidden() && p.known(seat))
            .map(|p| json!({"place":p.serial,"kind":p.spell.0}))
            .collect();
        let hand: Vec<_> = m
            .hand
            .iter()
            .map(|c| {
                let mut entry = json!({"card_id":c.key(),"kind":c.spell.0});
                if seat == self.active && matches!(self.stage, Stage::Play | Stage::Aim { .. }) {
                    match self.cast_cost(c.spell) {
                        None => entry["forbidden"] = json!(true),
                        Some(_) if self.targets(*c, false, None).is_some_and(|v| v.is_empty()) => {
                            entry["no_target"] = json!(true);
                        }
                        Some(2) => entry["fee"] = json!(2),
                        _ => {}
                    }
                }
                entry
            })
            .collect();
        let selected = if let Stage::Aim { card, .. } = self.stage {
            (self.active == seat).then(|| card.key())
        } else {
            None
        };
        let mut data = json!({"hand":hand,"tickets":m.tickets,"known_spells":known,"selected":selected});
        if seat == self.active && self.stage == Stage::Refill {
            let (draw, cap) = self.refill_limits();
            data["refill"] = json!({"draw": draw, "cap": cap});
        }
        data.as_object_mut().unwrap().retain(|key, value| {
            !value.is_null()
                && !(matches!(key.as_str(), "hand" | "tickets" | "known_spells") && value.as_array().is_some_and(|a| a.is_empty()))
        });
        data
    }
    fn private_state(&self, v: &ViewerContext) -> Value {
        if let Some(i) = self.viewer_seat(v) {
            self.secrets(i)
        } else if Self::privileged(v) {
            json!({"seats":(0..self.mages.len()).map(|i|self.secrets(i)).collect::<Vec<_>>(),
            "field":self.placed.iter().map(|p|json!({"place":p.serial,"kind":p.spell.0})).collect::<Vec<_>>()})
        } else {
            json!({})
        }
    }
    fn drawer(&self, who: Option<usize>, private: &mut Value) -> Vec<SecretEntry> {
        let mut entries = Vec::new();
        for (i, m) in self
            .mages
            .iter()
            .enumerate()
            .filter(|(i, _)| who.is_none_or(|id| id == *i))
        {
            let name = &self.seats[i].display_name;
            // 玩家视角的前若干项与 private_state.hand 逐张对应，复用抽屉里的授权牌面。
            for held in &m.hand {
                let s = held.spell.def();
                entries.push(SecretEntry {
                    label: if who.is_some() { s.name.into() } else { format!("{name} · {}", s.name) },
                    content: held.spell.detail(),
                    asset_id: Some(s.key.into()),
                });
            }
            if !m.tickets.is_empty() {
                entries.push(SecretEntry {
                    label: format!("{name}的押注"),
                    content: ticket_text(&m.tickets),
                    asset_id: Some(format!("ticket_{}", m.tickets[0])),
                });
            }
        }
        // 免装玩家通过底牌抽屉查看局况，暗咒只列公开位置和编号。
        if who.is_some() {
            let mut lines = vec![self.summary()];
            if let Some(j) = self.judge {
                let status = if self.has_effect(Target::Judge, Effect::Confusion) {
                    "（混乱，暂停魔力裁定）"
                } else {
                    ""
                };
                lines.push(format!("{}{} · {}", j.card().1, status, j.detail(self.sample_class())));
            }
            for n in 1..=5 {
                let line = self.display_line(n);
                lines.push(format!("{} · 强度 {} 魔力 {} 奖金 {}",
                    self.target_label(Target::Fighter(n)), line.strength, line.mana, line.prize));
            }
            for p in &self.placed {
                let name = if p.hidden() && self.outcome.is_none() { "暗咒" } else { p.spell.def().name };
                lines.push(format!("#{} {} · {}", p.serial, name, self.target_label(p.target)));
            }
            for (i, mage) in self.mages.iter().enumerate() {
                lines.push(format!("{} · {} 金币 {} 手牌 {} 票{}", self.seats[i].display_name,
                    mage.gold, mage.hand.len(), self.ticket_count(i), if mage.passed { " 已放弃" } else { "" }));
            }
            if let Some(result) = &self.outcome {
                for (i, tickets) in result.tickets.iter().enumerate() {
                    lines.push(format!("{} · 押 {} · +{} 金币", self.seats[i].display_name,
                        ticket_text(tickets), result.gains[i]));
                }
            }
            entries.push(SecretEntry {
                label: "竞技场概览".into(),
                content: lines.join("\n"),
                asset_id: None,
            });
        }
        // 本席通过抽屉索引读取获准的牌名和说明。特权视角的合并抽屉不使用个人索引。
        let mut known = private.get_mut("known_spells").and_then(Value::as_array_mut);
        for (index, p) in self
            .placed
            .iter()
            .filter(|p| p.hidden() && who.is_none_or(|i| p.known(i)))
            .enumerate()
        {
            if let Some(item) = known.as_mut().and_then(|list| list.get_mut(index)) {
                item["drawer_index"] = json!(entries.len());
            }
            entries.push(SecretEntry {
                label: format!("{} · 第 {} 道暗咒", self.target_label(p.target), p.serial),
                content: format!("{} · {}", p.spell.def().name, p.spell.detail()),
                asset_id: Some(p.spell.def().key.into()),
            });
        }
        entries
    }
    pub fn project(&self, v: &ViewerContext) -> ProjectedView {
        let who = self.viewer_seat(v);
        let menus = if who == Some(self.active) {
            self.menus()
        } else {
            vec![]
        };
        let mut ui = vec![layout(
            item(StageComponent::NamedSandboxPanel {
                panel_id: "arena".into(),
            })
            .height(vh(90)),
        )];
        let mut private_state = self.private_state(v);
        if who.is_some() || Self::privileged(v) {
            ui.push(UiDirective::SecretDrawer {
                entries: self.drawer(who, &mut private_state),
                press_to_reveal: who.is_some(),
            });
        }
        let phase = self.phase();
        ProjectedView {
            room_id: self.room.clone(),
            viewer_id: v.viewer_id.clone(),
            phase: phase.name,
            phase_seq: 0,
            round_num: self.round,
            floor_mode: phase.floor_mode,
            active_speaker_id: phase.active_speaker_id,
            players: self.seats.clone(),
            public_state: self.public_state(),
            private_state,
            allowed_actions: menus.iter().map(|menu| menu.allowed(self)).collect(),
            ui_directives: ui,
        }
    }
}
